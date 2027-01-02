//! An Evoroute on "another machine": a second home folder that is reached through a stand-in for
//! `ssh`, which runs its command there.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::thread;
use std::time::{Duration, Instant};

use deskweave_lib::core::ports::{RunState, Runs};
use deskweave_lib::evoroute::runs::Engine;
use deskweave_lib::evoroute::{Agent, Evoroute, Mode, Status};
use deskweave_lib::space::{Space, SpaceDirs, EVOROUTE_PORTS};
use deskweave_lib::workflows::{Choice, Node, Worker, Workflow};
use serde_json::{json, Value};

const PORT: &str = "17841";
const AGENT: &str = r###"#!/usr/bin/env node
const { execSync } = require("node:child_process");
require("node:fs").readFileSync(0, "utf8");
execSync("echo far > made.txt");
console.log(JSON.stringify({ type: "result", subtype: "success", result: "만들었습니다" }));
"###;

struct Homes(PathBuf);

impl Homes {
    fn new() -> Self {
        let path = PathBuf::from(format!("/tmp/dw-f-{}", std::process::id()));
        for part in ["bin", "here", "far"] {
            fs::create_dir_all(path.join(part)).unwrap();
        }
        Self(path.canonicalize().unwrap())
    }

    fn program(&self, name: &str, content: &str) {
        let file = self.0.join("bin").join(name);
        fs::write(&file, content).unwrap();
        fs::set_permissions(&file, fs::Permissions::from_mode(0o755)).unwrap();
    }
}

impl Drop for Homes {
    fn drop(&mut self) {
        let url = format!("http://127.0.0.1:{PORT}/api/health");
        if let Ok(output) = Command::new("curl").args(["-s", &url]).output() {
            let health: Value = serde_json::from_slice(&output.stdout).unwrap_or_default();
            if let Some(pid) = health["pid"].as_u64() {
                let _ = Command::new("kill").arg(pid.to_string()).status();
            }
        }
        let dirs = SpaceDirs::new(&self.0.join("far"), Space::Personal);
        let _ = Command::new("tmux")
            .args(["-L", "evoroute", "kill-server"])
            .env("TMUX_TMPDIR", dirs.engine_run)
            .output();
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn git(folder: &Path, args: &[&str]) {
    let output = Command::new("git")
        .args(["-c", "user.name=t", "-c", "user.email=t@localhost"])
        .args(args)
        .current_dir(folder)
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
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

#[test]
fn work_runs_on_another_machine_and_its_result_comes_back() {
    let homes = Homes::new();
    let (here, far) = (homes.0.join("here"), homes.0.join("far"));
    let theirs = SpaceDirs::new(&far, Space::Personal);
    let bin = homes.0.join("bin");
    let path = format!("{}:{}", bin.display(), std::env::var("PATH").unwrap());
    fs::write(
        far.join(".bash_profile"),
        format!(
            "export PATH='{path}' EVOROUTE_HOME='{}'\n",
            theirs.evoroute.display()
        ),
    )
    .unwrap();
    homes.program("claude", AGENT);
    // Drops the options and the host, and runs the last argument on the other machine.
    homes.program(
        "ssh",
        &format!(
            "#!/bin/bash\necho \"$*\" >> '{log}'\nexport HOME='{far}' SHELL=/bin/bash\ncd\neval \"${{@: -1}}\"\n",
            log = homes.0.join("ssh.log").display(),
            far = far.display()
        ),
    );
    std::env::set_var(EVOROUTE_PORTS, PORT);
    std::env::set_var("SHELL", "/bin/bash");
    std::env::set_var("PATH", &path);
    std::env::set_var("HOME", &far);
    std::env::remove_var("XDG_CONFIG_HOME");

    let started = Evoroute::new(&far, Space::Personal).unwrap().start();
    assert!(matches!(started.unwrap(), Status::Running { .. }));
    std::env::set_var("HOME", &here);
    let repo = theirs.root.join("repo");
    fs::create_dir(&repo).unwrap();
    git(&repo, &["init", "-q"]);
    fs::write(repo.join("a.txt"), "a\n").unwrap();
    git(&repo, &["add", "."]);
    git(&repo, &["commit", "-qm", "a"]);

    let engines = here.join("Deskweave/engines.json");
    fs::create_dir_all(engines.parent().unwrap()).unwrap();
    let write = |ssh: Option<&str>| {
        let mut entry = json!({
            "address": format!("http://127.0.0.1:{PORT}"),
            "token_file": theirs.evoroute.join(".token"),
        });
        if let Some(host) = ssh {
            entry["ssh"] = json!(host);
        }
        fs::write(&engines, json!({ "personal": entry }).to_string()).unwrap();
    };
    let engine = Engine {
        home: here.clone(),
        space: Space::Personal,
    };

    write(None);
    let problem = engine.save(&workflow()).unwrap().unwrap();
    assert!(problem.contains("ssh"), "{problem}");
    write(Some("-oProxyCommand=x"));
    assert!(engine.reach().is_err());

    write(Some("studio"));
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
    let ours = SpaceDirs::new(&here, Space::Personal);
    assert!(copy.starts_with(&ours.copies), "{}", copy.display());
    assert_eq!(fs::read_to_string(copy.join("made.txt")).unwrap(), "far\n");
    let log = fs::read_to_string(homes.0.join("ssh.log")).unwrap();
    assert!(
        log.contains("BatchMode=yes") && log.contains("studio"),
        "{log}"
    );
}
