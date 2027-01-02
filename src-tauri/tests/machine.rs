//! The other machine of a window, through a real SSH server. It is this same machine with another home
//! folder. On Linux it also gets a network of its own, so that the ports go through SSH. On macOS that
//! is not possible, and the port of Evoroute is the same one on both sides.

use std::fs;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::os::fd::OwnedFd;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::channel;
use std::thread;
use std::time::{Duration, Instant};

use deskweave_lib::attention::far_terminals;
use deskweave_lib::core::ports::{RunState, Runs};
use deskweave_lib::evoroute::runs::Engine;
use deskweave_lib::evoroute::{Agent, Evoroute, Mode, Status};
use deskweave_lib::herdr::{Herdr, TerminalCommand};
use deskweave_lib::machine::{self, Machine};
use deskweave_lib::space::{Space, SpaceDirs, EVOROUTE_PORTS};
use deskweave_lib::workflows::{Choice, Node, Worker, Workflow};
use serde_json::Value;

const FIRST_PORT: u16 = 17841;
const DEV_PORT: u16 = 17899;
const SESSION: &str = "deskweave-far-personal";
const AGENT: &str = r###"#!/usr/bin/env node
const { execSync } = require("node:child_process");
require("node:fs").readFileSync(0, "utf8");
execSync("echo far > made.txt");
console.log(JSON.stringify({ type: "result", subtype: "success", result: "만들었습니다" }));
"###;

/// This Mac's home, the other machine's, and what connects them.
struct Test {
    root: PathBuf,
    here: PathBuf,
    far: PathBuf,
    /// Holds the network of the other machine.
    network: Option<Child>,
}

fn run(command: &mut Command) {
    let output = command.output().unwrap();
    assert!(output.status.success(), "{command:?}: {output:?}");
}

fn program(file: &Path, content: &str) {
    fs::write(file, content).unwrap();
    fs::set_permissions(file, fs::Permissions::from_mode(0o755)).unwrap();
}

fn network() -> Option<Child> {
    let mut child = Command::new("unshare")
        .args([
            "-n",
            "sh",
            "-c",
            "ip link set lo up && echo up && exec sleep 600",
        ])
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let mut answer = [0; 2];
    match child.stdout.as_mut()?.read_exact(&mut answer) {
        Ok(()) => Some(child),
        Err(_) => {
            let _ = child.wait();
            None
        }
    }
}

/// Gives each connection to a server of its own. The server of macOS needs the connection itself: without
/// an address to write down it ends the session (`setaudit_addr failed`).
fn serve(server: String) -> u16 {
    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let port = listener.local_addr().unwrap().port();
    thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let mut child = Command::new("sh")
                .args(["-c", &server])
                .stdin(OwnedFd::from(stream.try_clone().unwrap()))
                .stdout(OwnedFd::from(stream))
                .stderr(Stdio::null())
                .spawn()
                .unwrap();
            thread::spawn(move || child.wait());
        }
    });
    port
}

impl Test {
    fn new() -> Self {
        // Unix socket paths are limited to about 100 bytes, so the folder has to be short.
        let root = PathBuf::from(format!("/tmp/dw-m-{}", std::process::id()));
        for part in ["bin", "ssh", "here", "far"] {
            fs::create_dir_all(root.join(part)).unwrap();
        }
        let root = root.canonicalize().unwrap();
        let (bin, ssh, far) = (root.join("bin"), root.join("ssh"), root.join("far"));
        for key in ["host", "user"] {
            run(Command::new("ssh-keygen")
                .args(["-q", "-t", "ed25519", "-N", "", "-f"])
                .arg(ssh.join(key)));
        }
        let path = std::env::var("PATH").unwrap();
        fs::write(
            ssh.join("sshd"),
            format!(
                "HostKey {ssh}/host\nAuthorizedKeysFile {ssh}/allowed\nStrictModes no\nUsePAM no\n\
                 PermitRootLogin yes\nPasswordAuthentication no\nKbdInteractiveAuthentication no\n\
                 PidFile none\nLogLevel DEBUG\nSetEnv HOME={far} SHELL=/bin/bash\n",
                ssh = ssh.display(),
                far = far.display(),
            ),
        )
        .unwrap();
        // Made here, so that it can be read also when the server runs as root.
        fs::write(ssh.join("log"), "").unwrap();
        let network = network();
        let sudo = || Command::new("sudo").args(["-n", "true"]).output();
        let enter = match &network {
            Some(child) => format!("nsenter -n -t {}", child.id()),
            None if sudo().is_ok_and(|it| it.status.success()) => "sudo -n".into(),
            None => "env".into(),
        };
        let port = serve(format!(
            "exec {enter} /usr/sbin/sshd -i -f {ssh}/sshd -E {ssh}/log",
            ssh = ssh.display()
        ));
        fs::write(
            ssh.join("config"),
            format!(
                "Host studio\n  HostName 127.0.0.1\n  Port {port}\n  HostKeyAlias studio\n  \
                 IdentityFile {ssh}/user\n  IdentitiesOnly yes\n  \
                 UserKnownHostsFile {ssh}/known\n  StrictHostKeyChecking yes\n\
                 \x20 RemoteCommand exit 9\n  ControlPersist yes\n",
                ssh = ssh.display()
            ),
        )
        .unwrap();
        // The real `ssh` with settings of its own. On one network Evoroute is already where the
        // tunnel would bring it.
        let same = if network.is_none() { "yes" } else { "" };
        program(
            &bin.join("ssh"),
            &format!(
                "#!/bin/bash\nwords=()\nwhile (($#)); do\n  \
                 if [[ -n '{same}' && $1 == -L && $2 == *:{port} ]]; then shift 2; continue; fi\n  \
                 words+=(\"$1\"); shift\ndone\nexec /usr/bin/ssh -F '{config}' \"${{words[@]}}\"\n",
                port = Space::Personal.far_port(),
                config = ssh.join("config").display()
            ),
        );
        program(&bin.join("claude"), AGENT);
        let path = format!("{}:{path}", bin.display());
        fs::write(
            far.join(".bash_profile"),
            format!("echo 'Welcome to studio'\nexport PATH='{path}'\n"),
        )
        .unwrap();
        std::env::set_var("PATH", &path);
        let here = root.join("here");
        std::env::set_var("HOME", &here);
        std::env::remove_var("XDG_CONFIG_HOME");
        Self {
            here,
            far,
            root,
            network,
        }
    }

    /// Runs lines on the other machine without the app.
    fn there(&self, script: &str) -> Command {
        let mut command = match &self.network {
            Some(network) => {
                let mut command = Command::new("nsenter");
                command.args(["-n", "-t", &network.id().to_string(), "bash"]);
                command
            }
            None => Command::new("bash"),
        };
        command.args(["-lc", script]).env("HOME", &self.far);
        command
    }

    fn view(&self) -> Value {
        serde_json::to_value(machine::view(&self.here, Space::Personal)).unwrap()
    }

    fn wait(&self, state: &str) -> Value {
        let deadline = Instant::now() + Duration::from_secs(40);
        loop {
            let view = self.view();
            if view["state"] == state {
                return view;
            }
            if Instant::now() > deadline {
                let log = fs::read_to_string(self.root.join("ssh/log")).unwrap();
                let end = log.len().saturating_sub(3000);
                panic!("not {state}: {view}\n{}", &log[end..]);
            }
            thread::sleep(Duration::from_millis(50));
        }
    }

    fn allow(&self) {
        let ssh = self.root.join("ssh");
        fs::copy(ssh.join("user.pub"), ssh.join("allowed")).unwrap();
    }
}

impl Drop for Test {
    fn drop(&mut self) {
        machine::leave(&self.here);
        let health = format!(
            "curl -s http://127.0.0.1:{}/api/health",
            Space::Personal.far_port()
        );
        if let Ok(output) = self.there(&health).output() {
            let text = String::from_utf8_lossy(&output.stdout).into_owned();
            let health: Value =
                serde_json::from_str(text.lines().last().unwrap_or_default()).unwrap_or_default();
            if let Some(pid) = health["pid"].as_u64() {
                let _ = Command::new("kill").arg(pid.to_string()).status();
            }
        }
        let _ = Command::new("tmux")
            .args(["-L", "evoroute", "kill-server"])
            .env("TMUX_TMPDIR", self.far.join("Deskweave/far/personal/run"))
            .output();
        let _ = Command::new("herdr")
            .args(["--session", SESSION, "server", "stop"])
            .env("HOME", &self.far)
            .output();
        if let Some(network) = &mut self.network {
            let _ = network.kill();
            let _ = network.wait();
        }
        let _ = fs::remove_dir_all(&self.root);
    }
}

fn type_in(herdr: &Herdr, pane: &str, text: &str) {
    let (sender, lines) = channel();
    let mut viewer = herdr
        .control(pane, 80, 24, move |line| drop(sender.send(line)))
        .unwrap();
    lines.recv_timeout(Duration::from_secs(10)).unwrap();
    let text = text.to_string();
    viewer.send(&TerminalCommand::Input { text }).unwrap();
    // What is typed goes through SSH after this returns.
    thread::sleep(Duration::from_millis(500));
}

fn read_until(herdr: &Herdr, pane: &str, wanted: &str) {
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        let text = herdr.history(pane, 200).unwrap();
        if text.contains(wanted) {
            return;
        }
        assert!(Instant::now() < deadline, "no {wanted:?}: {text}");
        thread::sleep(Duration::from_millis(100));
    }
}

fn workflow() -> Workflow {
    Workflow {
        id: "t1r1".into(),
        given: Default::default(),
        files: Default::default(),
        name: "멀리".into(),
        nodes: vec![Node {
            id: "a".into(),
            name: "만들기".into(),
            prompt: "만들기".into(),
            mode: Mode::Change,
            worker: Worker::Choice(Choice {
                agent: Agent::Claude,
                model: String::new(),
                effort: String::new(),
            }),
            after: vec![],
            check: String::new(),
            tidy: false,
            review: false,
            bot: None,
            x: 0.0,
            y: 0.0,
        }],
    }
}

fn delegated_work_runs_there(test: &Test) {
    let repo = test.far.join("repo");
    let make = "git init -q ~/repo && cd ~/repo && echo a > a.txt && git add . && \
                git -c user.name=t -c user.email=t@localhost commit -qm a";
    run(&mut test.there(make));
    let engine = Engine {
        home: test.here.clone(),
        space: Space::Personal,
    };
    engine.reach().unwrap();
    assert_eq!(engine.save(&workflow()).unwrap(), None);
    let run = engine.start("t1r1", &repo, "만들어 줘").unwrap();
    let deadline = Instant::now() + Duration::from_secs(60);
    let ended = loop {
        match engine.look(&run).unwrap().state {
            RunState::Ended(ended) => break ended,
            state => assert!(Instant::now() < deadline, "{state:?}"),
        }
        thread::sleep(Duration::from_millis(200));
    };
    assert!(ended.succeeded, "{ended:?}");
    let copy = PathBuf::from(ended.workspace.unwrap());
    let ours = SpaceDirs::new(&test.here, Space::Personal);
    assert!(copy.starts_with(&ours.copies), "{}", copy.display());
    assert_eq!(fs::read_to_string(copy.join("made.txt")).unwrap(), "far\n");
}

#[test]
fn a_machine_stays_connected_and_its_work_goes_on() {
    std::env::set_var(EVOROUTE_PORTS, FIRST_PORT.to_string());
    let test = Test::new();
    let (here, space) = (&test.here, Space::Personal);
    let mut wanted = Machine {
        host: "studio".into(),
        work: true,
        ports: vec![DEV_PORT],
    };
    wanted.save(here, space).unwrap();
    machine::watch(here);

    // Each thing that the user has to do first is said in words.
    let problem = |view: &Value| view["problem"].as_str().unwrap().to_string();
    let view = test.wait("lost");
    assert!(problem(&view).contains("지문"), "{view}");
    assert!(Herdr::far(here, space, &wanted).is_err());
    let host_key = fs::read_to_string(test.root.join("ssh/host.pub")).unwrap();
    fs::write(test.root.join("ssh/known"), format!("studio {host_key}")).unwrap();
    let deadline = Instant::now() + Duration::from_secs(20);
    while !problem(&test.wait("lost")).contains("ssh-copy-id") {
        assert!(Instant::now() < deadline, "{}", test.view());
        thread::sleep(Duration::from_millis(100));
    }
    test.allow();

    let view = test.wait("connected");
    assert_eq!(view["herdr"], true, "{view}");
    let socket = SpaceDirs::new(here, space).engine.join("ssh");
    assert!(socket.exists());

    // Its terminals.
    let (herdr, pane) = Herdr::of(here, space, "studio/").unwrap();
    assert_eq!(pane, "");
    herdr.ensure_server().unwrap();
    let pane = herdr.create_pane().unwrap();
    let name = herdr.name(&pane);
    assert_eq!(name, format!("studio/{pane}"));
    assert_eq!(Herdr::of(here, space, &name).unwrap().1, pane);
    assert!(Herdr::of(here, space, &format!("lab/{pane}")).is_err());
    type_in(&herdr, &pane, "echo \"[$HOME]\" 'it'\\''s'; sleep 300\r");
    read_until(&herdr, &pane, &format!("[{}] it's", test.far.display()));
    assert_eq!(herdr.running(&pane).unwrap().as_deref(), Some("sleep"));
    assert_eq!(far_terminals(here, space).unwrap(), []);

    // A server that listens there answers here. On one network it must not take the port here too.
    if test.network.is_some() {
        let serve = format!(
            "exec node -e 'require(\"http\").createServer((q, a) => a.end(\"dev\")).listen({DEV_PORT}, \"127.0.0.1\")'"
        );
        let mut server = test.there(&serve).stdout(Stdio::null()).spawn().unwrap();
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            let mut stream = TcpStream::connect(("127.0.0.1", DEV_PORT)).unwrap();
            let _ = stream.write_all(b"GET / HTTP/1.0\r\n\r\n");
            let mut answer = String::new();
            let _ = stream.read_to_string(&mut answer);
            if answer.ends_with("dev") {
                break;
            }
            assert!(Instant::now() < deadline, "{answer}");
            thread::sleep(Duration::from_millis(100));
        }
        server.kill().unwrap();
        server.wait().unwrap();
    }

    delegated_work_runs_there(&test);

    // The connection breaks: the app makes a new one, and everything there went on.
    let config = test.root.join("ssh/config");
    run(Command::new("/usr/bin/ssh")
        .arg("-F")
        .arg(&config)
        .args(["-O", "exit", "-S"])
        .arg(&socket)
        .arg("studio"));
    let view = test.wait("lost");
    assert!(problem(&view).contains("끊겼습니다"), "{view}");
    assert!(matches!(
        Evoroute::new(here, space).unwrap().status(),
        Status::Stopped { .. }
    ));
    test.wait("connected");
    let herdr = Herdr::far(here, space, &wanted).unwrap();
    assert_eq!(herdr.running(&pane).unwrap().as_deref(), Some("sleep"));
    let evoroute = Evoroute::new(here, space).unwrap();
    assert!(matches!(evoroute.status(), Status::Running { .. }));
    evoroute.stop().unwrap();
    assert!(matches!(evoroute.status(), Status::Stopped { .. }));

    // A port that is taken here is said, and does not stop the rest.
    wanted.work = false;
    wanted.ports = vec![DEV_PORT + 1];
    let _taken = TcpListener::bind(("127.0.0.1", DEV_PORT + 1)).unwrap();
    wanted.save(here, space).unwrap();
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        let view = test.wait("connected");
        let warnings = view["warnings"].to_string();
        if warnings.contains(&(DEV_PORT + 1).to_string()) {
            break;
        }
        assert!(Instant::now() < deadline, "{view}");
        thread::sleep(Duration::from_millis(100));
    }

    Machine::forget(here, space).unwrap();
    test.wait("off");
    assert!(!socket.exists());
}
