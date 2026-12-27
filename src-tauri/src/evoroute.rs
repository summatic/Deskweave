//! Talks to Evoroute, which runs delegated agent work. Each space has its own instance, a separate
//! process behind an HTTP address, so work goes on when the app closes and the instance can later
//! live on another machine behind an SSH tunnel. The app opens that tunnel and starts that instance
//! for the window's `Machine`. In `engines.json` the user can name an instance to look after by hand.

pub mod runs;

use std::collections::HashMap;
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
pub(crate) use crate::core::agent::{agents_for, AGY_IS_PERSONAL};
pub use crate::core::agent::{Agent, Mode};
pub(crate) use crate::core::workflow::checked;
use crate::guard::Guard;
use crate::herdr::find_program;
use crate::machine::far::{is_host, Far};
use crate::machine::Machine;
use crate::space::{Space, SpaceDirs};
use crate::workflows::Workflows;

/// 0.6 starts agents through the launcher. An older one would give them its own, looser limits. 0.7
/// can pause a run, 0.8 keeps the limits of a bot, and 0.9 starts its MCP servers.
const MIN_VERSION: (u32, u32) = (0, 9);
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
    /// The other machine as `ssh` knows it. Without it the app cannot give it workflows.
    ssh: Option<String>,
}

impl Remote {
    fn port(&self) -> Option<u16> {
        ["http://127.0.0.1:", "http://localhost:"]
            .iter()
            .find_map(|prefix| self.address.strip_prefix(prefix))
            .and_then(|port| port.trim_end_matches('/').parse().ok())
    }
}

pub struct Evoroute {
    home: PathBuf,
    dirs: SpaceDirs,
    other: SpaceDirs,
    address: String,
    remote: Option<Remote>,
    /// The machine that the app runs the instance on, if that is not this one.
    machine: Option<Machine>,
}

impl Evoroute {
    pub fn new(home: &Path, space: Space) -> Result<Self, String> {
        let remote = read_remotes(&remotes_file(home))?.remove(space.id());
        let dirs = SpaceDirs::new(home, space);
        let machine = Machine::of(&dirs).filter(|it| it.work && remote.is_none());
        let address = match (&remote, &machine) {
            (Some(remote), _) => remote.address.trim_end_matches('/').to_string(),
            (None, Some(_)) => format!("http://127.0.0.1:{}", space.far_port()),
            (None, None) => format!("http://127.0.0.1:{}", space.evoroute_port()),
        };
        Ok(Self {
            home: home.to_path_buf(),
            dirs,
            other: SpaceDirs::new(home, space.other()),
            address,
            remote,
            machine,
        })
    }

    /// Whether it runs on another machine, where the files of this Mac are not.
    pub(crate) fn is_far(&self) -> bool {
        self.remote.is_some() || self.machine.is_some()
    }

    pub fn status(&self) -> Status {
        let Ok(health) = self.request("GET", "/api/health", None, None) else {
            return Status::Stopped {
                address: self.address.clone(),
                managed: !self.is_far(),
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
        if self.remote.is_some() {
            if matches!(status, Status::Running { .. }) {
                self.register_far_workflows()?;
            }
            return Ok(status);
        }
        if let Some(machine) = &self.machine {
            return self.start_far(machine, status);
        }
        if !matches!(status, Status::Stopped { .. }) {
            return Ok(status);
        }
        self.dirs
            .prepare(&self.other)
            .and_then(|()| move_out_of_reach(&self.dirs))
            .map_err(|err| format!("폴더 준비 실패: {err}"))?;
        let command = self.launcher()?;
        self.check_version(&command)?;
        self.register_workflows(&command)?;

        let log_path = self.dirs.engine.join("daemon.log");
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

    fn start_far(&self, machine: &Machine, mut status: Status) -> Result<Status, String> {
        if matches!(status, Status::Stopped { .. }) {
            machine.start_evoroute(&self.dirs)?;
            let deadline = Instant::now() + START_TIMEOUT;
            while matches!(status, Status::Stopped { .. }) {
                if Instant::now() > deadline {
                    return Err(format!(
                        "{host}의 evoroute가 응답하지 않습니다. 기록: {host}의 ~/Deskweave/far/{space}/evoroute/daemon.log",
                        host = machine.host,
                        space = self.dirs.space.id()
                    ));
                }
                thread::sleep(Duration::from_millis(200));
                status = self.status();
            }
        }
        if matches!(status, Status::Running { .. }) {
            self.register_far_workflows()?;
        }
        Ok(status)
    }

    /// Asks the space's own instance to end. What waits in it goes on after the next start.
    pub fn stop(&self) -> Result<(), String> {
        let _starting = STARTING.lock().unwrap_or_else(|err| err.into_inner());
        if self.remote.is_some() {
            return Err("다른 컴퓨터의 Evoroute는 그 컴퓨터에서 끝내 주세요.".into());
        }
        let Ok(health) = self.request("GET", "/api/health", None, None) else {
            return Ok(());
        };
        let pid = health["pid"]
            .as_i64()
            .and_then(|pid| libc::pid_t::try_from(pid).ok())
            // Others stand for whole groups of processes.
            .filter(|pid| *pid > 1)
            .ok_or("Evoroute의 프로세스를 찾지 못했습니다.")?;
        if let Some(machine) = &self.machine {
            machine.stop_evoroute(&self.dirs, pid)?;
        // SAFETY: sends a signal and touches no memory.
        } else if unsafe { libc::kill(pid, libc::SIGTERM) } != 0 {
            let err = io::Error::last_os_error();
            return Err(format!("Evoroute를 끝내지 못했습니다: {err}"));
        }
        let deadline = Instant::now() + START_TIMEOUT;
        while Instant::now() < deadline {
            if matches!(self.status(), Status::Stopped { .. }) {
                return Ok(());
            }
            thread::sleep(Duration::from_millis(100));
        }
        Err("Evoroute가 아직 끝나지 않았습니다.".into())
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
            let (guard, launcher) =
                Guard::new(&self.home, &self.dirs, &self.other)?.for_engine(&self.dirs)?;
            let mut command = guard.command(&program)?;
            self.dirs.apply_engine_env(&mut command, &launcher);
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
        Err(too_old(detail.lines().next().unwrap_or_default()))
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

    /// The app's own two workflows, unless the other machine has them already.
    fn register_far_workflows(&self) -> Result<(), String> {
        let Some(far) = self.far()? else {
            return Ok(());
        };
        let known = self.call("GET", "/api/workflows", None)?;
        let known = known["workflows"].as_array();
        for (name, content) in WORKFLOWS {
            let id = name.trim_end_matches(".yaml");
            let has = known.into_iter().flatten().any(|row| {
                row["id"] == id && row["version"].as_u64() >= Some(u64::from(WORKFLOW_VERSION))
            });
            if !has {
                let name = format!("{id}-{WORKFLOW_VERSION}.yaml");
                far.register(&name, content.as_bytes())?;
            }
        }
        Ok(())
    }

    /// The other machine, if there is one that the app can give commands to.
    fn far(&self) -> Result<Option<Far>, String> {
        if let Some(machine) = &self.machine {
            return Ok(Some(machine.reach(&self.dirs)?.0));
        }
        let host = self.remote.as_ref().and_then(|remote| remote.ssh.clone());
        Ok(host.map(|host| Far {
            host,
            space: self.dirs.space,
            socket: None,
            evoroute_env: String::new(),
        }))
    }

    /// Registers a workflow file of this space. Evoroute has no request for it, because a workflow
    /// can hold commands, so it goes to another machine through SSH.
    pub(crate) fn register(&self, file: &Path) -> Result<(), String> {
        if !self.is_far() {
            return register(self.launcher()?, file);
        }
        let far = self.far()?.ok_or(
            "다른 컴퓨터의 Evoroute에 워크플로우를 등록하려면 engines.json에 ssh를 적어 주세요.",
        )?;
        let name = file.file_name().unwrap_or_default().to_string_lossy();
        let content = fs::read(file).map_err(|err| format!("{}: {err}", file.display()))?;
        far.register(&name, &content)
    }

    /// Where the app can read the copy that a run worked in. One on another machine is brought here.
    fn near(&self, run: &str, copy: String) -> Result<String, String> {
        let Some(far) = self.far()? else {
            return Ok(copy);
        };
        let here = self.dirs.copies.join(format!("far-{}", checked(run)?));
        // Anew every time, because a run that went on after a limit has changed more.
        far.bring(&copy, &here)?;
        Ok(here.display().to_string())
    }

    pub(crate) fn dirs(&self) -> &SpaceDirs {
        &self.dirs
    }

    /// `~` stands for the home folder of the machine that runs it.
    pub(crate) fn folder(&self, typed: &str) -> String {
        let Some(rest) = typed.strip_prefix("~/") else {
            return typed.to_string();
        };
        let reached = self.machine.as_ref().map(|it| it.reach(&self.dirs));
        match reached {
            Some(Ok((_, found))) => format!("{}/{rest}", found.home),
            None if self.remote.is_none() => self.home.join(rest).display().to_string(),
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
        self.call("GET", "/api/missions?limit=100", None)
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
        // Subagents write into the same log. Evoroute also stops at 256 KB.
        let path = format!("/api/attempts/{}/log?tail=1000", checked(id)?);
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
        let read = |file: PathBuf| {
            fs::read_to_string(file)
                .map_err(|err| format!("evoroute 토큰을 읽지 못했습니다: {err}"))
        };
        let token = match (&self.remote, &self.machine) {
            (Some(remote), _) => read(remote.token_file.clone())?,
            (None, Some(machine)) => machine.token(&self.dirs)?,
            (None, None) => read(self.dirs.evoroute.join(".token"))?,
        };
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
        // Without the connection, whatever answers at its port here is not the other machine.
        if let Some(machine) = &self.machine {
            machine.reach(&self.dirs)?;
        }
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

/// Versions before the records kept Evoroute's folder inside the space, where agents could read its
/// token and change its database. Called only while Evoroute is not running.
fn move_out_of_reach(dirs: &SpaceDirs) -> io::Result<()> {
    let before = dirs.root.join("evoroute");
    let is_folder = fs::symlink_metadata(&before).is_ok_and(|found| found.is_dir());
    if !is_folder || dirs.evoroute.join("evoroute.db").exists() {
        return Ok(());
    }
    fs::create_dir_all(&dirs.engine)?;
    // The guard may have made it already, for the copies. Nothing is in there yet.
    for empty in [&dirs.copies, &dirs.evoroute] {
        allow_missing(fs::remove_dir(empty))?;
    }
    fs::rename(&before, &dirs.evoroute)?;
    // Agents may know the token, and tmux runs what its settings say. Evoroute makes both anew.
    for old in [".token", "tmux.conf"] {
        allow_missing(fs::remove_file(dirs.evoroute.join(old)))?;
    }
    // The guard opens this folder to agents, so a link here would open whatever it leads to.
    if dirs.copies.is_symlink() {
        fs::remove_file(&dirs.copies)?;
    }
    // Earlier runs are recorded with the paths of their logs and copies.
    std::os::unix::fs::symlink(&dirs.evoroute, &before)
}

fn allow_missing(done: io::Result<()>) -> io::Result<()> {
    match done {
        Err(err) if err.kind() != io::ErrorKind::NotFound => Err(err),
        _ => Ok(()),
    }
}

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

type Remotes = HashMap<String, Remote>;

/// The token files and local ports of the instances that the app does not start itself.
pub(crate) fn remotes(home: &Path) -> Result<Vec<(u16, PathBuf)>, String> {
    let known = read_remotes(&remotes_file(home))?;
    Ok(known
        .into_values()
        .filter_map(|remote| Some((remote.port()?, remote.token_file)))
        .collect())
}

/// Whether the user looks after the space's instance by hand.
pub(crate) fn is_elsewhere(home: &Path, space: Space) -> Result<bool, String> {
    Ok(read_remotes(&remotes_file(home))?.contains_key(space.id()))
}

fn remotes_file(home: &Path) -> PathBuf {
    home.join("Deskweave").join("engines.json")
}

fn read_remotes(file: &Path) -> Result<Remotes, String> {
    let describe = |err: &dyn std::fmt::Display| format!("{}: {err}", file.display());
    let bytes = match fs::read(file) {
        Ok(bytes) => bytes,
        Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(Remotes::new()),
        Err(err) => return Err(describe(&err)),
    };
    let remotes: Remotes = serde_json::from_slice(&bytes).map_err(|err| describe(&err))?;
    // Evoroute speaks plain HTTP, so another machine has to come through an SSH tunnel.
    if remotes.values().any(|remote| remote.port().is_none()) {
        return Err(describe(
            &"address는 http://127.0.0.1:<포트> 형식이어야 합니다",
        ));
    }
    let hosts = remotes.values().filter_map(|remote| remote.ssh.as_deref());
    if hosts.into_iter().any(|host| !is_host(host)) {
        return Err(describe(
            &"ssh는 ~/.ssh/config에 적은 이름이나 사용자@주소여야 합니다",
        ));
    }
    Ok(remotes)
}

fn is_supported(version: &str) -> bool {
    let mut parts = version.split('.').map(|part| part.parse::<u32>().ok());
    matches!((parts.next(), parts.next()), (Some(Some(major)), Some(Some(minor))) if (major, minor) >= MIN_VERSION)
}

fn too_old(detail: &str) -> String {
    let (major, minor) = MIN_VERSION;
    format!("evoroute {major}.{minor} 이상이 필요합니다. {detail}")
}

pub(crate) fn check_supported(version: &str) -> Result<(), String> {
    if is_supported(version) {
        return Ok(());
    }
    Err(too_old(&format!("그 컴퓨터의 버전: {version}")))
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
    fn a_model_needs_an_agent() {
        let name = |agent, model| with_model(&["claude"], agent, model);
        assert_eq!(name(Agent::Claude, "opus").unwrap(), ["claude/opus"]);
        assert_eq!(name(Agent::Auto, "").unwrap(), ["claude"]);
        assert!(name(Agent::Auto, "opus").is_err());
    }

    #[test]
    fn only_versions_that_keep_a_bots_limits_are_supported() {
        for (version, supported) in [
            ("0.1.0", false),
            ("0.4.0", false),
            ("0.6.0", false),
            ("0.7.0", false),
            ("0.8.0", false),
            ("0.9.0", true),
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
            read_remotes(&file)
        };
        assert_eq!(
            read("http://127.0.0.1:7912").unwrap()["work"].port(),
            Some(7912)
        );
        assert!(read("http://example.com:7912").is_err());
        assert!(read("http://127.0.0.1:7912@example.com").is_err());
        fs::remove_file(&file).unwrap();
        assert!(read_remotes(&file).unwrap().is_empty());
    }

    #[test]
    fn ids_cannot_change_the_path() {
        assert!(checked("m_20261206_0001").is_ok());
        for id in ["", "../missions", "a/b", "a?x"] {
            assert!(checked(id).is_err(), "{id}");
        }
    }
}
