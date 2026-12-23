//! Signs the agents of a space in and out from the app's settings, with each agent's own sign-in.
//! The agent keeps the token. The app only sees the address of the sign-in page.

use std::collections::HashMap;
use std::fs;
use std::io::{self, BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, ExitStatus, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::accounts::{last_line, shell_args, READY};
use crate::guard::Guard;
use crate::space::{Space, SpaceDirs};

const LOGOUT_TIMEOUT: Duration = Duration::from_secs(20);
/// How long Claude Code may take to hand over the better address after printing the other one.
const HAND_OVER_TIMEOUT: Duration = Duration::from_secs(3);

/// Claude Code runs this instead of a browser. The address it gives a browser leads back to the
/// agent by itself, while the one it prints ends in a code that has to be typed in.
const BROWSER: &str = "#!/bin/sh\nprintf '%s\\n' \"$1\" > \"$DESKWEAVE_LOGIN_URL\"\n";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Agent {
    Claude,
    Codex,
    Antigravity,
}

impl Agent {
    fn program(self) -> &'static str {
        match self {
            Agent::Claude => "claude",
            Agent::Codex => "codex",
            Agent::Antigravity => "agy",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum LoginEvent {
    /// The page to sign in on. With `needs_code`, it ends in a code for `Login::send_code`.
    Link {
        url: String,
        needs_code: bool,
    },
    /// The agent opens the browser itself.
    Browser,
    Done,
    Failed {
        message: String,
    },
}

/// A sign-in that waits for the browser. Dropping it cancels it.
pub struct Login {
    child: Arc<Mutex<Child>>,
    stdin: Option<ChildStdin>,
    cancelled: Arc<AtomicBool>,
}

/// The sign-ins under way. Each space has at most one per agent.
#[derive(Default)]
pub struct Logins(Mutex<HashMap<(Space, Agent), Login>>);

impl Logins {
    pub fn start(
        &self,
        home: &Path,
        space: Space,
        agent: Agent,
        on_event: impl FnMut(LoginEvent) + Send + 'static,
    ) -> Result<(), String> {
        // The old one has to end first, because Codex always waits on the same port.
        self.cancel(space, agent);
        let login = Login::start(home, space, agent, on_event)?;
        self.0.lock().unwrap().insert((space, agent), login);
        Ok(())
    }

    pub fn send_code(&self, space: Space, agent: Agent, code: &str) -> Result<(), String> {
        let mut logins = self.0.lock().unwrap();
        let login = logins
            .get_mut(&(space, agent))
            .ok_or("진행 중인 로그인이 없습니다.")?;
        login.send_code(code)
    }

    pub fn cancel(&self, space: Space, agent: Agent) {
        let login = self.0.lock().unwrap().remove(&(space, agent));
        drop(login);
    }

    pub fn cancel_all(&self, space: Space) {
        self.0.lock().unwrap().retain(|(own, _), _| *own != space);
    }
}

impl Login {
    pub fn start(
        home: &Path,
        space: Space,
        agent: Agent,
        on_event: impl FnMut(LoginEvent) + Send + 'static,
    ) -> Result<Self, String> {
        let own = allowed(home, space, agent)?;
        let start = match agent {
            Agent::Claude => {
                "export BROWSER=\"$DESKWEAVE_LOGIN_BROWSER\"; exec claude auth login 2>&1"
            }
            Agent::Codex => "exec codex app-server 2>/dev/null",
            Agent::Antigravity => "exec agy login 2>&1",
        };
        let address = own.root.join("shell").join("login-url");
        let prepare = || -> io::Result<Child> {
            let browser = own.root.join("shell").join("login-browser");
            fs::write(&browser, BROWSER)?;
            make_executable(&browser)?;
            remove_if_present(&address)?;
            guarded(home, &own, agent, start)?
                .env("DESKWEAVE_LOGIN_BROWSER", &browser)
                .env("DESKWEAVE_LOGIN_URL", &address)
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .spawn()
        };
        let mut child = prepare().map_err(|err| format!("로그인을 시작하지 못했습니다: {err}"))?;
        let mut stdin = child.stdin.take().expect("stdin is piped");
        let stdout = child.stdout.take().expect("stdout is piped");
        if agent == Agent::Codex {
            // An agent that has already quit shows up as the end of its output.
            let _ = codex_requests()
                .iter()
                .try_for_each(|request| writeln!(stdin, "{request}"));
        }
        let child = Arc::new(Mutex::new(child));
        let cancelled = Arc::new(AtomicBool::new(false));
        let mut watch = Watch {
            agent,
            address,
            child: child.clone(),
            cancelled: cancelled.clone(),
            on_event,
        };
        thread::spawn(move || {
            let lines = BufReader::new(stdout)
                .split(b'\n')
                .map_while(Result::ok)
                .map(|line| String::from_utf8_lossy(&line).trim_end().to_string());
            let end = watch.follow(lines);
            watch.emit(end);
            stop(&watch.child);
            wait(&watch.child);
        });
        Ok(Self {
            child,
            stdin: Some(stdin),
            cancelled,
        })
    }

    pub fn send_code(&mut self, code: &str) -> Result<(), String> {
        let code = code.trim();
        if code.is_empty() || code.contains(char::is_whitespace) {
            return Err("코드에 빈칸이 있습니다. 다시 복사해 주세요.".to_string());
        }
        let stdin = self.stdin.as_mut().expect("open until the drop");
        writeln!(stdin, "{code}").map_err(|_| "로그인이 이미 끝났습니다.".to_string())
    }
}

impl Drop for Login {
    fn drop(&mut self) {
        self.cancelled.store(true, Ordering::Relaxed);
        self.stdin = None;
        stop(&self.child);
        wait_until(&self.child, Instant::now() + Duration::from_secs(1));
    }
}

/// Reads what the agent prints during a sign-in.
struct Watch<F> {
    agent: Agent,
    address: PathBuf,
    child: Arc<Mutex<Child>>,
    cancelled: Arc<AtomicBool>,
    on_event: F,
}

impl<F: FnMut(LoginEvent)> Watch<F> {
    fn emit(&mut self, event: LoginEvent) {
        if !self.cancelled.load(Ordering::Relaxed) {
            (self.on_event)(event);
        }
    }

    /// Returns how the sign-in ended.
    fn follow(&mut self, mut lines: impl Iterator<Item = String>) -> LoginEvent {
        if !lines.by_ref().any(|line| line == READY) {
            return failed(format!(
                "`{}` 명령을 찾지 못했습니다. 먼저 설치해 주세요.",
                self.agent.program()
            ));
        }
        match self.agent {
            Agent::Codex => self.follow_codex(lines),
            Agent::Claude | Agent::Antigravity => self.follow_command(lines),
        }
    }

    fn follow_command(&mut self, lines: impl Iterator<Item = String>) -> LoginEvent {
        if self.agent == Agent::Antigravity {
            self.emit(LoginEvent::Browser);
        }
        let mut output = String::new();
        let mut linked = self.agent != Agent::Claude;
        for line in lines {
            if let Some(start) = line.find("https://").filter(|_| !linked) {
                linked = true;
                let link = match self.handed_over() {
                    Some(url) => LoginEvent::Link {
                        url,
                        needs_code: false,
                    },
                    None => LoginEvent::Link {
                        url: line[start..].trim().to_string(),
                        needs_code: true,
                    },
                };
                self.emit(link);
            }
            output += &line;
            output.push('\n');
        }
        match wait(&self.child) {
            Some(status) if status.success() => LoginEvent::Done,
            _ => failed(last_line(&output)),
        }
    }

    fn follow_codex(&mut self, lines: impl Iterator<Item = String>) -> LoginEvent {
        for line in lines {
            let Ok(message) = serde_json::from_str::<Value>(&line) else {
                continue;
            };
            if message["id"] == 1 {
                let Some(url) = message["result"]["authUrl"].as_str() else {
                    return failed(text(&message["error"]["message"]));
                };
                self.emit(LoginEvent::Link {
                    url: url.to_string(),
                    needs_code: false,
                });
            } else if message["method"] == "account/login/completed" {
                return match message["params"]["success"].as_bool() {
                    Some(true) => LoginEvent::Done,
                    _ => failed(text(&message["params"]["error"])),
                };
            }
        }
        failed(String::new())
    }

    fn handed_over(&self) -> Option<String> {
        let deadline = Instant::now() + HAND_OVER_TIMEOUT;
        while Instant::now() < deadline && !self.cancelled.load(Ordering::Relaxed) {
            // The line end shows that all of it has been written.
            if let Some(url) = fs::read_to_string(&self.address)
                .ok()
                .and_then(|text| Some(text.strip_suffix('\n')?.to_string()))
            {
                let _ = fs::remove_file(&self.address);
                return Some(url).filter(|url| url.starts_with("https://"));
            }
            thread::sleep(Duration::from_millis(50));
        }
        None
    }
}

/// Forgets the agent's login in this space. Antigravity has one login for the whole Mac.
pub fn logout(home: &Path, space: Space, agent: Agent) -> Result<(), String> {
    let own = allowed(home, space, agent)?;
    let start = match agent {
        Agent::Claude => "exec claude auth logout 2>&1",
        Agent::Codex => "exec codex logout 2>&1",
        Agent::Antigravity => "exec agy logout 2>&1",
    };
    let run = || -> io::Result<_> {
        let child = guarded(home, &own, agent, start)?
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()?;
        let child = Arc::new(Mutex::new(child));
        let stdout = child.lock().unwrap().stdout.take().expect("piped");
        let output = thread::spawn(move || io::read_to_string(stdout).unwrap_or_default());
        let status = wait_until(&child, Instant::now() + LOGOUT_TIMEOUT);
        if status.is_none() {
            stop(&child);
        }
        Ok((status, output))
    };
    let (status, output) = run().map_err(|err| format!("셸 실행 실패: {err}"))?;
    match status {
        Some(status) if status.success() => Ok(()),
        Some(_) => Err(format!(
            "연결을 끊지 못했습니다. {}",
            last_line(&output.join().unwrap_or_default())
        )),
        None => Err("20초 안에 연결을 끊지 못했습니다.".to_string()),
    }
}

fn allowed(home: &Path, space: Space, agent: Agent) -> Result<SpaceDirs, String> {
    if agent == Agent::Antigravity && space == Space::Work {
        return Err("Antigravity는 회사 창에서 쓸 수 없습니다.".to_string());
    }
    let own = SpaceDirs::new(home, space);
    // Codex reads from its settings where to keep the login.
    own.prepare(&SpaceDirs::new(home, space.other()))
        .map_err(|err| format!("폴더 준비 실패: {err}"))?;
    Ok(own)
}

/// Runs under the same limits as the space's terminals, where these commands are known to work.
fn guarded(home: &Path, own: &SpaceDirs, agent: Agent, start: &str) -> io::Result<Command> {
    let other = SpaceDirs::new(home, own.space.other());
    let guard = Guard::new(home, own, &other)?.for_accounts();
    let program = agent.program();
    // The terminals' `agy` is a shell function, which would hide that the program is missing.
    let script = format!(
        "unset -f {program} 2>/dev/null; command -v {program} >/dev/null || exit 1; \
         printf '\\n{READY}\\n'; {start}"
    );
    let (shell, args) = shell_args(&script);
    let mut command = guard.command(shell)?;
    own.apply_env(&mut command);
    command.args(args).current_dir(&own.root);
    Ok(command)
}

fn codex_requests() -> [Value; 3] {
    [
        json!({ "id": 0, "method": "initialize", "params": {
            "clientInfo": { "name": "deskweave", "version": env!("CARGO_PKG_VERSION") },
        }}),
        json!({ "method": "initialized" }),
        json!({ "id": 1, "method": "account/login/start", "params": { "type": "chatgpt" } }),
    ]
}

fn failed(reason: String) -> LoginEvent {
    let message = if reason.is_empty() {
        "로그인이 끝나지 않았습니다. 다시 시도해 주세요.".to_string()
    } else {
        reason
    };
    LoginEvent::Failed { message }
}

fn text(value: &Value) -> String {
    value.as_str().unwrap_or_default().to_string()
}

/// Asks the agent to quit, so that a wrapper such as Codex's can pass it on.
fn stop(child: &Mutex<Child>) {
    let mut child = child.lock().unwrap();
    if matches!(child.try_wait(), Ok(None)) {
        // SAFETY: the process has not been waited for, so its ID is still its own.
        unsafe { libc::kill(child.id() as libc::pid_t, libc::SIGTERM) };
    }
}

fn wait(child: &Mutex<Child>) -> Option<ExitStatus> {
    wait_until(child, Instant::now() + Duration::from_secs(5))
}

fn wait_until(child: &Mutex<Child>, deadline: Instant) -> Option<ExitStatus> {
    loop {
        if let Ok(Some(status)) = child.lock().unwrap().try_wait() {
            return Some(status);
        }
        if Instant::now() >= deadline {
            return None;
        }
        thread::sleep(Duration::from_millis(20));
    }
}

fn make_executable(path: &Path) -> io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(path, fs::Permissions::from_mode(0o700))
}

fn remove_if_present(path: &Path) -> io::Result<()> {
    match fs::remove_file(path) {
        Err(err) if err.kind() != io::ErrorKind::NotFound => Err(err),
        _ => Ok(()),
    }
}
