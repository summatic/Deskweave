//! The browser of the space's agents. They reach it as an MCP server that the app runs, because the
//! logins in it must stay closed to them.
//!
//! Lightpanda reads and searches, Chrome takes pictures. Where a site wants a login, the user signs in
//! in a Chrome window of the space, with the passwords of the Mac, and the app then gives the site's
//! cookies to both. No password passes through the app.

pub mod chrome;
pub mod lightpanda;
mod server;

use std::collections::HashMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::Child;
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tauri::{State, Url, WebviewWindow};

use crate::attention::{now, Item, Open, Turn};
use crate::drive::random;
use crate::guard::Guard;
use crate::herdr::find_programs;
use crate::language;
use crate::mcp;
use crate::space::{replace_file, restrict_to_owner, Space, SpaceDirs};
use lightpanda::Lightpanda;
use server::Server;

/// What agents and the bot settings call it.
pub const SERVER: &str = "deskweave-browser";
/// Apple's own extension for the passwords of the Mac.
const PASSWORDS: &str =
    "https://chromewebstore.google.com/detail/icloud-passwords/pejdijmoenmkgeppbflobdenhhabjlaj";
/// Each takes up to a few hundred MB. A conversation that comes back opens its page again.
const MOST_READERS: usize = 4;
const LOOK_AGAIN: Duration = Duration::from_millis(300);
const IDLE_TIME: Duration = Duration::from_secs(10 * 60);
/// Until then Chrome may not have a window yet.
const START_TIME: Duration = Duration::from_secs(5);
/// A bot that reads a bad page could ask for anything, so it cannot fill the list.
const MOST_ASKED: usize = 10;

/// What the user chose, and what agents ask for.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(default)]
pub struct Kept {
    pub on: bool,
    /// Where the user has signed in.
    pub sites: Vec<Site>,
    /// Where an agent needs the user to.
    pub asked: Vec<Asked>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct Site {
    pub host: String,
    pub since: u64,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct Asked {
    pub host: String,
    pub url: String,
    pub reason: String,
    pub since: u64,
}

#[derive(Debug, Serialize)]
pub struct View {
    #[serde(flatten)]
    kept: Kept,
    lightpanda: bool,
    chrome: bool,
    window: Window,
    problem: Option<String>,
}

/// The Chrome window in which the user signs in.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum Window {
    #[default]
    Closed,
    /// `host` is `None` while it is open for the extension only.
    Open {
        host: Option<String>,
        #[serde(skip)]
        process: i32,
        #[serde(skip)]
        since: Instant,
    },
    /// It was closed, and the app takes over the login.
    Reading,
}

struct Reader {
    lightpanda: Lightpanda,
    used: Instant,
}

/// The one of one space.
pub struct Browser {
    dirs: SpaceDirs,
    kept: Mutex<Kept>,
    window: Mutex<Window>,
    problem: Mutex<Option<String>>,
    server: Mutex<Option<Server>>,
    /// One for each conversation, so that agents do not change each other's page.
    readers: Mutex<HashMap<String, Arc<Mutex<Option<Reader>>>>>,
    tools: Mutex<Vec<Value>>,
    /// One picture at a time, because each starts a Chrome.
    camera: Mutex<()>,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|err| err.into_inner())
}

impl Browser {
    pub fn new(dirs: SpaceDirs) -> Self {
        Self {
            kept: Mutex::new(kept(&dirs)),
            dirs,
            window: Mutex::default(),
            problem: Mutex::default(),
            server: Mutex::default(),
            readers: Mutex::default(),
            tools: Mutex::default(),
            camera: Mutex::default(),
        }
    }

    pub fn view(&self) -> View {
        View {
            kept: lock(&self.kept).clone(),
            lightpanda: self.lightpanda().is_ok(),
            chrome: self.chrome().is_ok(),
            window: lock(&self.window).clone(),
            problem: lock(&self.problem).clone(),
        }
    }

    fn lightpanda(&self) -> Result<PathBuf, String> {
        let found = find_programs("lightpanda", &self.dirs.home);
        let first = found.into_iter().next();
        first.ok_or_else(|| "Lightpanda가 설치되어 있지 않습니다.".into())
    }

    fn chrome(&self) -> Result<PathBuf, String> {
        chrome::find(&self.dirs.home)
            .ok_or_else(|| "Google Chrome이 설치되어 있지 않습니다.".into())
    }

    fn cookie_file(&self) -> PathBuf {
        self.dirs.browser.join("cookies").join("cookies.json")
    }

    fn profile(&self) -> PathBuf {
        self.dirs.browser.join("chrome")
    }

    fn make_folders(&self) -> io::Result<()> {
        fs::create_dir_all(self.dirs.browser.join("cookies"))?;
        fs::create_dir_all(self.profile())?;
        restrict_to_owner(&self.dirs.browser)
    }

    fn change(&self, change: impl FnOnce(&mut Kept)) -> Result<(), String> {
        let mut kept = lock(&self.kept);
        let mut next = kept.clone();
        change(&mut next);
        let text = serde_json::to_vec_pretty(&next).map_err(|err| err.to_string())?;
        self.make_folders()
            .and_then(|()| replace_file(&kept_file(&self.dirs), &text))
            .map_err(|err| format!("브라우저 설정을 저장하지 못했습니다: {err}"))?;
        *kept = next;
        Ok(())
    }

    /// Lets the space's agents use it, or no longer.
    pub fn switch(self: &Arc<Self>, on: bool) -> Result<(), String> {
        if on {
            self.lightpanda()?;
            self.serve().inspect_err(|_| self.stop())?;
        } else {
            self.stop();
            mcp::set(&self.dirs, SERVER, None)?;
        }
        self.change(|kept| {
            kept.on = on;
            kept.asked.retain(|_| on);
        })
    }

    fn serve(self: &Arc<Self>) -> Result<(), String> {
        let token = self.token()?;
        let port = self.dirs.space.browser_port();
        let mut server = lock(&self.server);
        if server.is_none() {
            let started = Server::start(self.clone(), port, &token)
                .map_err(|err| format!("포트 {port}을(를) 열지 못했습니다: {err}"))?;
            *server = Some(started);
        }
        drop(server);
        mcp::set(
            &self.dirs,
            SERVER,
            Some(json!({
                "type": "http",
                "url": format!("http://127.0.0.1:{port}/mcp"),
                "headers": { "Authorization": format!("Bearer {token}") },
            })),
        )
    }

    fn stop(&self) {
        drop(lock(&self.server).take());
        lock(&self.readers).clear();
    }

    /// Stays the same, because running agents have read it at their start.
    fn token(&self) -> Result<String, String> {
        let file = self.dirs.browser.join("token");
        if let Ok(token) = fs::read_to_string(&file) {
            return Ok(token);
        }
        let token = random()?;
        self.make_folders()
            .and_then(|()| replace_file(&file, token.as_bytes()))
            .map_err(|err| format!("브라우저를 준비하지 못했습니다: {err}"))?;
        Ok(token)
    }

    /// Lightpanda's tools that agents get. They are asked for only once: every conversation wants them,
    /// and few of them then open a page.
    fn tools(&self) -> Result<Vec<Value>, String> {
        let mut tools = lock(&self.tools);
        if tools.is_empty() {
            *tools = self.start_reader()?.tools()?;
        }
        Ok(tools.clone())
    }

    fn start_reader(&self) -> Result<Lightpanda, String> {
        self.make_folders().map_err(|err| err.to_string())?;
        Lightpanda::start(&self.lightpanda()?, &self.dirs, &self.cookie_file())
    }

    /// Runs one of Lightpanda's tools on the page of a conversation.
    fn read(&self, conversation: &str, params: &Value) -> Result<Value, String> {
        let place = {
            let mut readers = lock(&self.readers);
            let place = readers.entry(conversation.to_string()).or_default().clone();
            make_room(&mut readers, conversation);
            place
        };
        let mut reader = lock(&place);
        if reader.is_none() {
            *reader = Some(Reader {
                lightpanda: self.start_reader()?,
                used: Instant::now(),
            });
        }
        let running = reader.as_mut().expect("it was just started");
        running.used = Instant::now();
        let answer = running.lightpanda.call(params);
        // One that failed may still work on the last question.
        if answer.is_err() {
            *reader = None;
        }
        answer
    }

    fn close_idle(&self) {
        lock(&self.readers).retain(|_, place| match place.try_lock() {
            Ok(reader) => reader
                .as_ref()
                .is_none_or(|reader| reader.used.elapsed() < IDLE_TIME),
            Err(_) => true,
        });
    }

    fn take_picture(&self, url: &str, whole: bool) -> Result<String, String> {
        let url = web_address(url)?;
        let program = self.chrome()?;
        let other = SpaceDirs::new(&self.dirs.home, self.dirs.space.other());
        let guard =
            Guard::new(&self.dirs.home, &self.dirs, &other).map_err(|err| err.to_string())?;
        let shot = chrome::Shot {
            url: url.as_str(),
            whole,
            cookies: self.saved_cookies(),
            closed_ports: guard.closed_ports(),
        };
        let _camera = lock(&self.camera);
        chrome::picture(&program, &self.dirs.browser, &self.dirs.home, shot)
    }

    /// Puts a site on the list of what waits for the user.
    fn ask_for_login(&self, url: &str, reason: &str) -> Result<(), String> {
        let url = web_address(url)?;
        let host = host_of(&url)?;
        let kept = lock(&self.kept).clone();
        if kept.asked.iter().any(|asked| asked.host == host) {
            return Ok(());
        }
        if kept.asked.len() >= MOST_ASKED {
            return Err("사용자가 아직 답하지 않은 로그인 요청이 너무 많습니다.".into());
        }
        let reason = reason.split_whitespace().collect::<Vec<_>>().join(" ");
        let asked = Asked {
            host,
            url: url.into(),
            reason: reason.chars().take(200).collect(),
            since: now(),
        };
        self.change(|kept| kept.asked.push(asked))
    }

    pub fn dismiss(&self, host: &str) -> Result<(), String> {
        self.change(|kept| kept.asked.retain(|asked| asked.host != host))
    }

    /// Opens the window in which the user signs in to a site. It ends when the user closes Chrome, or
    /// with `finish`.
    pub fn sign_in(self: &Arc<Self>, address: &str) -> Result<(), String> {
        let address = address.trim();
        let url = if address.contains("://") {
            web_address(address)?
        } else {
            web_address(&format!("https://{address}"))?
        };
        let host = host_of(&url)?;
        self.open_window(url.as_str(), Some(host))
    }

    /// Opens the page of Apple's extension, which the user has to install once in every space.
    pub fn open_extension(self: &Arc<Self>) -> Result<(), String> {
        self.open_window(PASSWORDS, None)
    }

    fn open_window(self: &Arc<Self>, url: &str, host: Option<String>) -> Result<(), String> {
        let program = self.chrome()?;
        self.make_folders().map_err(|err| err.to_string())?;
        let mut window = lock(&self.window);
        if *window != Window::Closed {
            return Err("로그인 창이 이미 열려 있습니다.".into());
        }
        let child = chrome::window(&program, &self.profile(), &self.dirs.home, url)?;
        *lock(&self.problem) = None;
        *window = Window::Open {
            host: host.clone(),
            process: child.id() as i32,
            since: Instant::now(),
        };
        let browser = self.clone();
        thread::spawn(move || browser.wait_for_window(child, host));
        Ok(())
    }

    fn wait_for_window(&self, mut child: Child, host: Option<String>) {
        loop {
            // Under the lock, so that `finish` never sends its signal to a process that is over, whose
            // number another one may have by then.
            let mut window = lock(&self.window);
            if !matches!(child.try_wait(), Ok(None)) {
                *window = Window::Reading;
                break;
            }
            drop(window);
            thread::sleep(LOOK_AGAIN);
        }
        let done = host.map_or(Ok(()), |host| self.take_over(&host));
        *lock(&self.problem) = done.err();
        *lock(&self.window) = Window::Closed;
    }

    /// The user came back to the app. If they closed the window of Chrome before that, they are done.
    fn returned(&self) {
        let done = match *lock(&self.window) {
            Window::Open { process, since, .. } => {
                since.elapsed() > START_TIME && !chrome::is_visible(process)
            }
            _ => false,
        };
        if done {
            self.finish();
        }
    }

    /// Closes the window, as the user could.
    pub fn finish(&self) {
        if let Window::Open { process, .. } = *lock(&self.window) {
            // SAFETY: It only sends a signal, to a process that the app started.
            unsafe { libc::kill(process, libc::SIGTERM) };
        }
    }

    /// Gives the logins of the closed window to the agents' browser: of the sites on the list, not of
    /// everything that the user passed on the way.
    fn take_over(&self, host: &str) -> Result<(), String> {
        let found = chrome::cookies(&self.chrome()?, &self.profile(), |_| false)?;
        if !found.iter().any(|cookie| belongs(cookie, host)) {
            return Err(format!(
                "{host}에서 가져올 로그인 상태가 없습니다. 다시 열어 로그인을 마친 뒤 창을 닫아 주세요."
            ));
        }
        let mut sites = lock(&self.kept).sites.clone();
        sites.retain(|site| site.host != host);
        sites.push(Site {
            host: host.to_string(),
            since: now(),
        });
        self.save_cookies(found, &sites)?;
        self.change(|kept| {
            kept.sites = sites;
            kept.asked.retain(|asked| asked.host != host);
        })
    }

    /// Signs the agents out of a site.
    pub fn forget(&self, host: &str) -> Result<(), String> {
        if *lock(&self.window) != Window::Closed {
            return Err("로그인 창을 마친 뒤 다시 시도해 주세요.".into());
        }
        let mut sites = lock(&self.kept).sites.clone();
        sites.retain(|site| site.host != host);
        let stays = |cookie: &Value| sites.iter().any(|site| belongs(cookie, &site.host));
        let found = match self.chrome() {
            Ok(program) => chrome::cookies(&program, &self.profile(), |cookie| {
                belongs(cookie, host) && !stays(cookie)
            })?,
            // Its profile can no longer be changed, but agents only get what is in the file.
            Err(_) => self.saved_cookies(),
        };
        self.save_cookies(found, &sites)?;
        self.change(|kept| kept.sites = sites)
    }

    fn saved_cookies(&self) -> Vec<Value> {
        let text = fs::read(self.cookie_file()).unwrap_or_default();
        serde_json::from_slice(&text).unwrap_or_default()
    }

    fn save_cookies(&self, mut cookies: Vec<Value>, sites: &[Site]) -> Result<(), String> {
        cookies.retain(|cookie| sites.iter().any(|site| belongs(cookie, &site.host)));
        let text = serde_json::to_vec(&cookies).map_err(|err| err.to_string())?;
        replace_file(&self.cookie_file(), &text)
            .map_err(|err| format!("로그인 상태를 저장하지 못했습니다: {err}"))?;
        // Lightpanda reads the file only when it starts.
        lock(&self.readers).clear();
        Ok(())
    }
}

/// Ends the ones that were not used for the longest time. One at work is never ended.
fn make_room(readers: &mut HashMap<String, Arc<Mutex<Option<Reader>>>>, coming: &str) {
    while readers.len() > MOST_READERS {
        let oldest = readers
            .iter()
            .filter(|(conversation, _)| *conversation != coming)
            .filter_map(|(conversation, place)| {
                let reader = place.try_lock().ok()?;
                Some((reader.as_ref().map(|it| it.used), conversation.clone()))
            })
            .min();
        match oldest {
            Some((_, conversation)) => readers.remove(&conversation),
            None => return,
        };
    }
}

fn kept_file(dirs: &SpaceDirs) -> PathBuf {
    dirs.browser.join("browser.json")
}

fn kept(dirs: &SpaceDirs) -> Kept {
    let Ok(text) = fs::read(kept_file(dirs)) else {
        return Kept::default();
    };
    serde_json::from_slice(&text)
        .inspect_err(|err| eprintln!("{}: {err}", kept_file(dirs).display()))
        .unwrap_or_default()
}

/// Chrome would also open files and its own settings.
fn web_address(url: &str) -> Result<Url, String> {
    Url::parse(url)
        .ok()
        .filter(|url| matches!(url.scheme(), "http" | "https"))
        .ok_or_else(|| "http나 https로 시작하는 웹 주소를 적어 주세요.".into())
}

/// The site that a login counts for.
fn host_of(url: &Url) -> Result<String, String> {
    let host = url.host_str().ok_or("웹 주소에 사이트 이름이 없습니다.")?;
    Ok(host.strip_prefix("www.").unwrap_or(host).to_string())
}

/// Whether a cookie goes to the site, one above it or one below it. `mail.example.com` often gets its
/// login from `example.com`.
fn belongs(cookie: &Value, host: &str) -> bool {
    let domain = cookie["domain"].as_str().unwrap_or_default();
    let domain = domain.trim_start_matches('.');
    let is_below = |name: &str, above: &str| {
        name.strip_suffix(above)
            .is_some_and(|rest| rest.ends_with('.'))
    };
    !domain.is_empty() && (domain == host || is_below(host, domain) || is_below(domain, host))
}

/// The sites that agents want the user to sign in to.
pub fn waiting(home: &Path, space: Space) -> Result<Vec<Item>, String> {
    let kept = kept(&SpaceDirs::new(home, space));
    let items = kept.asked.into_iter().map(|asked| Item {
        id: format!("browser:{}:{}", asked.host, asked.since),
        turn: Turn::Answer,
        agent: language::say("브라우저", &[]),
        title: language::say("{0} 로그인", &[&asked.host]),
        detail: Some(asked.reason).filter(|reason| !reason.is_empty()),
        since: Some(asked.since),
        open: Open {
            kind: "browser",
            params: json!({}),
        },
    });
    Ok(items.collect())
}

pub struct Browsers([Arc<Browser>; 2]);

impl Browsers {
    /// Serves in the spaces that have it on.
    pub fn open(home: &Path) -> Self {
        let browsers = Space::ALL.map(|space| Arc::new(Browser::new(SpaceDirs::new(home, space))));
        for browser in &browsers {
            chrome::clean(&browser.dirs.browser);
            if lock(&browser.kept).on {
                *lock(&browser.problem) = browser.serve().err();
            }
        }
        Self(browsers)
    }

    fn of(&self, window: &WebviewWindow) -> Result<&Arc<Browser>, String> {
        let space = Space::from_label(window.label()).ok_or("알 수 없는 창입니다.")?;
        let mut all = self.0.iter();
        Ok(all
            .find(|it| it.dirs.space == space)
            .expect("every space has one"))
    }

    /// To be called when a window of the app comes to the front.
    pub fn returned(&self, space: Space) {
        if let Some(browser) = self.0.iter().find(|it| it.dirs.space == space) {
            browser.returned();
        }
    }

    /// Ends the open pages. The next one starts with the limits of that time.
    pub fn close_readers(&self) {
        for browser in &self.0 {
            let open: Vec<_> = lock(&browser.readers).drain().collect();
            for (_, place) in open {
                lock(&place).take();
            }
        }
    }

    /// Ends what would outlive the app.
    pub fn leave(&self) {
        for browser in &self.0 {
            browser.stop();
            browser.finish();
        }
    }
}

#[tauri::command(async)]
pub fn browser_view(window: WebviewWindow, all: State<'_, Browsers>) -> Result<View, String> {
    Ok(all.of(&window)?.view())
}

#[tauri::command(async)]
pub fn browser_switch(
    window: WebviewWindow,
    all: State<'_, Browsers>,
    on: bool,
) -> Result<(), String> {
    all.of(&window)?.switch(on)
}

#[tauri::command(async)]
pub fn browser_sign_in(
    window: WebviewWindow,
    all: State<'_, Browsers>,
    address: String,
) -> Result<(), String> {
    all.of(&window)?.sign_in(&address)
}

#[tauri::command(async)]
pub fn browser_extension(window: WebviewWindow, all: State<'_, Browsers>) -> Result<(), String> {
    all.of(&window)?.open_extension()
}

#[tauri::command(async)]
pub fn browser_finish(window: WebviewWindow, all: State<'_, Browsers>) -> Result<(), String> {
    all.of(&window)?.finish();
    Ok(())
}

#[tauri::command(async)]
pub fn browser_forget(
    window: WebviewWindow,
    all: State<'_, Browsers>,
    host: String,
) -> Result<(), String> {
    all.of(&window)?.forget(&host)
}

#[tauri::command(async)]
pub fn browser_dismiss(
    window: WebviewWindow,
    all: State<'_, Browsers>,
    host: String,
) -> Result<(), String> {
    all.of(&window)?.dismiss(&host)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_site_gets_its_own_cookies_and_no_others() {
        let goes = |domain: &str, host: &str| belongs(&json!({ "domain": domain }), host);
        assert!(goes("example.com", "example.com"));
        assert!(goes(".example.com", "mail.example.com"));
        assert!(goes("id.example.com", "example.com"));
        assert!(!goes(".example.com", "notexample.com"));
        assert!(!goes("notexample.com", "example.com"));
        assert!(!goes("accounts.google.com", "example.com"));
        assert!(!goes("", "example.com"));
    }

    #[test]
    fn only_web_pages_are_opened() {
        assert!(web_address("http://localhost:3000/a").is_ok());
        for url in [
            "file:///etc/passwd",
            "chrome://settings",
            "javascript:1",
            "example.com",
        ] {
            assert!(web_address(url).is_err(), "{url}");
        }
        let site = |url| host_of(&web_address(url).unwrap()).unwrap();
        assert_eq!(site("https://www.example.com/login?a=b"), "example.com");
    }
}
