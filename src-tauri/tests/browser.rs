//! The browser of the agents, with the real Lightpanda and Chrome and a site that wants a login.

use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use deskweave_lib::browser::{chrome, waiting, Browser, SERVER};
use deskweave_lib::guard::Guard;
use deskweave_lib::space::{Space, SpaceDirs, EVOROUTE_PORTS};
use serde_json::{json, Value};

struct Home(PathBuf);

impl Home {
    fn new() -> Self {
        let path = PathBuf::from(format!("/tmp/dw-browser-{}", std::process::id()));
        fs::create_dir_all(&path).unwrap();
        std::env::set_var(EVOROUTE_PORTS, "17861");
        let chrome = chrome::find(&path).expect("Google Chrome is installed");
        // Nobody is there to sign in or to open the keychain. Linux containers run as root.
        let stand_in = path.join("chrome.sh");
        let script = format!(
            "#!/bin/sh\nexec '{}' --headless=new --no-sandbox --use-mock-keychain --password-store=basic \"$@\" 2>>'{}'\n",
            chrome.display(),
            path.join("chrome.log").display()
        );
        fs::write(&stand_in, script).unwrap();
        fs::set_permissions(&stand_in, fs::Permissions::from_mode(0o755)).unwrap();
        std::env::set_var(chrome::CHROME, &stand_in);
        Self(path.canonicalize().unwrap())
    }
}

impl Drop for Home {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// Signs in whoever opens /login, with a cookie that ends with the browser. Returns its address, and how
/// often that happened.
fn site() -> (String, Arc<AtomicUsize>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    let logins = Arc::new(AtomicUsize::new(0));
    let count = logins.clone();
    thread::spawn(move || {
        for stream in listener.incoming().map_while(Result::ok) {
            let count = count.clone();
            thread::spawn(move || {
                let mut lines = BufReader::new(&stream).lines().map_while(Result::ok);
                let first = lines.next().unwrap_or_default();
                let signed_in = lines.take_while(|line| !line.is_empty()).any(|line| {
                    line.to_ascii_lowercase().starts_with("cookie:") && line.contains("login=yes")
                });
                let cookie = match first.contains(" /login ") {
                    true => "Set-Cookie: login=yes; Path=/; HttpOnly\r\n",
                    false => "",
                };
                let state = if signed_in { "로그인됨" } else { "손님" };
                let page = format!(
                    "<!doctype html><meta charset=utf-8><title>t</title><h1>{state}</h1><button onclick=\"this.textContent='눌림'\">단추</button><div style='height:3000px'></div>"
                );
                let _ = (&stream).write_all(
                    format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\n{cookie}Content-Length: {}\r\nConnection: close\r\n\r\n{page}",
                        page.len()
                    )
                    .as_bytes(),
                );
                if !cookie.is_empty() {
                    count.fetch_add(1, Ordering::Relaxed);
                }
            });
        }
    });
    (address, logins)
}

/// An agent, which knows only what Claude Code's file says.
struct Agent {
    url: String,
    authorization: String,
    session: String,
}

impl Agent {
    fn new(dirs: &SpaceDirs) -> Self {
        let config: Value =
            serde_json::from_slice(&fs::read(dirs.claude.join(".claude.json")).unwrap()).unwrap();
        let server = &config["mcpServers"][SERVER];
        let mut agent = Self {
            url: server["url"].as_str().unwrap().into(),
            authorization: server["headers"]["Authorization"].as_str().unwrap().into(),
            session: String::new(),
        };
        let hello = json!({ "protocolVersion": "2025-06-18" });
        let mut answer = agent.post("initialize", hello).unwrap();
        agent.session = answer.headers()["mcp-session-id"].to_str().unwrap().into();
        let hello: Value = answer.body_mut().read_json().unwrap();
        assert_eq!(hello["result"]["serverInfo"]["name"], SERVER);
        agent
    }

    fn post(
        &self,
        method: &str,
        params: Value,
    ) -> Result<ureq::http::Response<ureq::Body>, ureq::Error> {
        let question = json!({ "jsonrpc": "2.0", "id": 1, "method": method, "params": params });
        let agent: ureq::Agent = ureq::Agent::config_builder().proxy(None).build().into();
        agent
            .post(&self.url)
            .header("Authorization", &self.authorization)
            .header("Mcp-Session-Id", &self.session)
            .send_json(question)
    }

    fn ask(&self, method: &str, params: Value) -> Value {
        let mut answer = self.post(method, params).unwrap();
        let mut bytes = Vec::new();
        answer
            .body_mut()
            .as_reader()
            .read_to_end(&mut bytes)
            .unwrap();
        serde_json::from_slice::<Value>(&bytes).unwrap()["result"].take()
    }

    fn call(&self, name: &str, arguments: Value) -> Value {
        self.ask(
            "tools/call",
            json!({ "name": name, "arguments": arguments }),
        )
    }

    fn read(&self, url: &str) -> String {
        let answer = self.call("markdown", json!({ "url": url }));
        answer["content"][0]["text"].as_str().unwrap().to_string()
    }
}

fn wait_until(what: &str, done: impl Fn() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(40);
    while !done() {
        assert!(Instant::now() < deadline, "{what}");
        thread::sleep(Duration::from_millis(100));
    }
}

fn seen(browser: &Browser) -> Value {
    serde_json::to_value(browser.view()).unwrap()
}

/// What a program of the space's terminals gets to see.
fn reads(home: &Path, space: Space, file: &Path) -> bool {
    let [own, other] = [space, space.other()].map(|it| SpaceDirs::new(home, it));
    let guard = Guard::new(home, &own, &other).unwrap();
    let mut command = guard.command("cat").unwrap();
    command.arg(file).output().unwrap().status.success()
}

#[test]
fn agents_read_pages_with_the_users_login_but_never_get_the_login() {
    let home = Home::new();
    let dirs = SpaceDirs::new(&home.0, Space::Personal);
    let browser = Arc::new(Browser::new(dirs.clone()));
    fs::create_dir_all(&dirs.claude).unwrap();
    // A failure leaves it off, and it can be tried again.
    fs::write(dirs.claude.join(".claude.json"), "{").unwrap();
    assert!(browser.switch(true).is_err());
    assert_eq!(seen(&browser)["on"], false);
    fs::write(
        dirs.claude.join(".claude.json"),
        r#"{"mcpServers":{"mine":{}},"a":1}"#,
    )
    .unwrap();
    browser.switch(true).unwrap();
    let config = fs::read_to_string(dirs.claude.join(".claude.json")).unwrap();
    assert!(config.contains("\"mine\"") && config.contains("\"a\": 1"));

    let (site, logins) = site();
    let agent = Agent::new(&dirs);

    // The tools, and which of them an agent that only reads can use.
    let tools = agent.ask("tools/list", json!({}));
    let tools = tools["tools"].as_array().unwrap();
    let names = |reads: bool| -> Vec<&str> {
        let tools = tools.iter();
        let mut names: Vec<&str> = tools
            .filter(|tool| tool["annotations"]["readOnlyHint"] == reads)
            .map(|tool| tool["name"].as_str().unwrap())
            .collect();
        names.sort();
        names
    };
    assert_eq!(
        names(false),
        ["click", "fill", "press", "selectOption", "setChecked"]
    );
    assert_eq!(names(true).len(), 12, "{:?}", names(true));
    for closed in ["getCookies", "evaluate", "save"] {
        assert_eq!(agent.call(closed, json!({}))["isError"], true, "{closed}");
    }

    // Two conversations have a page each.
    assert!(agent.read(&site).contains("손님"));
    let other = Agent::new(&dirs);
    other.call("goto", json!({ "url": format!("{site}/other") }));
    agent.call("click", json!({ "selector": "button" }));
    let page = |agent: &Agent| agent.call("markdown", json!({})).to_string();
    assert!(page(&agent).contains("눌림"), "{}", page(&agent));
    assert!(page(&other).contains("단추"));

    // Nobody else gets in.
    let stranger = Agent {
        url: agent.url.clone(),
        authorization: "Bearer guess".into(),
        session: agent.session.clone(),
    };
    let refused = stranger.post("tools/list", json!({}));
    assert!(matches!(refused, Err(ureq::Error::StatusCode(401))));

    // The agent asks for a login, once.
    let wish = json!({ "url": format!("{site}/login"), "reason": "주문 내역을 읽으려고 합니다." });
    agent.call("request_login", wish.clone());
    agent.call("request_login", wish);
    let asked = waiting(&home.0, Space::Personal).unwrap();
    assert_eq!(asked.len(), 1);
    assert_eq!(asked[0].title, "127.0.0.1 로그인");
    assert!(waiting(&home.0, Space::Work).unwrap().is_empty());

    // The user signs in and closes the window.
    browser.sign_in(&format!("{site}/login")).unwrap();
    assert_eq!(seen(&browser)["window"]["state"], "open");
    assert!(browser.sign_in(&site).is_err());
    wait_until("Chrome opens the site", || {
        logins.load(Ordering::Relaxed) > 0
    });
    thread::sleep(Duration::from_secs(1));
    browser.finish();
    wait_until("the login is taken over", || {
        seen(&browser)["window"]["state"] == "closed"
    });
    let view = seen(&browser);
    let log = fs::read_to_string(home.0.join("chrome.log")).unwrap_or_default();
    assert_eq!(view["problem"], Value::Null, "{log}");
    assert_eq!(view["sites"][0]["host"], "127.0.0.1");
    assert_eq!(view["asked"], json!([]));
    assert!(agent.read(&site).contains("로그인됨"));

    // A picture, also of the whole page.
    let mut heights = [false, true].map(|whole| {
        let answer = agent.call("capture", json!({ "url": site, "whole_page": whole }));
        assert_eq!(answer["content"][0]["mimeType"], "image/png", "{answer}");
        answer["content"][0]["data"].as_str().unwrap().len()
    });
    heights.sort();
    assert!(heights[0] > 1000);
    let refused = agent.call("capture", json!({ "url": "file:///etc/passwd" }));
    assert_eq!(refused["isError"], true);
    let port = Space::Personal.evoroute_port();
    let _evoroute = TcpListener::bind(("127.0.0.1", port)).unwrap();
    let closed = format!("http://127.0.0.1:{port}/");
    let refused = agent.call("capture", json!({ "url": closed }));
    assert!(
        refused.to_string().contains("ERR_NAME_NOT_RESOLVED"),
        "{refused}"
    );

    // The files with the login and the token are closed to the agents of both spaces.
    let files =
        ["cookies/cookies.json", "token", "browser.json"].map(|name| dirs.browser.join(name));
    for file in files {
        assert!(file.is_file(), "{}", file.display());
        for space in Space::ALL {
            assert!(!reads(&home.0, space, &file), "{}", file.display());
        }
    }
    let left = Command::new("find")
        .arg(&dirs.browser)
        .args(["-path", "*/picture-*"])
        .output();
    let left = String::from_utf8_lossy(&left.unwrap().stdout).into_owned();
    assert_eq!(left, "", "a picture leaves nothing behind");

    // Signed out again, also in the profile.
    browser.forget("127.0.0.1").unwrap();
    assert!(agent.read(&site).contains("손님"));
    assert_eq!(
        fs::read_to_string(dirs.browser.join("cookies/cookies.json")).unwrap(),
        "[]"
    );

    // A login can also go when Chrome is no longer installed.
    let cookies = dirs.browser.join("cookies/cookies.json");
    fs::write(&cookies, r#"[{"name":"a","domain":"127.0.0.1"}]"#).unwrap();
    std::env::set_var(chrome::CHROME, "/nowhere");
    browser.forget("127.0.0.1").unwrap();
    assert_eq!(fs::read_to_string(&cookies).unwrap(), "[]");

    browser.switch(false).unwrap();
    assert!(agent.post("ping", json!({})).is_err());
    let config = fs::read_to_string(dirs.claude.join(".claude.json")).unwrap();
    assert!(config.contains("mine") && !config.contains(SERVER));
    let still = Command::new("pgrep")
        .args(["-f", &format!("lightpanda mcp.*{}", home.0.display())])
        .output();
    assert!(still.unwrap().stdout.is_empty());
}
