//! Talks to Herdr, which owns the terminals. The app only shows them, so closing it stops nothing.

use std::fs::{File, OpenOptions};
use std::io::{self, BufRead, BufReader, Write};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::guard::Guard;
use crate::language;
use crate::machine::far::{output_of, quote, Far, Found};
use crate::machine::Machine;
use crate::space::{Space, SpaceDirs};

const SERVER_START_TIMEOUT: Duration = Duration::from_secs(10);

/// What a window may ask its terminal to do. Mirrors Herdr's control protocol.
#[derive(Debug, Deserialize, Serialize)]
#[serde(tag = "type", rename_all_fields = "snake_case")]
pub enum TerminalCommand {
    #[serde(rename = "terminal.input")]
    Input { text: String },
    #[serde(rename = "terminal.resize")]
    Resize { cols: u16, rows: u16 },
    #[serde(rename = "terminal.scroll")]
    Scroll {
        direction: ScrollDirection,
        lines: u16,
        column: u16,
        row: u16,
    },
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ScrollDirection {
    Up,
    Down,
}

/// An agent CLI that runs in a terminal, recognised by Herdr from its process and its screen.
#[derive(Debug, PartialEq)]
pub struct TerminalAgent {
    pub pane: String,
    /// Unlike the pane's ID, never used again after a restart.
    pub terminal: String,
    pub name: String,
    pub title: Option<String>,
    pub status: AgentStatus,
    /// The agent stopped after working, and has not started again.
    pub completed: bool,
    /// Goes up whenever the status changes.
    pub change: u64,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum AgentStatus {
    Idle,
    Working,
    /// Shows a question or asks for permission.
    Blocked,
    /// Idle, in a terminal that was not focused in Herdr since. The app does not use that focus.
    Done,
    #[serde(other)]
    Unknown,
}

pub struct Herdr {
    /// Where the terminals are, if not on this Mac.
    far: Option<(Far, Found)>,
    program: PathBuf,
    home: PathBuf,
    dirs: SpaceDirs,
    other: SpaceDirs,
}

impl Herdr {
    pub fn new(home: &Path, space: Space) -> Result<Self, String> {
        let program = find_program("herdr", home)
            .ok_or("herdr를 찾지 못했습니다. `brew install herdr`로 설치해 주세요.")?;
        Ok(Self {
            far: None,
            program,
            home: home.to_path_buf(),
            dirs: SpaceDirs::new(home, space),
            other: SpaceDirs::new(home, space.other()),
        })
    }

    /// The terminals on the window's other machine, while it is connected.
    pub fn far(home: &Path, space: Space, machine: &Machine) -> Result<Self, String> {
        let dirs = SpaceDirs::new(home, space);
        let (far, found) = machine.reach(&dirs)?;
        let program = found.herdr.clone().ok_or_else(|| {
            format!(
                "{}에서 herdr를 찾지 못했습니다. 그 컴퓨터에 설치한 뒤 다시 연결해 주세요.",
                far.host
            )
        })?;
        Ok(Self {
            far: Some((far, found)),
            program: program.into(),
            home: home.to_path_buf(),
            dirs,
            other: SpaceDirs::new(home, space.other()),
        })
    }

    /// The Herdr that has the terminal `name`, and what that one calls it. On the other machine a
    /// name is `host/w1:p1`, and only `host/` for one that is still to be made.
    pub fn of<'a>(home: &Path, space: Space, name: &'a str) -> Result<(Self, &'a str), String> {
        let Some((host, pane)) = name.split_once('/') else {
            return Ok((Self::new(home, space)?, name));
        };
        let machine = Machine::of(&SpaceDirs::new(home, space))
            .filter(|machine| machine.host == host)
            .ok_or_else(|| format!("{host}는 지금 이 창에 연결된 컴퓨터가 아닙니다."))?;
        Ok((Self::far(home, space, &machine)?, pane))
    }

    /// What the rest of the app calls a terminal of this Herdr.
    pub fn name(&self, pane: &str) -> String {
        match &self.far {
            Some((far, _)) => format!("{}/{pane}", far.host),
            None => pane.to_string(),
        }
    }

    pub fn is_far(&self) -> bool {
        self.far.is_some()
    }

    fn session(&self) -> String {
        match self.far {
            // Not the one of a Deskweave on that machine.
            Some(_) => format!("deskweave-far-{}", self.dirs.space.id()),
            None => self.dirs.space.session(),
        }
    }

    fn cli(&self, args: &[&str]) -> Command {
        let session = self.session();
        if let Some((far, found)) = &self.far {
            let program = self.program.to_string_lossy();
            let words = [&[program.as_ref(), "--session", &session], args].concat();
            return far.program(found, &words);
        }
        let mut command = Command::new(&self.program);
        self.dirs.apply_env(&mut command);
        command.args(["--session", &session]).args(args);
        command
    }

    fn call(&self, args: &[&str]) -> Result<Vec<u8>, String> {
        let output = self
            .cli(args)
            .stdin(Stdio::null())
            .output()
            .map_err(|err| format!("herdr 실행 실패: {err}"))?;
        if !output.status.success() {
            return Err(format!(
                "herdr {}: {}",
                args.join(" "),
                String::from_utf8_lossy(&output.stderr).trim()
            ));
        }
        Ok(output.stdout)
    }

    fn call_json(&self, args: &[&str]) -> Result<Value, String> {
        serde_json::from_slice(&self.call(args)?)
            .map_err(|err| format!("herdr {} 응답을 읽지 못했습니다: {err}", args.join(" ")))
    }

    /// Prepares the space's folders and starts its server if it is not running.
    pub fn ensure_server(&self) -> Result<(), String> {
        if let Some((far, _)) = &self.far {
            return match self.call(&["pane", "list"]) {
                Err(err) if err.contains("server_not_running") => self.start_far_server(far),
                answer => answer.map(drop),
            };
        }
        self.dirs
            .prepare(&self.other)
            .map_err(|err| format!("폴더 준비 실패: {err}"))?;
        if self.call(&["pane", "list"]).is_err() {
            self.start_server()?;
        }
        Ok(())
    }

    /// IDs of the running terminals. Herdr keeps them across its own restarts, and starts over from
    /// `w1:p1` only if it restarts with no terminal left.
    pub fn panes(&self) -> Result<Vec<String>, String> {
        let list = self.call_json(&["pane", "list"])?;
        let panes = list["result"]["panes"]
            .as_array()
            .ok_or("herdr 터미널 목록을 읽지 못했습니다.")?;
        Ok(panes
            .iter()
            .filter_map(|pane| pane["pane_id"].as_str().map(str::to_string))
            .collect())
    }

    /// The same, and none if the server is not running, which starts with the first terminal.
    pub fn running_panes(&self) -> Result<Vec<String>, String> {
        match self.panes() {
            Err(err) if err.contains("server_not_running") => Ok(Vec::new()),
            panes => panes,
        }
    }

    /// Each terminal gets its own Herdr tab, so that resizing one never affects another.
    pub fn create_pane(&self) -> Result<String, String> {
        let root = match &self.far {
            Some((_, found)) => found.home.as_str().into(),
            None => self.dirs.root.to_string_lossy(),
        };
        let list = self.call_json(&["workspace", "list"])?;
        let created = match list["result"]["workspaces"][0]["workspace_id"].as_str() {
            Some(workspace) => self.call_json(&[
                "tab",
                "create",
                "--workspace",
                workspace,
                "--cwd",
                &root,
                "--no-focus",
            ])?,
            None => self.call_json(&[
                "workspace",
                "create",
                "--cwd",
                &root,
                "--label",
                self.dirs.space.id(),
            ])?,
        };
        created["result"]["root_pane"]["pane_id"]
            .as_str()
            .map(str::to_string)
            .ok_or_else(|| "herdr가 새 터미널 ID를 돌려주지 않았습니다.".to_string())
    }

    /// The program running in the terminal, or `None` while the shell waits for a command.
    pub fn running(&self, pane: &str) -> Result<Option<String>, String> {
        let info = self.call_json(&["pane", "process-info", "--pane", pane])?;
        let info = &info["result"]["process_info"];
        if info["foreground_process_group_id"] == info["shell_pid"] {
            return Ok(None);
        }
        let name = info["foreground_processes"][0]["name"].as_str();
        Ok(Some(match name {
            Some(name) => name.to_string(),
            None => language::say("프로그램", &[]),
        }))
    }

    /// The agents in the terminals. None if the server is not running, as nothing runs then.
    pub fn agents(&self) -> Result<Vec<TerminalAgent>, String> {
        let list = match self.call_json(&["agent", "list"]) {
            Ok(list) => list,
            Err(err) if err.contains("server_not_running") => return Ok(Vec::new()),
            Err(err) => return Err(err),
        };
        let agents = list["result"]["agents"]
            .as_array()
            .ok_or("herdr 에이전트 목록을 읽지 못했습니다.")?;
        let text = |value: &Value| value.as_str().map(str::to_string);
        Ok(agents
            .iter()
            .filter_map(|agent| {
                Some(TerminalAgent {
                    pane: text(&agent["pane_id"])?,
                    terminal: text(&agent["terminal_id"])?,
                    name: text(&agent["agent"])?,
                    title: text(&agent["terminal_title_stripped"]),
                    status: AgentStatus::deserialize(&agent["agent_status"]).ok()?,
                    completed: !agent["completion_seq"].is_null(),
                    change: agent["state_change_seq"].as_u64().unwrap_or(0),
                })
            })
            .collect())
    }

    /// The last lines of a terminal, wherever its viewer has scrolled to.
    pub fn screen_end(&self, pane: &str) -> Result<String, String> {
        String::from_utf8(self.call(&["pane", "read", pane, "--source", "detection"])?)
            .map_err(|err| err.to_string())
    }

    /// The folder that the program in the terminal, or its shell, is working in.
    pub fn folder(&self, pane: &str) -> Result<String, String> {
        let list = self.call_json(&["pane", "list"])?;
        let panes = list["result"]["panes"].as_array();
        let info = panes.and_then(|panes| panes.iter().find(|info| info["pane_id"] == pane));
        let info = info.ok_or("터미널이 이미 끝났습니다.")?;
        info["foreground_cwd"]
            .as_str()
            .or_else(|| info["cwd"].as_str())
            .map(str::to_string)
            .ok_or_else(|| "터미널의 폴더를 알 수 없습니다.".to_string())
    }

    pub fn close_pane(&self, pane: &str) -> Result<(), String> {
        self.call(&["pane", "close", pane]).map(drop)
    }

    /// Ends the server, and with it whatever still runs in a terminal.
    pub fn stop_server(&self) -> Result<(), String> {
        match self.call(&["server", "stop"]) {
            // It also ends by itself with its last terminal.
            Err(err) if self.panes().is_ok() => Err(err),
            _ => Ok(()),
        }
    }

    /// No guard goes around it: the app cannot limit what runs on another machine.
    fn start_far_server(&self, far: &Far) -> Result<(), String> {
        let script = format!(
            "mkdir -p Deskweave/far && {{ nohup {} --session {} server </dev/null \
             >>Deskweave/far/{}-terminals.log 2>&1 & }}",
            quote(&self.program.to_string_lossy()),
            self.session(),
            self.dirs.space.id()
        );
        output_of(&mut far.login(&script))?;
        let deadline = Instant::now() + SERVER_START_TIMEOUT;
        loop {
            match self.call(&["pane", "list"]) {
                Ok(_) => return Ok(()),
                Err(err) if Instant::now() > deadline => {
                    return Err(format!("{}의 herdr가 응답하지 않습니다. {err}", far.host))
                }
                Err(_) => thread::sleep(Duration::from_millis(200)),
            }
        }
    }

    fn start_server(&self) -> Result<(), String> {
        let log = self
            .home
            .join("Deskweave")
            .join(format!("{}-server.log", self.dirs.space.id()));
        let mut server = self
            .spawn_server(&log)
            .map_err(|err| format!("herdr 서버 시작 실패: {err}"))?;
        let deadline = Instant::now() + SERVER_START_TIMEOUT;
        while Instant::now() < deadline {
            if self.call(&["pane", "list"]).is_ok() {
                // Reap the server if it ever exits while the app is running.
                thread::spawn(move || server.wait());
                return Ok(());
            }
            if let Ok(Some(status)) = server.try_wait() {
                return Err(format!(
                    "herdr 서버가 종료됐습니다({status}). 기록: {}",
                    log.display()
                ));
            }
            thread::sleep(Duration::from_millis(100));
        }
        Err(format!(
            "herdr 서버가 응답하지 않습니다. 기록: {}",
            log.display()
        ))
    }

    fn spawn_server(&self, log: &Path) -> io::Result<Child> {
        let log: File = OpenOptions::new().create(true).append(true).open(log)?;
        let mut command =
            Guard::new(&self.home, &self.dirs, &self.other)?.command(&self.program)?;
        self.dirs.apply_env(&mut command);
        command
            .args(["--session", &self.dirs.space.session(), "server"])
            .current_dir(&self.dirs.root)
            .stdin(Stdio::null())
            .stdout(log.try_clone()?)
            .stderr(log)
            // Own process group: signals meant for the app must not stop the terminals.
            .process_group(0)
            .spawn()
    }

    pub fn control(
        &self,
        pane: &str,
        cols: u16,
        rows: u16,
        mut on_line: impl FnMut(String) + Send + 'static,
    ) -> Result<Controller, String> {
        let (cols, rows) = (cols.to_string(), rows.to_string());
        let mut child = self
            .cli(&[
                "terminal",
                "session",
                "control",
                pane,
                "--takeover",
                "--cols",
                &cols,
                "--rows",
                &rows,
            ])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|err| format!("터미널 연결 실패: {err}"))?;
        let stdin = child.stdin.take().expect("stdin is piped");
        let stdout = child.stdout.take().expect("stdout is piped");
        thread::spawn(move || {
            for line in BufReader::new(stdout).lines().map_while(Result::ok) {
                on_line(line);
            }
            on_line(r#"{"type":"terminal.closed","reason":"stream ended"}"#.to_string());
        });
        Ok(Controller { child, stdin })
    }

    /// Text with soft-wrapped lines joined, which a copy from the visible grid cannot recover.
    pub fn history(&self, pane: &str, lines: u32) -> Result<String, String> {
        let lines = lines.to_string();
        let args = [
            "pane",
            "read",
            pane,
            "--source",
            "recent-unwrapped",
            "--lines",
            &lines,
        ];
        String::from_utf8(self.call(&args)?).map_err(|err| err.to_string())
    }

    pub fn dirs(&self) -> &SpaceDirs {
        &self.dirs
    }
}

pub struct Controller {
    child: Child,
    stdin: ChildStdin,
}

impl Controller {
    pub fn send(&mut self, command: &TerminalCommand) -> io::Result<()> {
        let mut line = serde_json::to_vec(command)?;
        line.push(b'\n');
        self.stdin.write_all(&line)
    }
}

impl Drop for Controller {
    fn drop(&mut self) {
        // This ends only the viewer process. The terminal itself lives in the Herdr server.
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// Apps opened from Finder get a minimal PATH, so the usual install folders are searched too.
pub(crate) fn find_program(name: &str, home: &Path) -> Option<PathBuf> {
    find_programs(name, home).into_iter().next()
}

/// Every installed copy, in the order a shell would try them.
pub(crate) fn find_programs(name: &str, home: &Path) -> Vec<PathBuf> {
    let path = std::env::var_os("PATH").unwrap_or_default();
    std::env::split_paths(&path)
        .chain([
            PathBuf::from("/opt/homebrew/bin"),
            PathBuf::from("/usr/local/bin"),
            home.join(".local/bin"),
            home.join(".local/share/mise/shims"),
        ])
        .map(|dir| dir.join(name))
        .filter(|candidate| candidate.is_file())
        .collect()
}
