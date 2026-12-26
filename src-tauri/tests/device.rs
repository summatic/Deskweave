//! The device's screen and input, against a stand-in for the emulator's control service.

use std::convert::Infallible;
use std::fs;
use std::net::{Ipv4Addr, TcpListener};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::Command;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use deskweave_lib::device::control::{
    ClipData, Control, Empty, EmulatorStatus, Image, ImageFormat, KeyboardEvent, Touch, TouchEvent,
};
use deskweave_lib::device::screen::Screen;
use deskweave_lib::device::sdk::{Sdk, CONTROL_PORT, DEVICE};
use deskweave_lib::device::Device;
use prost::Message;
use tauri::async_runtime::{block_on, spawn};
use tokio::sync::watch;
use tonic::body::Body;
use tonic::codegen::tokio_stream::Stream;
use tonic::codegen::{http, BoxFuture, Context, Pin, Poll, Service};
use tonic::server::{Grpc, NamedService, ServerStreamingService, UnaryService};
use tonic::transport::Server;
use tonic::{Request, Response, Status};
use tonic_prost::ProstCodec;

const TOKEN: &str = "secret";

/// Writes down what it is asked, and shows one picture for each stream and then stays still.
#[derive(Clone, Default)]
struct Emulator {
    asked: Arc<Mutex<Vec<String>>>,
    open_streams: Arc<watch::Sender<()>>,
}

/// One method of it.
struct Method<A, B>(Emulator, fn(&Emulator, A) -> B);

impl<A: Send + 'static, B: Send + 'static> UnaryService<A> for Method<A, B> {
    type Response = B;
    type Future = BoxFuture<Response<B>, Status>;

    fn call(&mut self, request: Request<A>) -> Self::Future {
        let answer = check(&request).map(|()| Response::new(self.1(&self.0, request.into_inner())));
        Box::pin(async { answer })
    }
}

fn check<A>(request: &Request<A>) -> Result<(), Status> {
    let token = request.metadata().get("authorization");
    match token.is_some_and(|token| token == format!("Bearer {TOKEN}").as_str()) {
        true => Ok(()),
        false => Err(Status::unauthenticated("")),
    }
}

struct Pictures {
    first: Option<Image>,
    _open: watch::Receiver<()>,
}

impl Stream for Pictures {
    type Item = Result<Image, Status>;

    fn poll_next(mut self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        match self.first.take() {
            Some(image) => Poll::Ready(Some(Ok(image))),
            None => Poll::Pending,
        }
    }
}

struct Show(Emulator);

impl ServerStreamingService<ImageFormat> for Show {
    type Response = Image;
    type ResponseStream = Pictures;
    type Future = BoxFuture<Response<Pictures>, Status>;

    fn call(&mut self, request: Request<ImageFormat>) -> Self::Future {
        let format = request.into_inner();
        let pixels = (format.width * format.height * 4) as usize;
        let first = Some(Image {
            image: vec![9; pixels],
            format: Some(format),
            seq: 0,
        });
        let _open = self.0.open_streams.subscribe();
        Box::pin(async { Ok(Response::new(Pictures { first, _open })) })
    }
}

impl Emulator {
    fn note(&self, what: String) -> Empty {
        self.asked.lock().unwrap().push(what);
        Empty {}
    }

    async fn unary<A, B>(
        self,
        act: fn(&Self, A) -> B,
        call: http::Request<Body>,
    ) -> http::Response<Body>
    where
        A: Message + Default + 'static,
        B: Message + Default + 'static,
    {
        let mut server = Grpc::new(ProstCodec::<B, A>::default());
        server.unary(Method(self, act), call).await
    }

    async fn answer(self, call: http::Request<Body>) -> http::Response<Body> {
        let path = call.uri().path().to_string();
        match path.rsplit('/').next().unwrap() {
            "getStatus" => {
                let status = |_: &Self, _: Empty| EmulatorStatus { booted: true };
                self.unary(status, call).await
            }
            "getScreenshot" => {
                let shot = |_: &Self, _: ImageFormat| Image {
                    format: Some(ImageFormat {
                        format: 2,
                        width: 2560,
                        height: 1600,
                    }),
                    ..Image::default()
                };
                self.unary(shot, call).await
            }
            "sendTouch" => {
                let touch = |emulator: &Self, event: TouchEvent| {
                    let Touch { x, y, pressure, .. } = event.touches[0];
                    emulator.note(format!("touch {x} {y} {pressure}"))
                };
                self.unary(touch, call).await
            }
            "setClipboard" => {
                let clip = |emulator: &Self, clip: ClipData| emulator.note(clip.text);
                self.unary(clip, call).await
            }
            "sendKey" => {
                let key = |emulator: &Self, event: KeyboardEvent| emulator.note(event.key);
                self.unary(key, call).await
            }
            "streamScreenshot" => {
                let mut server = Grpc::new(ProstCodec::<Image, ImageFormat>::default());
                server.server_streaming(Show(self), call).await
            }
            other => panic!("{other}"),
        }
    }
}

impl NamedService for Emulator {
    const NAME: &'static str = "android.emulation.control.EmulatorController";
}

impl Service<http::Request<Body>> for Emulator {
    type Response = http::Response<Body>;
    type Error = Infallible;
    type Future = BoxFuture<Self::Response, Infallible>;

    fn poll_ready(&mut self, _: &mut Context<'_>) -> Poll<Result<(), Infallible>> {
        Poll::Ready(Ok(()))
    }

    fn call(&mut self, call: http::Request<Body>) -> Self::Future {
        let emulator = self.clone();
        Box::pin(async { Ok(emulator.answer(call).await) })
    }
}

async fn start() -> (Emulator, u16) {
    let free = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let port = free.local_addr().unwrap().port();
    drop(free);
    (start_on(port), port)
}

fn start_on(port: u16) -> Emulator {
    let address = (Ipv4Addr::LOCALHOST, port).into();
    let emulator = Emulator::default();
    let service = emulator.clone();
    spawn(async move { Server::builder().add_service(service).serve(address).await });
    emulator
}

async fn connect(port: u16, token: &str) -> Control {
    for _ in 0..100 {
        if let Ok(control) = Control::connect(port, token).await {
            return control;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    panic!("the stand-in did not start");
}

#[test]
fn input_reaches_the_device_in_order_and_only_with_the_token() {
    block_on(async {
        let (emulator, port) = start().await;
        let control = connect(port, TOKEN).await;
        assert!(control.status().await.unwrap().booted);
        assert_eq!(control.size().await.unwrap(), (2560, 1600));
        let touch = Touch {
            x: 3,
            y: 4,
            identifier: 0,
            pressure: 1,
        };
        control.touch(touch).await.unwrap();
        control.type_text("안녕 👋").await.unwrap();
        control.key("GoBack").await.unwrap();
        let asked = emulator.asked.lock().unwrap().clone();
        assert_eq!(asked, ["touch 3 4 1", "안녕 👋", "Paste", "GoBack"]);

        let stranger = connect(port, "wrong").await;
        assert!(stranger.status().await.is_err());
    });
}

#[test]
fn a_page_gets_each_picture_once_and_another_size_at_once() {
    block_on(async {
        let (emulator, port) = start().await;
        let control = connect(port, TOKEN).await;
        let screen = Arc::new(Screen::default());
        let head = |bytes: &[u8]| {
            let value = |at: usize| u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap());
            (value(0), value(4), value(8))
        };

        let first = screen.next(&control, 0, (4, 2)).await;
        let (number, width, height) = head(&first);
        assert_eq!((width, height, first.len()), (4, 2, 12 + 32));
        assert_eq!(first[12..], [9; 32]);

        // A page that comes back sees the last picture again, also when the screen is still.
        assert_eq!(screen.next(&control, 0, (4, 2)).await, first);
        assert_eq!(emulator.open_streams.receiver_count(), 1);

        // Still, so that there is nothing to show until the wait is over.
        let again = screen.next(&control, number, (4, 2));
        let again = tokio::time::timeout(Duration::from_millis(300), again);
        assert!(again.await.is_err());

        let other = screen.next(&control, number, (2, 1)).await;
        assert_eq!((head(&other).1, head(&other).2), (2, 1));
        // The old size is not sent any longer.
        for _ in 0..200 {
            if emulator.open_streams.receiver_count() == 1 {
                return;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        panic!("the old stream goes on");
    });
}

fn program(path: &Path, script: &str) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, format!("#!/bin/sh\n{script}\n")).unwrap();
    fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
}

fn wait_until(what: &str, done: impl Fn() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(20);
    while !done() {
        assert!(Instant::now() < deadline, "{what}");
        thread::sleep(Duration::from_millis(50));
    }
}

/// The emulator still answers while it saves its state. It took 18 seconds on a real Mac, here 9.
#[test]
fn an_app_opened_again_starts_the_device_after_the_old_one_ended() {
    // The device's name and port are fixed, so a real one that is on would be taken for the old one.
    if TcpListener::bind((Ipv4Addr::LOCALHOST, CONTROL_PORT)).is_err() {
        eprintln!("skipped: the device's port is in use");
        return;
    }
    let home = std::env::temp_dir().join(format!("deskweave-device-{}", std::process::id()));
    let running = home.join("Library/Caches/TemporaryItems/avd/running");
    fs::create_dir_all(home.join(format!(".android/avd/{DEVICE}.avd"))).unwrap();
    fs::create_dir_all(&running).unwrap();
    let port = CONTROL_PORT - 3000;
    let own = format!("port.serial={port}\navd.id={DEVICE}\ngrpc.token={TOKEN}\n");
    let reachable = running.join("pid_1.ini");
    fs::write(&reachable, own).unwrap();

    let mut old = Command::new("sleep")
        .arg0(format!("qemu-system-test -avd {DEVICE}"))
        .arg("60")
        .spawn()
        .unwrap();
    let (ended, started) = (home.join("ended"), home.join("started"));
    let mut sdk = Sdk::new(&home);
    sdk.folder = home.join("sdk");
    let end = format!(
        "case \"$*\" in *'emu kill') sleep 9; touch '{}'; rm '{}'; kill {};; esac",
        ended.display(),
        reachable.display(),
        old.id()
    );
    program(&sdk.folder.join("platform-tools/adb"), &end);
    let start = format!(
        "test -e '{}' && echo after >> '{}'",
        ended.display(),
        started.display()
    );
    program(&sdk.folder.join("emulator/emulator"), &start);
    start_on(CONTROL_PORT);
    block_on(connect(CONTROL_PORT, TOKEN));

    // One that outlived a crash is taken over as it is.
    let first = Device::new(sdk.clone());
    first.start(false);
    wait_until("the running device is not used", || first.is_ready());
    assert!(!started.exists());

    first.leave();
    Device::new(sdk).start(false);
    let reaped = thread::spawn(move || old.wait());
    wait_until("the device stays off", || {
        fs::read_to_string(&started).is_ok_and(|when| when == "after\n")
    });
    reaped.join().unwrap().unwrap();
    fs::remove_dir_all(&home).unwrap();
}
