//! Talks to Evoroute, which runs delegated agent work. Each space has its own instance, a separate
//! process behind an HTTP address, so work goes on when the app closes and the instance can later
//! live on another machine behind an SSH tunnel.

use std::fs::{self, OpenOptions};
use std::io;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Mutex;
use std::thread;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tauri::{Manager, WebviewWindow};

use crate::accounts;
use crate::guard::Guard;
use crate::herdr::find_program;
use crate::space::{Space, SpaceDirs};
use crate::workflows::Workflows;

/// 0.2 takes account folders; older ones would use the logins in the home folder. 0.3 takes the
/// effort of a workflow's step, 0.4 lets the app change schedules, 0.5 runs independent steps of a
/// workflow together, and 0.7 can pause a run.
const MIN_VERSION: (u32, u32) = (0, 7);
const START_TIMEOUT: Duration = Duration::from_secs(20);
const REQUEST_TIMEOUT: Duration = Duration::from_secs(10);
/// Checking an agent asks it a short question, which Evoroute stops after 40 seconds.
const PROBE_TIMEOUT: Duration = Duration::from_secs(50);
pub(crate) const ASK: &str = "deskweave-ask";
pub(crate) const CHANGE: &str = "deskweave-change";
const WORKFLOWS: [(&str, &str); 2] = [
    (
        "deskweave-ask.yaml",
        include_str!("../workflows/deskweave-ask.yaml"),
    ),
    (
        "deskweave-change.yaml",
        include_str!("../workflows/deskweave-change.yaml"),
    ),
];
/// The version in both workflow files. Raise it there and here when a file changes.
const WORKFLOW_VERSION: u32 = 1;

/// Two windows or a double click must not start the same instance twice.
static STARTING: Mutex<()> = Mutex::new(());

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Mode {
    /// Reads the folder and answers.
    Ask,
    /// Works in a clone of the repository and commits the result to a branch there.
    Change,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Agent {
    Auto,
    Claude,
    Codex,
    Agy,
}

#[derive(Debug, Deserialize)]
pub struct Job {
    pub mode: Mode,
    pub agent: Agent,
    /// Empty for the agent's own default.
    #[serde(default)]
    pub model: String,
    pub folder: String,
    pub prompt: String,
}

#[derive(Debug, PartialEq, Serialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum Status {
    Running { address: String, version: String },
    Stopped { address: String, managed: bool },
    Outdated { version: String },
}

/// One space's entry in `~/Deskweave/engines.json`. The spaces' own programs cannot write there, so
/// they cannot point the app at another address or token.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Remote {
    address: String,
    token_file: PathBuf,
}

pub struct Evoroute {
    home: PathBuf,
    dirs: SpaceDirs,
    other: SpaceDirs,
    address: String,
    remote: Option<Remote>,
}

impl Evoroute {
    pub fn new(home: &Path, space: Space) -> Result<Self, String> {
        let remote = read_remote(&home.join("Deskweave").join("engines.json"), space)?;
        let address = match &remote {
            Some(remote) => remote.address.trim_end_matches('/').to_string(),
            None => format!("http://127.0.0.1:{}", space.evoroute_port()),
        };
        Ok(Self {
            home: home.to_path_buf(),
            dirs: SpaceDirs::new(home, space),
            other: SpaceDirs::new(home, space.other()),
            address,
            remote,
        })
    }

    pub fn status(&self) -> Status {
        let Ok(health) = self.request("GET", "/api/health", None, None) else {
            return Status::Stopped {
                address: self.address.clone(),
                managed: self.remote.is_none(),
            };
        };
        let version = health["version"].as_str().unwrap_or_default().to_string();
        if is_supported(&version) {
            Status::Running {
                address: self.address.clone(),
                version,
            }
        } else {
            Status::Outdated { version }
        }
    }

    /// Starts the space's instance inside the guard unless it is already running.
    pub fn start(&self) -> Result<Status, String> {
        let _starting = STARTING.lock().unwrap_or_else(|err| err.into_inner());
        let status = self.status();
        if self.remote.is_some() || !matches!(status, Status::Stopped { .. }) {
            return Ok(status);
        }
        self.dirs
            .prepare(&self.other)
            .map_err(|err| format!("폴더 준비 실패: {err}"))?;
        let command = self.launcher()?;
        self.check_version(&command)?;
        self.register_workflows(&command)?;

        let log_path = self
            .home
            .join("Deskweave")
            .join(format!("{}-evoroute.log", self.dirs.space.id()));
        let mut daemon = command()
            .and_then(|mut command| {
                let log = OpenOptions::new()
                    .create(true)
                    .append(true)
                    .open(&log_path)?;
                command
                    .arg("daemon")
                    .stdout(log.try_clone()?)
                    .stderr(log)
                    // Own process group: signals meant for the app must not stop the work.
                    .process_group(0)
                    .spawn()
            })
            .map_err(|err| format!("evoroute 시작 실패: {err}"))?;
        let deadline = Instant::now() + START_TIMEOUT;
        while Instant::now() < deadline {
            let status = self.status();
            if !matches!(status, Status::Stopped { .. }) {
                // Reap the daemon if it ever exits while the app is running.
                thread::spawn(move || daemon.wait());
                return Ok(status);
            }
            if let Ok(Some(exit)) = daemon.try_wait() {
                return Err(format!(
                    "evoroute가 종료됐습니다({exit}). 기록: {}",
                    log_path.display()
                ));
            }
            thread::sleep(Duration::from_millis(100));
        }
        Err(format!(
            "evoroute가 응답하지 않습니다. 기록: {}",
            log_path.display()
        ))
    }

    /// Makes commands that run `evoroute` inside the guard with the space's settings.
    fn launcher(&self) -> Result<impl Fn() -> io::Result<Command> + '_, String> {
        let path = accounts::login_path(&self.dirs)?;
        let program = std::env::split_paths(&path)
            .map(|dir| dir.join("evoroute"))
            .find(|file| file.is_file())
            .or_else(|| find_program("evoroute", &self.home))
            .ok_or("evoroute를 찾지 못했습니다. 설치 방법은 README를 봐 주세요.")?;
        Ok(move || {
            let mut command = Guard::new(&self.home, &self.dirs, &self.other)?.command(&program)?;
            self.dirs.apply_env(&mut command);
            command
                .env("PATH", &path)
                .current_dir(&self.dirs.root)
                .stdin(Stdio::null());
            Ok(command)
        })
    }

    /// An old version ignores the account settings, so it must not get as far as running.
    fn check_version(&self, command: impl Fn() -> io::Result<Command>) -> Result<(), String> {
        let output = command()
            .and_then(|mut command| command.arg("--version").output())
            .map_err(|err| format!("evoroute 실행 실패: {err}"))?;
        let version = String::from_utf8_lossy(&output.stdout).trim().to_string();
        if is_supported(&version) {
            return Ok(());
        }
        let detail = String::from_utf8_lossy(&output.stderr);
        Err(format!(
            "evoroute {}.{} 이상이 필요합니다. {}",
            MIN_VERSION.0,
            MIN_VERSION.1,
            detail.lines().next().unwrap_or_default()
        ))
    }

    fn register_workflows(&self, command: impl Fn() -> io::Result<Command>) -> Result<(), String> {
        let folder = self.home.join("Deskweave").join("workflows");
        fs::create_dir_all(&folder).map_err(|err| format!("폴더 준비 실패: {err}"))?;
        for (name, content) in WORKFLOWS {
            let file = folder.join(name);
            fs::write(&file, content)
                .map_err(|err| err.to_string())
                .and_then(|()| register(&command, &file))
                .map_err(|err| format!("{name} 등록 실패: {err}"))?;
        }
        Ok(())
    }

    /// Registers a workflow file of this space. Evoroute has no request for it, so an instance on
    /// another machine cannot get one from here.
    pub(crate) fn register(&self, file: &Path) -> Result<(), String> {
        if self.remote.is_some() {
            return Err("다른 기기의 Evoroute에는 아직 워크플로우를 등록할 수 없습니다.".into());
        }
        register(self.launcher()?, file)
    }

    pub(crate) fn dirs(&self) -> &SpaceDirs {
        &self.dirs
    }

    /// `~` stands for the home folder of this Mac.
    pub(crate) fn folder(&self, typed: &str) -> String {
        match typed.strip_prefix("~/") {
            Some(rest) if self.remote.is_none() => self.home.join(rest).display().to_string(),
            _ => typed.to_string(),
        }
    }

    pub fn submit(&self, job: &Job) -> Result<Value, String> {
        let agents = agents_for(self.dirs.space, job.mode, job.agent)?;
        let agents = with_model(&agents, job.agent, job.model.trim())?;
        self.call(
            "POST",
            "/api/missions",
            Some(json!({
                "workflow": match job.mode {
                    Mode::Ask => ASK,
                    Mode::Change => CHANGE,
                },
                "version": WORKFLOW_VERSION,
                "inputs": { "folder": self.folder(&job.folder), "prompt": job.prompt },
                "agents": agents,
                "title": title_of(&job.prompt),
            })),
        )
    }

    pub(crate) fn home(&self) -> &Path {
        &self.home
    }

    pub fn missions(&self) -> Result<Value, String> {
        self.call("GET", "/api/missions?limit=50", None)
    }

    pub fn mission(&self, id: &str) -> Result<Value, String> {
        self.call("GET", &format!("/api/missions/{}", checked(id)?), None)
    }

    pub fn cancel(&self, id: &str) -> Result<Value, String> {
        let path = format!("/api/missions/{}/cancel", checked(id)?);
        self.call("POST", &path, Some(json!({})))
    }

    /// Lets the running agents finish and starts no new one, until it is let go.
    pub fn hold(&self, id: &str, held: bool) -> Result<Value, String> {
        let action = if held { "hold" } else { "release" };
        let path = format!("/api/missions/{}/{action}", checked(id)?);
        self.call("POST", &path, Some(json!({})))
    }

    pub fn attempt(&self, id: &str) -> Result<Value, String> {
        self.call("GET", &format!("/api/attempts/{}", checked(id)?), None)
    }

    pub fn agents(&self) -> Result<Value, String> {
        self.call("GET", "/api/agents/health", None)
    }

    /// Asks one agent again after a sign-in. Until then Evoroute gives it no work.
    pub fn probe(&self, agent: Agent) -> Result<Value, String> {
        let name = match agent {
            Agent::Claude => "claude",
            Agent::Codex => "codex",
            Agent::Agy if self.dirs.space == Space::Work => return Err(AGY_IS_PERSONAL.into()),
            Agent::Agy => "agy",
            Agent::Auto => return Err("확인할 에이전트를 골라 주세요.".to_string()),
        };
        self.call(
            "POST",
            &format!("/api/agents/{name}/probe"),
            Some(json!({})),
        )
    }

    pub fn log(&self, id: &str) -> Result<Value, String> {
        let path = format!("/api/attempts/{}/log?tail=200", checked(id)?);
        self.call("GET", &path, None)
    }

    pub(crate) fn call(
        &self,
        method: &str,
        path: &str,
        body: Option<Value>,
    ) -> Result<Value, String> {
        let token = self.token()?;
        self.request(method, path, body, Some(&token))
    }

    fn token(&self) -> Result<String, String> {
        let file = match &self.remote {
            Some(remote) => remote.token_file.clone(),
            None => {
                // The space's programs can replace this file with a link. Following one out of the
                // space would hand them the other space's token.
                let file = self.dirs.evoroute.join(".token").canonicalize();
                let root = self.dirs.root.canonicalize();
                match (file, root) {
                    (Ok(file), Ok(root)) if file.starts_with(&root) => file,
                    _ => return Err("evoroute 토큰을 찾지 못했습니다.".to_string()),
                }
            }
        };
        let token = fs::read_to_string(file)
            .map_err(|err| format!("evoroute 토큰을 읽지 못했습니다: {err}"))?;
        let token = token.trim();
        if token.len() != 64 || !token.bytes().all(|byte| byte.is_ascii_hexdigit()) {
            return Err("evoroute 토큰 형식이 올바르지 않습니다.".to_string());
        }
        Ok(token.to_string())
    }

    fn request(
        &self,
        method: &str,
        path: &str,
        body: Option<Value>,
        token: Option<&str>,
    ) -> Result<Value, String> {
        // No proxy and no redirects: the token goes to this address only.
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .timeout_global(Some(if path.ends_with("/probe") {
                PROBE_TIMEOUT
            } else {
                REQUEST_TIMEOUT
            }))
            .http_status_as_error(false)
            .max_redirects(0)
            .proxy(None)
            .build()
            .into();
        let mut request = ureq::http::Request::builder()
            .method(method)
            .uri(format!("{}{path}", self.address));
        if let Some(token) = token {
            request = request.header("X-Evoroute-Token", token);
        }
        let sent = match body {
            Some(body) => request
                .header("Content-Type", "application/json")
                .body(body.to_string())
                .map_err(ureq::Error::from)
                .and_then(|request| agent.run(request)),
            None => request
                .body(())
                .map_err(ureq::Error::from)
                .and_then(|request| agent.run(request)),
        };
        let mut response = sent.map_err(|err| format!("evoroute에 연결하지 못했습니다: {err}"))?;
        let answer: Value = response
            .body_mut()
            .read_json()
            .map_err(|err| format!("evoroute 응답을 읽지 못했습니다: {err}"))?;
        if response.status().is_success() {
            return Ok(answer);
        }
        Err(answer["message"]
            .as_str()
            .map(str::to_string)
            .unwrap_or_else(|| format!("evoroute 오류({})", response.status())))
    }
}

/// Antigravity keeps one login per Mac, so in the work window it would use the personal account.
const AGY_IS_PERSONAL: &str =
    "Antigravity는 회사 창에서도 개인 계정으로 실행되므로 개인 창에서만 쓸 수 있습니다.";

fn register(command: impl Fn() -> io::Result<Command>, file: &Path) -> Result<(), String> {
    let output = command()
        .and_then(|mut command| command.args(["workflow", "add"]).arg(file).output())
        .map_err(|err| err.to_string())?;
    if output.status.success() {
        return Ok(());
    }
    Err(String::from_utf8_lossy(&output.stderr).trim().to_string())
}

/// The first line of what was asked, short enough for a list.
pub(crate) fn title_of(prompt: &str) -> String {
    let line = prompt.trim().lines().next().unwrap_or_default();
    line.chars().take(80).collect()
}

/// Which agents may take the job, in the order Evoroute should try them.
pub(crate) fn agents_for(
    space: Space,
    mode: Mode,
    agent: Agent,
) -> Result<Vec<&'static str>, String> {
    let agents = match (agent, mode, space) {
        // Codex runs without its own sandbox here, so nothing would stop it from changing files.
        (Agent::Codex, Mode::Ask, _) => {
            return Err("Codex는 읽기 전용을 보장하지 못해 수정 작업에만 쓸 수 있습니다.".into())
        }
        (Agent::Claude, ..) => vec!["claude"],
        (Agent::Codex, ..) => vec!["codex"],
        (Agent::Agy, _, Space::Work) => return Err(AGY_IS_PERSONAL.into()),
        (Agent::Agy, ..) => vec!["agy"],
        // Codex is taken to have a personal account only.
        // Antigravity comes last because headless `agy` ends at its first shell command.
        (Agent::Auto, Mode::Ask, Space::Personal) => vec!["claude", "agy"],
        (Agent::Auto, _, Space::Work) => vec!["claude"],
        (Agent::Auto, Mode::Change, Space::Personal) => vec!["claude", "codex", "agy"],
    };
    Ok(agents)
}

/// Names the model the way Evoroute reads it: `agent/model`.
fn with_model(agents: &[&str], agent: Agent, model: &str) -> Result<Vec<String>, String> {
    if model.is_empty() {
        return Ok(agents.iter().map(|name| name.to_string()).collect());
    }
    if agent == Agent::Auto {
        return Err("모델을 고르려면 에이전트도 골라 주세요.".into());
    }
    Ok(agents
        .iter()
        .map(|name| format!("{name}/{model}"))
        .collect())
}

fn read_remote(file: &Path, space: Space) -> Result<Option<Remote>, String> {
    let describe = |err: &dyn std::fmt::Display| format!("{}: {err}", file.display());
    let bytes = match fs::read(file) {
        Ok(bytes) => bytes,
        Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(err) => return Err(describe(&err)),
    };
    let mut engines: std::collections::HashMap<String, Remote> =
        serde_json::from_slice(&bytes).map_err(|err| describe(&err))?;
    let Some(remote) = engines.remove(space.id()) else {
        return Ok(None);
    };
    // Evoroute speaks plain HTTP, so another machine has to come through an SSH tunnel.
    let local = ["http://127.0.0.1:", "http://localhost:"]
        .iter()
        .find_map(|prefix| remote.address.strip_prefix(prefix))
        .is_some_and(|port| port.trim_end_matches('/').parse::<u16>().is_ok());
    if !local {
        return Err(describe(
            &"address는 http://127.0.0.1:<포트> 형식이어야 합니다",
        ));
    }
    Ok(Some(remote))
}

fn is_supported(version: &str) -> bool {
    let mut parts = version.split('.').map(|part| part.parse::<u32>().ok());
    matches!((parts.next(), parts.next()), (Some(Some(major)), Some(Some(minor))) if (major, minor) >= MIN_VERSION)
}

/// Ids come from the page and go into a URL path.
pub(crate) fn checked(id: &str) -> Result<&str, String> {
    let valid = !id.is_empty() && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_');
    valid.then_some(id).ok_or("잘못된 ID입니다.".to_string())
}

pub(crate) fn evoroute_for(window: &WebviewWindow) -> Result<Evoroute, String> {
    let space = Space::from_label(window.label()).ok_or("알 수 없는 창입니다.")?;
    let home = window.path().home_dir().map_err(|err| err.to_string())?;
    Evoroute::new(&home, space)
}

#[tauri::command(async)]
pub fn evoroute_start(window: WebviewWindow) -> Result<Status, String> {
    evoroute_for(&window)?.start()
}

#[tauri::command(async)]
pub fn evoroute_submit(window: WebviewWindow, job: Job) -> Result<Value, String> {
    evoroute_for(&window)?.submit(&job)
}

#[tauri::command(async)]
pub fn evoroute_missions(window: WebviewWindow) -> Result<Value, String> {
    Workflows::new(evoroute_for(&window)?).all_runs()
}

#[tauri::command(async)]
pub fn evoroute_mission(window: WebviewWindow, id: String) -> Result<Value, String> {
    evoroute_for(&window)?.mission(&id)
}

#[tauri::command(async)]
pub fn evoroute_cancel(window: WebviewWindow, id: String) -> Result<Value, String> {
    evoroute_for(&window)?.cancel(&id)
}

#[tauri::command(async)]
pub fn evoroute_attempt(window: WebviewWindow, id: String) -> Result<Value, String> {
    evoroute_for(&window)?.attempt(&id)
}

#[tauri::command(async)]
pub fn evoroute_agents(window: WebviewWindow) -> Result<Value, String> {
    evoroute_for(&window)?.agents()
}

#[tauri::command(async)]
pub fn evoroute_probe(window: WebviewWindow, agent: Agent) -> Result<Value, String> {
    evoroute_for(&window)?.probe(agent)
}

#[tauri::command(async)]
pub fn evoroute_log(window: WebviewWindow, id: String) -> Result<Value, String> {
    evoroute_for(&window)?.log(&id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn work_never_reaches_the_shared_login_or_an_unsandboxed_reader_by_itself() {
        let auto = |space, mode| agents_for(space, mode, Agent::Auto).unwrap();
        for mode in [Mode::Ask, Mode::Change] {
            assert_eq!(auto(Space::Work, mode), ["claude"]);
            assert!(agents_for(Space::Work, mode, Agent::Agy).is_err());
            assert!(agents_for(Space::Personal, mode, Agent::Agy).is_ok());
        }
        for space in Space::ALL {
            assert!(!auto(space, Mode::Ask).contains(&"codex"));
            assert!(agents_for(space, Mode::Ask, Agent::Codex).is_err());
        }
    }

    #[test]
    fn a_model_needs_an_agent() {
        let name = |agent, model| with_model(&["claude"], agent, model);
        assert_eq!(name(Agent::Claude, "opus").unwrap(), ["claude/opus"]);
        assert_eq!(name(Agent::Auto, "").unwrap(), ["claude"]);
        assert!(name(Agent::Auto, "opus").is_err());
    }

    #[test]
    fn only_versions_with_parallel_steps_are_supported() {
        for (version, supported) in [
            ("0.1.0", false),
            ("0.4.0", false),
            ("0.6.0", false),
            ("0.7.0", true),
            ("1.0.0", true),
            ("", false),
            ("x", false),
        ] {
            assert_eq!(is_supported(version), supported, "{version}");
        }
    }

    #[test]
    fn a_remote_engine_has_to_be_a_local_tunnel() {
        let file = std::env::temp_dir().join(format!("dw-engines-{}.json", std::process::id()));
        let read = |address: &str| {
            let engines = json!({"work": {"address": address, "token_file": "/t"}});
            fs::write(&file, engines.to_string()).unwrap();
            read_remote(&file, Space::Work)
        };
        assert!(read("http://127.0.0.1:7912").unwrap().is_some());
        assert!(read("http://example.com:7912").is_err());
        assert!(read("http://127.0.0.1:7912@example.com").is_err());
        assert!(read_remote(&file, Space::Personal).unwrap().is_none());
        fs::remove_file(&file).unwrap();
        assert!(read_remote(&file, Space::Work).unwrap().is_none());
    }

    #[test]
    fn ids_cannot_change_the_path() {
        assert!(checked("m_20261206_0001").is_ok());
        for id in ["", "../missions", "a/b", "a?x"] {
            assert!(checked(id).is_err(), "{id}");
        }
    }
}
