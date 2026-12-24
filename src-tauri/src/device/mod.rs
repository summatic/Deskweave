//! The Android virtual device, shown inside the app. The app starts the emulator without a window,
//! gets its screen from the emulator's own control service, and passes on what the user presses and
//! types. Only the personal window has it, and only the user drives it: agents reach neither the
//! service nor adb, see `sdk::closed_to_agents`.

pub mod control;
pub mod screen;
pub mod sdk;

use std::path::Path;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use serde::Serialize;
use tauri::ipc::Response;
use tauri::{AppHandle, Manager, State as Managed, WebviewWindow};

use crate::kakao::{self, Kakao};
use crate::space::{Space, SpaceDirs};
use control::{Control, Touch};
use screen::Screen;
use sdk::{own_serial, Sdk, CONTROL_PORT};

const POLL: Duration = Duration::from_millis(500);
/// The first start of a device takes longer than any later one.
const MOST_STARTING: Duration = Duration::from_secs(180);
const MOST_STOPPING: Duration = Duration::from_secs(60);
/// How long one takes at most to end after the app that had it closed.
const LEAVING: Duration = Duration::from_secs(8);
const KEYS: &[&str] = &[
    "GoBack",
    "GoHome",
    "AppSwitch",
    "Enter",
    "Backspace",
    "Delete",
    "ArrowUp",
    "ArrowDown",
    "ArrowLeft",
    "ArrowRight",
];

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum State {
    /// There is no device with the right name.
    Missing,
    Off,
    Starting,
    On,
    Stopping,
    /// On, but in a window of its own that something else opened.
    Elsewhere,
}

/// The way to a device that is on, and the size of its screen in pixels, as it counts touches.
type Ready = (Control, (u32, u32));

struct Known {
    state: State,
    /// Why the last start or stop failed.
    problem: Option<String>,
    control: Option<Control>,
    /// In pixels, as the device counts touches.
    size: (u32, u32),
}

struct Inner {
    sdk: Sdk,
    known: Mutex<Known>,
    screen: Arc<Screen>,
    /// Held while text goes in, because it takes the clipboard.
    typing: tokio::sync::Mutex<()>,
}

#[derive(Clone)]
pub struct Device(Arc<Inner>);

#[derive(Serialize)]
pub struct View {
    state: State,
    problem: Option<String>,
    size: (u32, u32),
    /// The app is pressing something itself, so the user's touches have to wait.
    busy: bool,
}

impl Device {
    pub fn new(sdk: Sdk) -> Self {
        Self(Arc::new(Inner {
            sdk,
            known: Mutex::new(Known {
                state: State::Off,
                problem: None,
                control: None,
                size: (0, 0),
            }),
            screen: Arc::default(),
            typing: tokio::sync::Mutex::default(),
        }))
    }

    /// Starts the device with the app if the user has KakaoTalk switched on.
    pub fn open(app: &AppHandle) -> Result<Self, String> {
        let home = app.path().home_dir().map_err(|err| err.to_string())?;
        let device = Self::new(Sdk::new(&home));
        if wants_device(&home) {
            device.start(false);
        }
        Ok(device)
    }

    /// Begins to start it, unless it is already on or on its way. The same device cannot run twice, so
    /// one that something else opened is ended first if `take_over`, and left alone otherwise.
    pub fn start(&self, take_over: bool) {
        {
            let mut known = self.0.known.lock().unwrap();
            if [State::Starting, State::On, State::Stopping].contains(&known.state) {
                return;
            }
            known.state = State::Starting;
            known.problem = None;
        }
        let device = self.clone();
        thread::spawn(move || {
            let up = device.bring_up(take_over);
            let mut known = device.0.known.lock().unwrap();
            match up {
                Ok(Some((control, size))) => {
                    known.state = State::On;
                    known.control = Some(control);
                    known.size = size;
                }
                Ok(None) => known.state = State::Elsewhere,
                Err(problem) => {
                    known.state = State::Off;
                    known.problem = Some(problem);
                }
            }
        });
    }

    fn bring_up(&self, take_over: bool) -> Result<Option<Ready>, String> {
        let sdk = &self.0.sdk;
        if !sdk.has_device() {
            return Err(format!("{} 가상 기기가 없습니다.", sdk::DEVICE));
        }
        let mut fresh = false;
        // It outlived the app, or is still ending since the app closed.
        if self.connect().is_some() {
            thread::sleep(LEAVING);
        }
        if self.connect().is_none() {
            if sdk.is_running() {
                if let Some(serial) = sdk.serial()? {
                    if !take_over {
                        return Ok(None);
                    }
                    sdk.stop(&serial)?;
                }
                self.wait_for_end()?;
            }
            sdk.start()?;
            fresh = true;
        }
        let deadline = Instant::now() + MOST_STARTING;
        while Instant::now() < deadline {
            if let Some(ready) = self.connect().and_then(ready) {
                if fresh {
                    sdk.prepare();
                }
                return Ok(Some(ready));
            }
            thread::sleep(POLL);
        }
        Err("가상 기기가 제때 켜지지 않았습니다.".into())
    }

    fn connect(&self) -> Option<Control> {
        let token = self.0.sdk.token()?;
        tauri::async_runtime::block_on(async {
            let control = Control::connect(CONTROL_PORT, &token).await.ok()?;
            control.status().await.ok().map(|_| control)
        })
    }

    /// Its disk is free only after that.
    fn wait_for_end(&self) -> Result<(), String> {
        let deadline = Instant::now() + MOST_STOPPING;
        while Instant::now() < deadline {
            if !self.0.sdk.is_running() {
                return Ok(());
            }
            thread::sleep(POLL);
        }
        Err("가상 기기가 제때 꺼지지 않았습니다.".into())
    }

    pub fn stop(&self) {
        {
            let mut known = self.0.known.lock().unwrap();
            if known.state != State::On {
                return;
            }
            known.state = State::Stopping;
            known.problem = None;
            known.control = None;
        }
        let device = self.clone();
        thread::spawn(move || {
            let ended = device.0.sdk.stop(&own_serial());
            let ended = ended.and_then(|()| device.wait_for_end());
            let mut known = device.0.known.lock().unwrap();
            known.state = State::Off;
            known.problem = ended.err();
        });
    }

    /// With the app. The emulator saves its state by itself after that.
    pub fn leave(&self) {
        let known = self.0.known.lock().unwrap();
        if [State::Starting, State::On].contains(&known.state) {
            let _ = self.0.sdk.stop(&own_serial());
        }
    }

    /// Notices what happened to the device outside the app.
    fn look(&self) -> (State, Option<String>, (u32, u32)) {
        let sdk = &self.0.sdk;
        let state = self.0.known.lock().unwrap().state;
        let now = match state {
            _ if !sdk.has_device() => State::Missing,
            State::On if !sdk.is_running() => State::Off,
            State::Off | State::Missing | State::Elsewhere => match sdk.serial() {
                Ok(Some(_)) => State::Elsewhere,
                _ => State::Off,
            },
            state => state,
        };
        let mut known = self.0.known.lock().unwrap();
        // Something may have begun in the meantime.
        if known.state == state && now != state {
            known.state = now;
            known.control = known.control.take().filter(|_| now == State::On);
        }
        (known.state, known.problem.clone(), known.size)
    }

    fn control(&self) -> Result<Control, String> {
        let known = self.0.known.lock().unwrap();
        let control = known.control.clone();
        control.ok_or_else(|| "가상 기기가 꺼져 있습니다.".into())
    }

    /// Whether something can be done on the device now. Starts it if it is off.
    pub fn is_ready(&self) -> bool {
        let ready = [State::On, State::Elsewhere].contains(&self.look().0);
        if !ready {
            self.start(false);
        }
        ready
    }

    async fn type_text(&self, text: &str) -> Result<(), String> {
        let control = self.control()?;
        let _typing = self.0.typing.lock().await;
        control.type_text(text).await.map_err(lost)
    }
}

fn wants_device(home: &Path) -> bool {
    let settings = SpaceDirs::new(home, Space::Personal).settings;
    kakao::Settings::load(&settings).is_ok_and(|settings| settings.enabled)
}

/// Once it has booted, and how large its screen is.
fn ready(control: Control) -> Option<Ready> {
    let size = tauri::async_runtime::block_on(async {
        let status = control.status().await.ok()?;
        match status.booted {
            true => control.size().await.ok(),
            false => None,
        }
    })?;
    (size.0 > 0).then_some((control, size))
}

fn pixel(part: f64, length: u32) -> i32 {
    let last = f64::from(length.saturating_sub(1));
    (part.clamp(0.0, 1.0) * last).round() as i32
}

fn lost(status: tonic::Status) -> String {
    format!("가상 기기가 답하지 않습니다: {}", status.message())
}

fn only_personal(window: &WebviewWindow) -> Result<(), String> {
    match Space::from_label(window.label()) {
        Some(Space::Personal) => Ok(()),
        _ => Err("가상 기기는 이 창에서 쓸 수 없습니다. 다른 창에서 쓰세요.".into()),
    }
}

#[tauri::command(async)]
pub fn device_view(
    window: WebviewWindow,
    device: Managed<'_, Device>,
    kakao: Managed<'_, Kakao>,
) -> Result<View, String> {
    only_personal(&window)?;
    let (state, problem, size) = device.look();
    Ok(View {
        state,
        problem,
        size,
        busy: kakao.is_pressing(),
    })
}

#[tauri::command(async)]
pub fn device_start(window: WebviewWindow, device: Managed<'_, Device>) -> Result<(), String> {
    only_personal(&window)?;
    device.start(true);
    Ok(())
}

#[tauri::command(async)]
pub fn device_stop(
    window: WebviewWindow,
    device: Managed<'_, Device>,
    kakao: Managed<'_, Kakao>,
) -> Result<(), String> {
    only_personal(&window)?;
    if kakao.is_pressing() {
        return Err("카카오톡에 글을 보내는 중입니다. 끝난 뒤에 꺼 주세요.".into());
    }
    device.stop();
    Ok(())
}

#[tauri::command]
pub async fn device_picture(
    window: WebviewWindow,
    device: Managed<'_, Device>,
    after: u32,
    width: u32,
    height: u32,
) -> Result<Response, String> {
    only_personal(&window)?;
    let control = device.control()?;
    let bytes = device.0.screen.next(&control, after, (width, height));
    Ok(Response::new(bytes.await))
}

/// `x` and `y` go from 0 to 1 over the screen. `down` is false when the finger is lifted.
#[tauri::command]
pub async fn device_touch(
    window: WebviewWindow,
    device: Managed<'_, Device>,
    kakao: Managed<'_, Kakao>,
    x: f64,
    y: f64,
    down: bool,
) -> Result<(), String> {
    only_personal(&window)?;
    // A finger that is already down may always be lifted.
    if down && kakao.is_pressing() {
        return Ok(());
    }
    let (width, height) = device.0.known.lock().unwrap().size;
    let touch = Touch {
        x: pixel(x, width),
        y: pixel(y, height),
        identifier: 0,
        pressure: i32::from(down),
    };
    device.control()?.touch(touch).await.map_err(lost)
}

#[tauri::command]
pub async fn device_key(
    window: WebviewWindow,
    device: Managed<'_, Device>,
    kakao: Managed<'_, Kakao>,
    key: String,
) -> Result<(), String> {
    only_personal(&window)?;
    if kakao.is_pressing() {
        return Ok(());
    }
    if !KEYS.contains(&key.as_str()) {
        return Err("가상 기기에 없는 키입니다.".into());
    }
    device.control()?.key(&key).await.map_err(lost)
}

#[tauri::command]
pub async fn device_text(
    window: WebviewWindow,
    device: Managed<'_, Device>,
    kakao: Managed<'_, Kakao>,
    text: String,
) -> Result<(), String> {
    only_personal(&window)?;
    if kakao.is_pressing() {
        return Err("카카오톡에 글을 보내는 중입니다. 잠시 뒤에 다시 해 주세요.".into());
    }
    device.type_text(&text).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_touch_never_leaves_the_screen() {
        assert_eq!(
            [-0.5, 0.0, 0.5, 1.0, 7.0].map(|at| pixel(at, 101)),
            [0, 0, 50, 100, 100]
        );
        assert_eq!(pixel(0.5, 0), 0);
    }
}
