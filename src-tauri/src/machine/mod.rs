//! The other machine of a window: its terminals, its Evoroute and its development servers, reached
//! through one SSH connection that the app keeps open and makes again when it breaks.
//!
//! The limits of `Guard` do not reach that far. What runs there can use whatever its SSH account can,
//! so the two windows may not share one machine.

pub mod far;
mod link;

use std::collections::HashMap;
use std::fs;
use std::net::{Ipv4Addr, SocketAddr, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use tauri::{Manager, WebviewWindow};

use crate::evoroute::{self, Evoroute};
use crate::preferences::Preferences;
use crate::space::{replace_file, Space, SpaceDirs};
use far::{is_host, output_of, Far, Found};
use link::Link;

const FIRST_WAIT: Duration = Duration::from_secs(2);
const LONGEST_WAIT: Duration = Duration::from_secs(60);
const LOOK_EVERY: Duration = Duration::from_millis(500);
const LOCAL_PORT_TIMEOUT: Duration = Duration::from_millis(200);

/// What the user chose for one window.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
pub struct Machine {
    /// As `ssh` knows it.
    pub host: String,
    /// Whether delegated work runs there instead of here.
    #[serde(default)]
    pub work: bool,
    /// Its ports that open here under the same number.
    #[serde(default)]
    pub ports: Vec<u16>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum State {
    #[default]
    Off,
    Connecting,
    Connected,
    Lost,
}

/// What the app knows about the connection now.
#[derive(Clone, Debug, Default)]
struct Now {
    state: State,
    problem: Option<String>,
    /// What does not work although the connection does.
    warnings: Vec<String>,
    found: Option<Found>,
    /// Of the Evoroute there. Only in memory.
    token: Option<String>,
    /// The user does not want to wait for the next try.
    hurry: bool,
}

/// By the file with the window's choice, which names the window and, in tests, the home.
static NOW: LazyLock<Mutex<HashMap<PathBuf, Now>>> = LazyLock::new(Mutex::default);

fn now(dirs: &SpaceDirs) -> Now {
    let all = NOW.lock().unwrap_or_else(|err| err.into_inner());
    all.get(&file(dirs)).cloned().unwrap_or_default()
}

fn note(dirs: &SpaceDirs, change: impl FnOnce(&mut Now)) {
    let mut all = NOW.lock().unwrap_or_else(|err| err.into_inner());
    change(all.entry(file(dirs)).or_default());
}

fn file(dirs: &SpaceDirs) -> PathBuf {
    dirs.settings.join("machine.json")
}

impl Machine {
    /// A file that cannot be read counts as missing, because the app has to go on without asking.
    pub fn of(dirs: &SpaceDirs) -> Option<Self> {
        let bytes = fs::read(file(dirs)).ok()?;
        let machine: Self = serde_json::from_slice(&bytes)
            .inspect_err(|err| eprintln!("{}: {err}", file(dirs).display()))
            .ok()?;
        is_host(&machine.host).then_some(machine)
    }

    pub fn save(&self, home: &Path, space: Space) -> Result<(), String> {
        let dirs = SpaceDirs::new(home, space);
        if !is_host(&self.host) {
            return Err("~/.ssh/config에 적은 이름이나 사용자@주소를 넣어 주세요.".into());
        }
        let theirs = Machine::of(&SpaceDirs::new(home, space.other()));
        if theirs.is_some_and(|it| it.host.eq_ignore_ascii_case(&self.host)) {
            return Err(
                "다른 창에서 쓰는 컴퓨터입니다. 두 창의 파일이 섞이지 않게 한 창에서만 연결할 수 있습니다."
                    .into(),
            );
        }
        if self.ports.iter().any(|port| *port < 1024) {
            return Err("포트는 1024부터 65535 사이로 적어 주세요.".into());
        }
        if self
            .ports
            .iter()
            .any(|port| Space::ALL.into_iter().any(|it| it.takes(*port)))
        {
            return Err("Deskweave가 쓰는 포트는 열 수 없습니다.".into());
        }
        if self.work && evoroute::is_elsewhere(home, space)? {
            return Err(
                "engines.json에 이 창의 Evoroute가 이미 적혀 있습니다. 그 항목을 지운 뒤 켜 주세요."
                    .into(),
            );
        }
        let json = serde_json::to_vec_pretty(self).map_err(|err| err.to_string())?;
        fs::create_dir_all(&dirs.settings)
            .and_then(|()| replace_file(&file(&dirs), &json))
            .map_err(|err| format!("설정을 저장하지 못했습니다: {err}"))
    }

    pub fn forget(home: &Path, space: Space) -> Result<(), String> {
        match fs::remove_file(file(&SpaceDirs::new(home, space))) {
            Err(err) if err.kind() != std::io::ErrorKind::NotFound => {
                Err(format!("설정을 지우지 못했습니다: {err}"))
            }
            _ => Ok(()),
        }
    }

    fn far(&self, dirs: &SpaceDirs) -> Far {
        Far {
            host: self.host.clone(),
            space: dirs.space,
            socket: Some(socket(dirs)),
            evoroute_env: evoroute_env(dirs),
        }
    }

    /// The machine while it is connected.
    pub fn reach(&self, dirs: &SpaceDirs) -> Result<(Far, Found), String> {
        let now = now(dirs);
        match now.found {
            Some(found) if now.state == State::Connected => Ok((self.far(dirs), found)),
            _ => Err(format!(
                "{}에 연결되어 있지 않습니다. {}",
                self.host,
                now.problem.unwrap_or_default()
            )
            .trim()
            .to_string()),
        }
    }

    /// The token of the Evoroute there, asked for once in each connection.
    pub fn token(&self, dirs: &SpaceDirs) -> Result<String, String> {
        if let Some(token) = now(dirs).token {
            return Ok(token);
        }
        let (far, _) = self.reach(dirs)?;
        let script = format!("{}cat \"$EVOROUTE_HOME/.token\"", far.evoroute_env);
        let answer = output_of(&mut far.login(&script))?;
        // The user's shell files can print something before it.
        let token = answer.trim().lines().last().unwrap_or_default().to_string();
        note(dirs, |now| now.token = Some(token.clone()));
        Ok(token)
    }

    /// Starts the Evoroute there. It goes on when the connection ends.
    pub fn start_evoroute(&self, dirs: &SpaceDirs) -> Result<(), String> {
        let (far, found) = self.reach(dirs)?;
        if found.evoroute.is_none() {
            return Err(format!(
                "{}의 로그인 셸에서 evoroute를 찾지 못했습니다. 그 컴퓨터에 설치해 주세요.",
                self.host
            ));
        }
        let env = &far.evoroute_env;
        let version = output_of(&mut far.login(&format!("{env}evoroute --version")))?;
        evoroute::check_supported(version.trim().lines().last().unwrap_or_default())?;
        // The file with the token must not be there for other accounts of that machine.
        let script = format!(
            "{env}umask 077; mkdir -p \"$EVOROUTE_HOME\" \"$TMUX_TMPDIR\" && \
             {{ nohup evoroute daemon </dev/null >>\"$EVOROUTE_HOME/daemon.log\" 2>&1 & }}"
        );
        note(dirs, |now| now.token = None);
        output_of(&mut far.login(&script)).map(drop)
    }

    pub fn stop_evoroute(&self, dirs: &SpaceDirs, pid: i32) -> Result<(), String> {
        let (far, found) = self.reach(dirs)?;
        output_of(&mut far.program(&found, &["kill", &pid.to_string()])).map(drop)
    }
}

/// Closed to the agents of both windows, or they could use the connection. See `Guard`.
fn socket(dirs: &SpaceDirs) -> PathBuf {
    dirs.engine.join("ssh")
}

/// The Evoroute there has a folder and a port of its own, so it never meets one that the user or a
/// Deskweave on that machine runs. It puts agents in their own sandboxes, as no guard is around it.
fn evoroute_env(dirs: &SpaceDirs) -> String {
    let space = dirs.space.id();
    let runs = u32::from(Preferences::of(dirs).runs_per_hour);
    format!(
        "EVOROUTE_HOME=\"$HOME/Deskweave/far/{space}/evoroute\"; \
         TMUX_TMPDIR=\"$HOME/Deskweave/far/{space}/run\"; \
         EVOROUTE_PORT={port}; EVOROUTE_KEYCHAIN_PREFIX=deskweave-far-{space}; \
         EVOROUTE_MAX_PARALLEL=2; EVOROUTE_MAX_MISSIONS_PER_HOUR={runs}; \
         EVOROUTE_MAX_ATTEMPTS_PER_DAY={tries}; \
         export EVOROUTE_HOME TMUX_TMPDIR EVOROUTE_PORT EVOROUTE_KEYCHAIN_PREFIX \
         EVOROUTE_MAX_PARALLEL EVOROUTE_MAX_MISSIONS_PER_HOUR EVOROUTE_MAX_ATTEMPTS_PER_DAY; ",
        port = dirs.space.far_port(),
        tries = runs * 10,
    )
}

/// Keeps the connection of each window for as long as the app runs.
pub fn watch(home: &Path) {
    for space in Space::ALL {
        let home = home.to_path_buf();
        thread::spawn(move || keep(&home, space));
    }
}

fn keep(home: &Path, space: Space) {
    let dirs = SpaceDirs::new(home, space);
    let mut wait = FIRST_WAIT;
    loop {
        let Some(machine) = Machine::of(&dirs) else {
            note(&dirs, |now| *now = Now::default());
            wait = FIRST_WAIT;
            thread::sleep(LOOK_EVERY);
            continue;
        };
        let is_same = || Machine::of(&dirs).as_ref() == Some(&machine);
        note(&dirs, |now| {
            now.state = State::Connecting;
            now.hurry = false;
        });
        let problem = match connect(&machine, &dirs) {
            Ok(mut link) => {
                wait = FIRST_WAIT;
                if machine.work {
                    if let Err(err) = Evoroute::new(home, space).and_then(|it| it.start()) {
                        note(&dirs, |now| now.warnings.push(err));
                    }
                }
                while link.is_open() && is_same() {
                    thread::sleep(LOOK_EVERY);
                }
                format!("연결이 끊겼습니다. {}", link.last_words())
                    .trim()
                    .to_string()
            }
            Err(problem) => problem,
        };
        if !is_same() {
            wait = FIRST_WAIT;
            note(&dirs, |now| *now = Now::default());
            continue;
        }
        note(&dirs, |now| {
            *now = Now {
                state: State::Lost,
                problem: Some(problem),
                ..Now::default()
            }
        });
        let until = Instant::now() + wait;
        while Instant::now() < until && is_same() && !crate::machine::now(&dirs).hurry {
            thread::sleep(LOOK_EVERY);
        }
        wait = (wait * 2).min(LONGEST_WAIT);
    }
}

fn connect(machine: &Machine, dirs: &SpaceDirs) -> Result<Link, String> {
    fs::create_dir_all(&dirs.engine).map_err(|err| format!("폴더 준비 실패: {err}"))?;
    let far = machine.far(dirs);
    link::close(&far);
    let mut ports = Vec::new();
    let mut warnings = Vec::new();
    let engine = machine.work.then(|| dirs.space.far_port());
    for port in engine.into_iter().chain(machine.ports.iter().copied()) {
        // SSH would only say so in its log.
        if is_used(port) {
            warnings.push(format!(
                "{port} 포트를 이 Mac의 다른 프로그램이 쓰고 있어 열지 못했습니다."
            ));
        } else {
            ports.push(port);
        }
    }
    let link = Link::open(&far, &ports)?;
    let found = far.look()?;
    note(dirs, |now| {
        *now = Now {
            state: State::Connected,
            warnings,
            found: Some(found),
            ..Now::default()
        }
    });
    Ok(link)
}

fn is_used(port: u16) -> bool {
    let address = SocketAddr::from((Ipv4Addr::LOCALHOST, port));
    TcpStream::connect_timeout(&address, LOCAL_PORT_TIMEOUT).is_ok()
}

/// SSH goes on by itself, so it is told to end with the app. What runs on the machine stays.
pub fn leave(home: &Path) {
    for space in Space::ALL {
        let dirs = SpaceDirs::new(home, space);
        if let Some(machine) = Machine::of(&dirs) {
            link::close(&machine.far(&dirs));
        }
    }
}

/// The names in the user's SSH settings, to choose from.
fn known_hosts(home: &Path) -> Vec<String> {
    let config = fs::read_to_string(home.join(".ssh").join("config")).unwrap_or_default();
    hosts_in(&config)
}

fn hosts_in(config: &str) -> Vec<String> {
    let mut hosts: Vec<String> = Vec::new();
    for line in config.lines() {
        let mut words = line.split([' ', '\t', '=']).filter(|word| !word.is_empty());
        if !words
            .next()
            .is_some_and(|key| key.eq_ignore_ascii_case("host"))
        {
            continue;
        }
        for name in words.take_while(|name| !name.starts_with('#')) {
            if is_host(name) && !hosts.iter().any(|known| known == name) {
                hosts.push(name.to_string());
            }
        }
    }
    hosts
}

#[derive(Debug, Serialize)]
pub struct View {
    machine: Option<Machine>,
    state: State,
    problem: Option<String>,
    warnings: Vec<String>,
    /// Whether its terminals can be opened.
    herdr: bool,
    hosts: Vec<String>,
}

pub fn view(home: &Path, space: Space) -> View {
    let dirs = SpaceDirs::new(home, space);
    let now = now(&dirs);
    View {
        machine: Machine::of(&dirs),
        state: now.state,
        problem: now.problem,
        warnings: now.warnings,
        herdr: now.found.is_some_and(|found| found.herdr.is_some()),
        hosts: known_hosts(home),
    }
}

fn place(window: &WebviewWindow) -> Result<(PathBuf, Space), String> {
    let space = Space::from_label(window.label()).ok_or("알 수 없는 창입니다.")?;
    let home = window.path().home_dir().map_err(|err| err.to_string())?;
    Ok((home, space))
}

#[tauri::command(async)]
pub fn machine_view(window: WebviewWindow) -> Result<View, String> {
    let (home, space) = place(&window)?;
    Ok(view(&home, space))
}

/// Runs on the main thread on purpose: async commands could save an older choice last.
#[tauri::command]
pub fn machine_save(window: WebviewWindow, machine: Machine) -> Result<(), String> {
    let (home, space) = place(&window)?;
    machine.save(&home, space)
}

#[tauri::command]
pub fn machine_forget(window: WebviewWindow) -> Result<(), String> {
    let (home, space) = place(&window)?;
    Machine::forget(&home, space)
}

/// Tries again at once.
#[tauri::command]
pub fn machine_retry(window: WebviewWindow) -> Result<(), String> {
    let (home, space) = place(&window)?;
    note(&SpaceDirs::new(&home, space), |now| now.hurry = true);
    Ok(())
}

/// Opens one of the machine's ports in the browser, and only one that the user named.
#[tauri::command(async)]
pub fn machine_open_port(window: WebviewWindow, port: u16) -> Result<(), String> {
    let (home, space) = place(&window)?;
    let machine = Machine::of(&SpaceDirs::new(&home, space));
    if !machine.is_some_and(|it| it.ports.contains(&port)) {
        return Err("열어 둔 포트가 아닙니다.".into());
    }
    crate::links::open_local(port)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_names_that_stand_for_one_machine_are_offered() {
        let config = "# mine\nHost studio  mini\n  HostName 10.0.0.2\nhost=lab # old\n\
                      Host *.corp !x ?y *\nMatch host z\nHost studio\n";
        assert_eq!(hosts_in(config), ["studio", "mini", "lab"]);
    }

    #[test]
    fn a_window_keeps_its_machine_to_itself() {
        let home = std::env::temp_dir().join(format!("dw-machine-{}", std::process::id()));
        let studio = Machine {
            host: "studio".into(),
            work: true,
            ports: vec![3000],
        };
        studio.save(&home, Space::Work).unwrap();
        let [personal, work] = Space::ALL.map(|space| SpaceDirs::new(&home, space));
        assert_eq!(Machine::of(&work), Some(studio.clone()));
        assert_eq!(Machine::of(&personal), None);
        let refused = |change: &dyn Fn(&mut Machine)| {
            let mut machine = Machine {
                host: "lab".into(),
                ..studio.clone()
            };
            change(&mut machine);
            machine.save(&home, Space::Personal).is_err()
        };
        assert!(refused(&|it| it.host = "Studio".into()));
        assert!(refused(&|it| it.host = "-oProxyCommand=x".into()));
        assert!(refused(&|it| it.ports = vec![22]));
        assert!(refused(&|it| it.ports = vec![Space::Work.evoroute_port()]));
        assert!(refused(&|it| it.ports = vec![Space::Work.far_port()]));
        assert!(!refused(&|_| ()));
        Machine::forget(&home, Space::Work).unwrap();
        Machine::forget(&home, Space::Work).unwrap();
        assert_eq!(Machine::of(&work), None);
        fs::remove_dir_all(&home).unwrap();
    }
}
