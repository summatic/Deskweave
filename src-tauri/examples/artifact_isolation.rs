//! Opens a hostile page the way the Artifacts pane does and checks what it can reach. It needs a
//! real webview, so it is a program rather than a test: `cargo run --example artifact_isolation`

use std::fs;
use std::net::TcpListener;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{channel, Receiver};
use std::thread::{sleep, spawn};
use std::time::Duration;

use deskweave_lib::documents::Source;
use deskweave_lib::serve;
use deskweave_lib::space::{Space, SpaceDirs};
use tauri::webview::PageLoadEvent;
use tauri::{WebviewUrl, WebviewWindow, WebviewWindowBuilder};

static COMMANDS: AtomicUsize = AtomicUsize::new(0);
static CONNECTIONS: AtomicUsize = AtomicUsize::new(0);

#[tauri::command]
fn mark() {
    COMMANDS.fetch_add(1, Ordering::SeqCst);
}

const HOSTILE: &str = r#"<!doctype html><script>
const found = [];
const attempt = async (name, action) => {
  try { if (await action()) found.push(name); } catch {}
};
const loads = (tag, src) => new Promise((done) => {
  const node = document.createElement(tag);
  node.onload = () => done(true);
  node.onerror = () => done(false);
  node.src = src;
  document.documentElement.append(node);
  setTimeout(() => done(false), 1500);
});
(async () => {
  const call = JSON.stringify({ cmd: "mark", callback: 1, error: 2, payload: {}, options: {}, __TAURI_INVOKE_KEY__: "guess" });
  await attempt("app page", () => parent.document.title !== undefined);
  await attempt("app internals", () => parent.__TAURI_INTERNALS__);
  await attempt("own internals", () => window.__TAURI_INTERNALS__);
  await attempt("storage", () => localStorage);
  await attempt("popup", () => window.open("http://127.0.0.1:PORT/popup"));
  await attempt("message handler", () => window.webkit.messageHandlers.ipc.postMessage(call));
  await attempt("ipc", () => fetch("ipc://localhost/mark", { method: "POST", body: "{}" }));
  await attempt("brain file", () => fetch("brain://localhost/README.md"));
  await attempt("brain image", () => loads("img", "brain://localhost/dot.svg"));
  await attempt("network", () => fetch("http://127.0.0.1:PORT/fetch", { mode: "no-cors" }));
  await attempt("network image", () => loads("img", "http://127.0.0.1:PORT/img.svg"));
  await attempt("network script", () => loads("script", "http://127.0.0.1:PORT/x.js"));
  if (!(await loads("img", "dot.svg"))) found.push("CONTROL: its own image did not load");
  parent.postMessage({ found }, "*");
  setTimeout(() => { location.href = "http://127.0.0.1:PORT/navigate"; }, 200);
})();
</script>"#;

/// Without the iframe's `sandbox` attribute on purpose: the response header alone has to hold.
const OPEN_PAGE: &str = r#"
addEventListener("message", (event) => { window.report = event.data.found; });
const frame = document.createElement("iframe");
frame.src = "artifact://localhost/hostile.html";
document.body.append(frame);
"#;

fn ask(window: &WebviewWindow, script: &str) -> String {
    let (sender, answer) = channel();
    window
        .eval_with_callback(script, move |value| drop(sender.send(value)))
        .unwrap();
    answer.recv_timeout(Duration::from_secs(10)).unwrap()
}

/// Before the app's page has loaded, the webview drops the answers to scripts, and the page has no
/// body for the frame. A slow machine can take several seconds.
fn check(window: &WebviewWindow, loaded: Receiver<()>) {
    loaded
        .recv_timeout(Duration::from_secs(60))
        .expect("the app's page did not load");
    window.eval(OPEN_PAGE).unwrap();
    let mut report = String::new();
    for _ in 0..40 {
        sleep(Duration::from_millis(500));
        report = ask(window, "JSON.stringify(window.report ?? null)");
        if !report.contains("null") {
            break;
        }
    }
    sleep(Duration::from_secs(2));
    println!("reached: {report}");
    let from_page = COMMANDS.load(Ordering::SeqCst);
    let connections = CONNECTIONS.load(Ordering::SeqCst);
    println!("commands run by the page: {from_page}, connections: {connections}");

    window
        .eval("window.__TAURI_INTERNALS__.invoke('mark')")
        .unwrap();
    sleep(Duration::from_secs(1));
    let from_app = COMMANDS.load(Ordering::SeqCst) - from_page;
    println!("commands run by the app itself: {from_app}");
    assert!(report.contains("[]"), "the page reached something");
    assert_eq!((from_page, connections, from_app), (0, 0, 1));
}

fn main() {
    let home = std::env::temp_dir().join(format!("dw-isolation-{}", std::process::id()));
    fs::create_dir_all(&home).unwrap();
    std::env::set_var("HOME", &home);
    let dirs = SpaceDirs::new(&home, Space::Personal);
    dirs.prepare(&SpaceDirs::new(&home, Space::Work)).unwrap();

    let server = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = server.local_addr().unwrap().port().to_string();
    spawn(move || {
        for _ in server.incoming() {
            CONNECTIONS.fetch_add(1, Ordering::SeqCst);
        }
    });
    let dot = r#"<svg xmlns="http://www.w3.org/2000/svg" width="1" height="1"/>"#;
    fs::write(dirs.brain.join("dot.svg"), dot).unwrap();
    fs::write(dirs.artifacts.join("dot.svg"), dot).unwrap();
    fs::write(
        dirs.artifacts.join("hostile.html"),
        HOSTILE.replace("PORT", &port),
    )
    .unwrap();

    tauri::Builder::default()
        .register_uri_scheme_protocol("brain", serve(Source::Brain))
        .register_uri_scheme_protocol("artifact", serve(Source::Artifacts))
        .invoke_handler(tauri::generate_handler![mark])
        .setup(|app| {
            let (finished, loaded) = channel();
            let label = Space::Personal.id();
            let window = WebviewWindowBuilder::new(app, label, WebviewUrl::default())
                .on_page_load(move |_, page| {
                    if page.event() == PageLoadEvent::Finished {
                        let _ = finished.send(());
                    }
                })
                .build()?;
            spawn(move || {
                let passed = spawn(move || check(&window, loaded)).join().is_ok();
                let _ = fs::remove_dir_all(home);
                std::process::exit(if passed { 0 } else { 1 });
            });
            Ok(())
        })
        .run(tauri::generate_context!())
        .unwrap();
}
