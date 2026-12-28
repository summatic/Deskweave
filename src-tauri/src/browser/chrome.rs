//! The user's Google Chrome, for the two things that Lightpanda cannot do: signing in with the
//! passwords of the Mac, and pictures of a page.
//!
//! It runs outside the guard, because macOS cannot start Chrome's own sandbox inside another one. So
//! agents never get to it themselves: the app takes the picture and hands it over.

use std::ffi::OsString;
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc::{channel, Receiver};
use std::thread;
use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::herdr::find_programs;
use crate::network::Network;

/// Names another Chrome, for the tests.
pub const CHROME: &str = "DESKWEAVE_CHROME";

const ANSWER_TIME: Duration = Duration::from_secs(20);
const LOAD_TIME: Duration = Duration::from_secs(20);
/// For what a page draws only after it has loaded.
const SETTLE_TIME: Duration = Duration::from_millis(500);
const WIDTH: u32 = 1280;
const HEIGHT: u32 = 800;
/// How the folders of the profiles for one picture begin.
const PICTURE: &str = "picture-";
/// Models take no picture that is much higher.
const MOST_HEIGHT: f64 = 6000.0;

/// The first question of every new profile is left out, and session logins are kept over a restart,
/// which Chrome does only when it opens the last pages again.
const ALWAYS: [&str; 3] = [
    "--no-first-run",
    "--no-default-browser-check",
    "--restore-last-session",
];

pub fn find(home: &Path) -> Option<PathBuf> {
    if let Some(chosen) = std::env::var_os(CHROME) {
        return Some(PathBuf::from(chosen)).filter(|path| path.is_file());
    }
    if cfg!(target_os = "macos") {
        let app = "Applications/Google Chrome.app/Contents/MacOS/Google Chrome";
        return [Path::new("/"), home]
            .map(|root| root.join(app))
            .into_iter()
            .find(|path| path.is_file());
    }
    find_programs("google-chrome", home).into_iter().next()
}

/// Opens a window in which the user signs in. Nothing can steer it: a site sees the same Chrome as ever.
pub fn window(program: &Path, profile: &Path, home: &Path, url: &str) -> Result<Child, String> {
    if is_open(profile) {
        return Err(
            "앞서 연 로그인 창이 아직 열려 있습니다. 그 Chrome을 종료한 뒤 다시 시도해 주세요."
                .into(),
        );
    }
    Command::new(program)
        .arg(profile_option(profile))
        .args(ALWAYS)
        .args(proxy(home))
        .arg(url)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|err| format!("Chrome을 열지 못했습니다: {err}"))
}

/// Whether the user sees a window of this process. On macOS Chrome goes on without one, and still lists
/// those that were closed, as it does those on another desktop.
#[cfg(target_os = "macos")]
pub fn is_visible(process: i32) -> bool {
    use objc2_core_graphics::{CGWindowListCopyWindowInfo, CGWindowListOption};
    use objc2_foundation::{ns_string, NSArray, NSDictionary, NSNumber, NSString};
    let Some(windows) = CGWindowListCopyWindowInfo(CGWindowListOption::OptionOnScreenOnly, 0)
    else {
        return true;
    };
    // SAFETY: The two kinds of list are the same to macOS, and it documents what is in this one.
    let windows: &NSArray<NSDictionary<NSString>> =
        unsafe { &*(&*windows as *const _ as *const NSArray<NSDictionary<NSString>>) };
    windows.iter().any(|window| {
        let number = |key| {
            let value = window.objectForKey(key)?;
            Some(value.downcast_ref::<NSNumber>()?.intValue())
        };
        number(ns_string!("kCGWindowOwnerPID")) == Some(process)
            && number(ns_string!("kCGWindowLayer")) == Some(0)
    })
}

/// Elsewhere Chrome ends with its last window.
#[cfg(not(target_os = "macos"))]
pub fn is_visible(_process: i32) -> bool {
    true
}

/// Chrome keeps this while it uses the profile, and leaves it behind if it crashes.
fn is_open(profile: &Path) -> bool {
    UnixStream::connect(profile.join("SingletonSocket")).is_ok()
}

/// Every cookie of a profile whose window is closed. `forget` picks those to delete first.
pub fn cookies(
    program: &Path,
    profile: &Path,
    forget: impl Fn(&Value) -> bool,
) -> Result<Vec<Value>, String> {
    if is_open(profile) {
        return Err("로그인 창을 마친 뒤 다시 시도해 주세요.".into());
    }
    let mut options: Vec<OsString> = ALWAYS.map(OsString::from).to_vec();
    // It opens the last pages again, and those must not see this Chrome without a window.
    options.push("--host-resolver-rules=MAP * ~NOTFOUND".into());
    options.push("--no-proxy-server".into());
    let mut chrome = Chrome::start(program, profile, options)?;
    let read = |chrome: &mut Chrome| -> Result<Vec<Value>, String> {
        let mut answer = chrome.ask(None, "Storage.getCookies", json!({}))?;
        match answer["cookies"].take() {
            Value::Array(cookies) => Ok(cookies),
            _ => Err("Chrome의 로그인 상태를 읽지 못했습니다.".into()),
        }
    };
    let mut found = read(&mut chrome)?;
    if found.iter().any(&forget) {
        let page = chrome.page()?;
        for cookie in found.iter().filter(|cookie| forget(cookie)) {
            let mut which = json!({});
            for key in ["name", "domain", "path", "partitionKey"] {
                if !cookie[key].is_null() {
                    which[key] = cookie[key].clone();
                }
            }
            chrome.ask(Some(&page), "Network.deleteCookies", which)?;
        }
        found = read(&mut chrome)?;
    }
    chrome.close();
    Ok(found)
}

/// Removes what `picture` could not, such as after a crash. It holds logins.
pub fn clean(folder: &Path) {
    for entry in fs::read_dir(folder).into_iter().flatten().flatten() {
        if entry.file_name().to_string_lossy().starts_with(PICTURE) {
            let _ = fs::remove_dir_all(entry.path());
        }
    }
}

/// What `picture` shows.
pub struct Shot<'a> {
    pub url: &'a str,
    /// Down to the end of the page instead of what fits a screen.
    pub whole: bool,
    pub cookies: Vec<Value>,
    pub closed_ports: &'a [u16],
}

/// A PNG in Base64. The profile is made for this one picture in `folder`, so the login window can stay
/// open meanwhile.
pub fn picture(program: &Path, folder: &Path, home: &Path, shot: Shot) -> Result<String, String> {
    static COUNT: AtomicU32 = AtomicU32::new(0);
    let count = COUNT.fetch_add(1, Ordering::Relaxed);
    let profile = Folder(folder.join(format!("{PICTURE}{}-{count}", std::process::id())));
    fs::create_dir_all(&profile.0).map_err(|err| err.to_string())?;
    let mut options: Vec<OsString> = ALWAYS[..2].iter().map(OsString::from).collect();
    options.push(format!("--window-size={WIDTH},{HEIGHT}").into());
    options.push("--hide-scrollbars".into());
    // The guard does this for the other programs. It counts for frames and scripts of the page too.
    let closed = shot.closed_ports.iter();
    let closed: Vec<String> = closed
        .map(|port| format!("MAP *:{port} ~NOTFOUND"))
        .collect();
    options.push(format!("--host-resolver-rules={}", closed.join(",")).into());
    options.extend(proxy(home));
    let mut chrome = Chrome::start(program, &profile.0, options)?;
    let deny = json!({ "behavior": "deny" });
    chrome.ask(None, "Browser.setDownloadBehavior", deny)?;
    let cookies: Vec<Value> = shot.cookies.into_iter().map(to_set).collect();
    if !cookies.is_empty() {
        let cookies = json!({ "cookies": cookies });
        chrome.ask(None, "Storage.setCookies", cookies)?;
    }
    let page = chrome.page()?;
    let page = Some(page.as_str());
    chrome.ask(page, "Page.enable", json!({}))?;
    let went = chrome.ask(page, "Page.navigate", json!({ "url": shot.url }))?;
    if let Some(problem) = went["errorText"].as_str() {
        return Err(format!("{}: {problem}", shot.url));
    }
    // A page that never ends to load still has something to show.
    chrome.wait_for("Page.loadEventFired", LOAD_TIME);
    thread::sleep(SETTLE_TIME);
    let mut wanted = json!({ "format": "png" });
    if shot.whole {
        let size = chrome.ask(page, "Page.getLayoutMetrics", json!({}))?;
        let height = size["cssContentSize"]["height"].as_f64();
        let height = height.unwrap_or_default().clamp(HEIGHT.into(), MOST_HEIGHT);
        wanted["captureBeyondViewport"] = json!(true);
        wanted["clip"] = json!({ "x": 0, "y": 0, "width": WIDTH, "height": height, "scale": 1 });
    }
    let mut taken = chrome.ask(page, "Page.captureScreenshot", wanted)?;
    chrome.close();
    match taken["data"].take() {
        Value::String(data) => Ok(data),
        _ => Err("Chrome이 화면을 주지 않았습니다.".into()),
    }
}

/// Chrome gives a cookie out in another form than it takes one. One for a single host has no dot before
/// its domain, and would become one for all below it.
fn to_set(cookie: Value) -> Value {
    let mut set = json!({});
    for key in [
        "name",
        "value",
        "path",
        "secure",
        "httpOnly",
        "sameSite",
        "partitionKey",
    ] {
        if !cookie[key].is_null() {
            set[key] = cookie[key].clone();
        }
    }
    if cookie["session"] != true {
        set["expires"] = cookie["expires"].clone();
    }
    let domain = cookie["domain"].as_str().unwrap_or_default();
    if domain.starts_with('.') {
        set["domain"] = json!(domain);
    } else {
        let scheme = if cookie["secure"] == true {
            "https"
        } else {
            "http"
        };
        let path = cookie["path"].as_str().unwrap_or("/");
        set["url"] = json!(format!("{scheme}://{domain}{path}"));
    }
    set
}

fn profile_option(profile: &Path) -> OsString {
    let mut option = OsString::from("--user-data-dir=");
    option.push(profile);
    option
}

/// Chrome does not look at the environment on macOS.
fn proxy(home: &Path) -> Vec<OsString> {
    let Network { proxy, direct } = Network::of(home);
    if proxy.is_empty() {
        return Vec::new();
    }
    let direct = format!("--proxy-bypass-list={}", direct.replace(',', ";"));
    vec![format!("--proxy-server={proxy}").into(), direct.into()]
}

struct Folder(PathBuf);

impl Drop for Folder {
    fn drop(&mut self) {
        // Chrome's crash reporter runs in a group of its own, and makes the folder again if it is still
        // there. So the folder has to stay away for a while.
        let mut gone = 0;
        for _ in 0..100 {
            let _ = fs::remove_dir_all(&self.0);
            gone = if self.0.exists() { 0 } else { gone + 1 };
            if gone == 5 {
                return;
            }
            thread::sleep(Duration::from_millis(100));
        }
    }
}

/// A Chrome without a window, steered over two pipes. A port would be open to the agents.
struct Chrome {
    child: Child,
    stdin: ChildStdin,
    messages: Receiver<Value>,
    next_id: u64,
    events: Vec<String>,
}

impl Chrome {
    fn start(program: &Path, profile: &Path, options: Vec<OsString>) -> Result<Self, String> {
        // Chrome reads and writes on the numbers 3 and 4, which the shell can give it.
        let script = "exec 3<&0 4>&1 </dev/null >/dev/null; exec \"$0\" \"$@\"";
        let mut child = Command::new("/bin/sh")
            .args(["-c", script])
            .arg(program)
            .args(["--headless=new", "--remote-debugging-pipe"])
            .arg(profile_option(profile))
            .args(options)
            // So that `drop` finds the helpers that it starts.
            .process_group(0)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|err| format!("Chrome을 시작하지 못했습니다: {err}"))?;
        let stdin = child.stdin.take().expect("it is piped");
        let stdout = BufReader::new(child.stdout.take().expect("it is piped"));
        let (sender, messages) = channel();
        thread::spawn(move || {
            for message in stdout.split(0).map_while(Result::ok) {
                let message = serde_json::from_slice(&message).unwrap_or_default();
                if sender.send(message).is_err() {
                    break;
                }
            }
        });
        Ok(Self {
            child,
            stdin,
            messages,
            next_id: 0,
            events: Vec::new(),
        })
    }

    /// Opens an empty page. Returns what `ask` names it by.
    fn page(&mut self) -> Result<String, String> {
        let made = self.ask(None, "Target.createTarget", json!({ "url": "about:blank" }))?;
        let attach = json!({ "targetId": made["targetId"], "flatten": true });
        let joined = self.ask(None, "Target.attachToTarget", attach)?;
        let session = joined["sessionId"].as_str().unwrap_or_default();
        Ok(session.to_string())
    }

    fn ask(&mut self, page: Option<&str>, method: &str, params: Value) -> Result<Value, String> {
        self.next_id += 1;
        let id = self.next_id;
        let mut question = json!({ "id": id, "method": method, "params": params });
        if let Some(page) = page {
            question["sessionId"] = json!(page);
        }
        write!(self.stdin, "{question}\0")
            .and_then(|()| self.stdin.flush())
            .map_err(|err| format!("Chrome이 멈췄습니다: {err}"))?;
        let deadline = Instant::now() + ANSWER_TIME;
        while let Some(mut message) = self.next(deadline) {
            if message["id"] != id {
                continue;
            }
            return match message["error"]["message"].as_str() {
                Some(problem) => Err(format!("Chrome {method}: {problem}")),
                None => Ok(message["result"].take()),
            };
        }
        Err("Chrome이 답하지 않습니다.".into())
    }

    fn wait_for(&mut self, event: &str, time: Duration) {
        let deadline = Instant::now() + time;
        while !self.events.iter().any(|seen| seen == event) && self.next(deadline).is_some() {}
    }

    fn next(&mut self, deadline: Instant) -> Option<Value> {
        let left = deadline.saturating_duration_since(Instant::now());
        let message = self.messages.recv_timeout(left).ok()?;
        if let Some(event) = message["method"].as_str() {
            self.events.push(event.to_string());
        }
        Some(message)
    }

    /// Lets it write its profile down first.
    fn close(mut self) {
        let _ = self.ask(None, "Browser.close", json!({}));
        let deadline = Instant::now() + ANSWER_TIME;
        while Instant::now() < deadline && !self.has_ended() {
            thread::sleep(Duration::from_millis(20));
        }
    }
}

impl Chrome {
    /// Leaves its number taken, which `drop` still needs.
    fn has_ended(&self) -> bool {
        // SAFETY: `info` is a plain structure that the call fills in.
        unsafe {
            let mut info: libc::siginfo_t = std::mem::zeroed();
            let how = libc::WEXITED | libc::WNOHANG | libc::WNOWAIT;
            let done = libc::waitid(libc::P_PID, self.child.id(), &mut info, how);
            done != 0 || info.si_signo != 0
        }
    }
}

/// Also ends the helpers, which can outlive it for a while and write to the profile.
impl Drop for Chrome {
    fn drop(&mut self) {
        let group = -(self.child.id() as i32);
        // SAFETY: These only send signals. The number of the group cannot belong to another one yet,
        // because the child has not been waited for.
        unsafe { libc::kill(group, libc::SIGKILL) };
        let _ = self.child.wait();
        for _ in 0..50 {
            // SAFETY: Signal 0 only asks whether anyone is left.
            if unsafe { libc::kill(group, 0) } != 0 {
                return;
            }
            thread::sleep(Duration::from_millis(100));
        }
    }
}

#[cfg(all(test, target_os = "macos"))]
mod tests {
    #[test]
    fn a_process_without_a_window_is_not_visible() {
        assert!(!super::is_visible(std::process::id() as i32));
    }
}
