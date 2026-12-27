//! One running Lightpanda, which reads pages for one conversation of an agent. It is a program of its
//! own that the user installs, spoken to over its standard input and output.

use std::io::{self, BufRead, BufReader, Write};
use std::path::Path;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{channel, Receiver};
use std::thread;
use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::guard::Guard;
use crate::network::Network;
use crate::space::SpaceDirs;

/// What agents get of its tools. The rest would let them read the logins, run code in a page that the
/// user is signed in to, or write files.
pub const READS: &[&str] = &[
    "goto",
    "search",
    "markdown",
    "links",
    "tree",
    "interactiveElements",
    "structuredData",
    "findElement",
    "scroll",
    "waitForSelector",
];
/// These can change something on a page, so an agent that only reads does not get them.
pub const ACTS: &[&str] = &["click", "fill", "press", "selectOption", "setChecked"];

/// Longer than it waits for a page itself.
const ANSWER_TIME: Duration = Duration::from_secs(60);

pub struct Lightpanda {
    child: Child,
    stdin: ChildStdin,
    lines: Receiver<String>,
    next_id: u64,
}

impl Lightpanda {
    /// `cookies` is a file in a folder of its own, which is all that the program sees of the app's.
    pub fn start(program: &Path, dirs: &SpaceDirs, cookies: &Path) -> Result<Self, String> {
        let failed = |err: io::Error| format!("Lightpanda를 시작하지 못했습니다: {err}");
        let mut child = command(program, dirs, cookies)
            .and_then(|mut command| command.spawn())
            .map_err(failed)?;
        let stdin = child.stdin.take().expect("it is piped");
        let stdout = BufReader::new(child.stdout.take().expect("it is piped"));
        let (sender, lines) = channel();
        thread::spawn(move || {
            for line in stdout.lines().map_while(Result::ok) {
                if sender.send(line).is_err() {
                    break;
                }
            }
        });
        let mut started = Self {
            child,
            stdin,
            lines,
            next_id: 0,
        };
        let hello = json!({
            "protocolVersion": "2025-06-18",
            "capabilities": {},
            "clientInfo": { "name": "deskweave", "version": env!("CARGO_PKG_VERSION") },
        });
        started.ask("initialize", hello)?;
        started
            .send(&json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }))
            .map_err(failed)?;
        Ok(started)
    }

    /// Its tools that agents get, each marked with whether it only reads. Its own marks say that nearly
    /// all of them change something.
    pub fn tools(&mut self) -> Result<Vec<Value>, String> {
        let answer = self.ask("tools/list", json!({}))?;
        let tools = answer["tools"].as_array().cloned().unwrap_or_default();
        Ok(tools
            .into_iter()
            .filter_map(|mut tool| {
                let name = tool["name"].as_str()?;
                let reads = READS.contains(&name);
                if !reads && !ACTS.contains(&name) {
                    return None;
                }
                tool["annotations"] = json!({ "readOnlyHint": reads });
                Some(tool)
            })
            .collect())
    }

    pub fn call(&mut self, params: &Value) -> Result<Value, String> {
        self.ask("tools/call", params.clone())
    }

    fn send(&mut self, message: &Value) -> io::Result<()> {
        writeln!(self.stdin, "{message}")?;
        self.stdin.flush()
    }

    fn ask(&mut self, method: &str, params: Value) -> Result<Value, String> {
        self.next_id += 1;
        let id = self.next_id;
        self.send(&json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params }))
            .map_err(|err| format!("Lightpanda가 멈췄습니다: {err}"))?;
        let deadline = Instant::now() + ANSWER_TIME;
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            let line = self
                .lines
                .recv_timeout(left)
                .map_err(|_| "Lightpanda가 답하지 않습니다.")?;
            let Ok(mut answer) = serde_json::from_str::<Value>(&line) else {
                continue;
            };
            if answer["id"] != id {
                continue;
            }
            return match answer["error"]["message"].as_str() {
                Some(problem) => Err(problem.to_string()),
                None => Ok(answer["result"].take()),
            };
        }
    }
}

impl Drop for Lightpanda {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn command(program: &Path, dirs: &SpaceDirs, cookies: &Path) -> io::Result<Command> {
    let folder = cookies.parent().expect("the file is in a folder");
    let other = SpaceDirs::new(&dirs.home, dirs.space.other());
    let guard = Guard::new(&dirs.home, dirs, &other)?.for_browser(folder)?;
    let mut command = guard.command(program)?;
    command.arg("mcp");
    command.arg("--tools").arg([READS, ACTS].concat().join(","));
    if cookies.exists() {
        command.arg("--cookie").arg(cookies);
    }
    let Network { proxy, .. } = Network::of(&dirs.home);
    if !proxy.is_empty() {
        command.arg("--http-proxy").arg(proxy);
    }
    command
        // Nothing of the app's own, such as keys that it was started with.
        .env_clear()
        .env("PATH", std::env::var_os("PATH").unwrap_or_default())
        .env("HOME", &dirs.home)
        .env("LIGHTPANDA_DISABLE_TELEMETRY", "true")
        .env("LIGHTPANDA_DISABLE_CORE_DUMP", "1")
        .current_dir("/")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    Ok(command)
}
