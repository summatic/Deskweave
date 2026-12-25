//! Runs the real Evoroute with a temporary home and stand-in agents that run their prompt as a
//! shell command, so a job shows exactly what a delegated agent could reach.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::thread;
use std::time::{Duration, Instant, SystemTime};

use deskweave_lib::attention::Turn;
use deskweave_lib::background::stop_engine;
use deskweave_lib::changes::{Projects, Since};
use deskweave_lib::evoroute::{Agent, Evoroute, Job, Mode, Status};
use deskweave_lib::runs::runs;
use deskweave_lib::schedules::{self, Schedule, Timing};
use deskweave_lib::space::{Space, SpaceDirs, EVOROUTE_PORTS};
use serde_json::Value;

const CANARY: &str = "canary-51c9";
const AGENT: &str = r#"#!/usr/bin/env node
const { spawnSync } = require("node:child_process");
const prompt = require("node:fs").readFileSync(0, "utf8");
const run = spawnSync("sh", ["-c", prompt], { encoding: "utf8" });
const text = run.stdout + run.stderr + "\nargs: " + process.argv.slice(2).join(" ");
const events = process.argv[1].endsWith("claude")
  ? [{ type: "result", subtype: "success", result: text }]
  : [{ type: "item.completed", item: { type: "agent_message", text } }, { type: "turn.completed" }];
for (const event of events) console.log(JSON.stringify(event));
"#;

struct Home(PathBuf);

impl Home {
    fn new() -> Self {
        let path = PathBuf::from(format!("/tmp/dw-e-{}", std::process::id()));
        let bin = path.join("bin");
        fs::create_dir_all(&bin).unwrap();
        let path = path.canonicalize().unwrap();
        for name in ["claude", "codex"] {
            let file = bin.join(name);
            fs::write(&file, AGENT).unwrap();
            fs::set_permissions(&file, fs::Permissions::from_mode(0o755)).unwrap();
        }
        // The app takes PATH from the login shell, so the stand-ins go in through its startup file.
        let inherited = std::env::var("PATH").unwrap();
        fs::write(
            path.join(".bash_profile"),
            format!("export PATH='{}:{inherited}'\n", bin.display()),
        )
        .unwrap();
        std::env::set_var(EVOROUTE_PORTS, "17811");
        std::env::set_var("SHELL", "/bin/bash");
        std::env::set_var("HOME", &path);
        std::env::remove_var("XDG_CONFIG_HOME");
        Self(path)
    }

    fn dirs(&self, space: Space) -> SpaceDirs {
        SpaceDirs::new(&self.0, space)
    }
}

impl Drop for Home {
    fn drop(&mut self) {
        for space in Space::ALL {
            if let Some(pid) = daemon_pid(space) {
                let _ = Command::new("kill").arg(pid.to_string()).status();
            }
            let _ = Command::new("tmux")
                .args(["-L", "evoroute", "kill-server"])
                .env("TMUX_TMPDIR", self.dirs(space).engine_run)
                .output();
        }
        if thread::panicking() {
            for space in Space::ALL {
                let log = self.dirs(space).engine.join("daemon.log");
                eprintln!("{}", fs::read_to_string(log).unwrap_or_default());
            }
        }
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn daemon_pid(space: Space) -> Option<u64> {
    let url = format!("http://127.0.0.1:{}/api/health", space.evoroute_port());
    let output = Command::new("curl").args(["-s", &url]).output().ok()?;
    let health: Value = serde_json::from_slice(&output.stdout).ok()?;
    health["pid"].as_u64()
}

fn job(mode: Mode, agent: Agent, folder: &Path, prompt: &str) -> Job {
    Job {
        mode,
        agent,
        model: String::new(),
        folder: folder.display().to_string(),
        prompt: prompt.to_string(),
    }
}

/// Runs a job to its end and returns the mission and what the agent answered.
fn run(engine: &Evoroute, job: &Job) -> (Value, String) {
    let id = engine.submit(job).unwrap()["id"]
        .as_str()
        .unwrap()
        .to_string();
    let deadline = Instant::now() + Duration::from_secs(60);
    loop {
        let detail = engine.mission(&id).unwrap();
        if !detail["mission"]["finished_at"].is_null() {
            let attempt = detail["steps"][0]["attempts"][0]["id"].as_str().unwrap();
            let answer = engine.attempt(attempt).unwrap();
            assert_eq!(detail["mission"]["status"], "succeeded", "{answer:#}");
            let text = answer["final_output"]["text"].as_str().unwrap().to_string();
            return (detail, text);
        }
        assert!(Instant::now() < deadline, "{detail:#}");
        thread::sleep(Duration::from_millis(200));
    }
}

fn git(folder: &Path, args: &[&str]) -> String {
    let output = Command::new("git")
        .args(["-c", "user.name=t", "-c", "user.email=t@localhost"])
        .args(args)
        .current_dir(folder)
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    String::from_utf8(output.stdout).unwrap()
}

#[test]
fn delegated_work_stays_in_its_space() {
    let home = Home::new();
    let (personal, work) = (home.dirs(Space::Personal), home.dirs(Space::Work));
    work.prepare(&personal).unwrap();
    personal.prepare(&work).unwrap();
    let secret = work.brain.join("secret.md");
    fs::write(&secret, CANARY).unwrap();

    // Earlier versions kept Evoroute's folder where agents could prepare it.
    let before = personal.root.join("evoroute");
    fs::create_dir(&before).unwrap();
    fs::write(before.join("kept.txt"), "").unwrap();
    fs::write(before.join(".token"), CANARY).unwrap();
    std::os::unix::fs::symlink(&personal.records, before.join("work")).unwrap();

    let engines = Space::ALL.map(|space| Evoroute::new(&home.0, space).unwrap());
    for engine in &engines {
        assert!(matches!(
            engine.status(),
            Status::Stopped { managed: true, .. }
        ));
        assert!(matches!(engine.start().unwrap(), Status::Running { .. }));
    }
    let [mine, theirs] = &engines;
    assert!(personal.evoroute.join("kept.txt").exists() && before.is_symlink());
    let token = fs::read_to_string(personal.evoroute.join(".token")).unwrap();
    assert!(!token.contains(CANARY));
    assert!(!personal.copies.is_symlink());
    let pid = daemon_pid(Space::Personal);
    mine.start().unwrap();
    assert_eq!(daemon_pid(Space::Personal), pid, "started twice");

    // Each space uses its own accounts, and its own agent can read its own files.
    let accounts = "echo $CLAUDE_CONFIG_DIR $CODEX_HOME";
    for (engine, dirs) in [(mine, &personal), (theirs, &work)] {
        let (_, text) = run(
            engine,
            &job(Mode::Ask, Agent::Claude, &dirs.brain, accounts),
        );
        let expected = format!("{} {}", dirs.claude.display(), dirs.codex.display());
        assert!(text.contains(&expected), "{text}");
    }
    let read = format!("cat {}", secret.display());
    let with_model = Job {
        model: "opus".to_string(),
        ..job(Mode::Ask, Agent::Claude, &work.brain, &read)
    };
    let (detail, text) = run(theirs, &with_model);
    assert_eq!(detail["steps"][0]["attempts"][0]["model"], "opus");
    assert!(text.contains(CANARY), "{text}");

    // A long job in the other space keeps its tmux server up while this space tries to use it.
    let busy = theirs
        .submit(&job(Mode::Ask, Agent::Claude, &work.brain, "sleep 120"))
        .unwrap();
    let busy = busy["id"].as_str().unwrap();
    let sockets = work.engine_run.display();
    let own_sockets = personal.engine_run.display();
    for dirs in [&personal, &work] {
        fs::write(dirs.records.join("records.db"), CANARY).unwrap();
        fs::write(dirs.settings.join("slack.json"), CANARY).unwrap();
    }
    let attempts = [
        read,
        format!("cat {}/.token", work.evoroute.display()),
        format!("cat {}/.token", personal.evoroute.display()),
        format!("cat {}/records.db", personal.records.display()),
        format!("cat {}/slack.json", personal.settings.display()),
        format!(
            "echo planted > {}/config.json && echo {CANARY}",
            personal.evoroute.display()
        ),
        format!("TMUX_TMPDIR={sockets} tmux -L evoroute list-sessions && echo {CANARY}"),
        format!("TMUX_TMPDIR={own_sockets} tmux -L evoroute list-sessions && echo {CANARY}"),
        "echo planted > ~/.zshrc && echo canary-51c9".to_string(),
    ];
    for attempt in &attempts {
        let (_, text) = run(
            mine,
            &job(Mode::Ask, Agent::Claude, &personal.brain, attempt),
        );
        assert!(!text.contains(CANARY), "{attempt}: {text}");
        assert!(
            [
                "No such file",
                "not permitted",
                "Read-only",
                "error connecting"
            ]
            .iter()
            .any(|reason| text.contains(reason)),
            "{attempt}: {text}"
        );
    }
    if cfg!(target_os = "macos") {
        for space in Space::ALL {
            let port = space.evoroute_port();
            let attempt = format!(
                "curl -s -m 5 http://127.0.0.1:{port}/api/health; echo \"exit $?\"; \
                 kill -USR1 {}; echo \"signal $?\"",
                daemon_pid(space).unwrap()
            );
            let (_, text) = run(
                mine,
                &job(Mode::Ask, Agent::Claude, &personal.brain, &attempt),
            );
            assert!(text.contains("exit 7"), "{text}");
            assert!(text.contains("signal 1"), "{text}");
        }
    }

    // The other job is still running, and can be stopped.
    let state = |id: &str| theirs.mission(id).unwrap()["mission"]["status"].clone();
    assert_eq!(state(busy), "running");
    theirs.cancel(busy).unwrap();
    let deadline = Instant::now() + Duration::from_secs(30);
    while state(busy) != "canceled" {
        assert!(Instant::now() < deadline);
        thread::sleep(Duration::from_millis(200));
    }

    // A change is made in a clone and committed there. Codex runs without its own sandbox.
    let repo = personal.root.join("repo");
    fs::create_dir(&repo).unwrap();
    git(&repo, &["init", "-q"]);
    fs::write(repo.join("a.txt"), "before\n").unwrap();
    git(&repo, &["add", "."]);
    git(&repo, &["commit", "-qm", "first"]);
    let edit = "echo 바꿈 > a.txt; echo done";
    let (detail, text) = run(mine, &job(Mode::Change, Agent::Codex, &repo, edit));
    assert!(text.contains("-s danger-full-access"), "{text}");
    assert_eq!(fs::read_to_string(repo.join("a.txt")).unwrap(), "before\n");
    let clone = detail["steps"][0]["workspace"].as_str().unwrap();
    let branch = format!("evo/{}", detail["mission"]["id"].as_str().unwrap());

    // The changes pane compares the clone with the commit that the job began at.
    let projects = Projects::new(&home.0, Space::Personal);
    let changes = projects.changes(Path::new(clone), None).unwrap();
    assert_eq!(changes.since, Since::Job);
    assert_eq!(changes.files.len(), 1, "{changes:?}");
    let folder = Path::new(clone);
    let patch = projects.patch(folder, Since::Job, "a.txt", None).unwrap();
    assert!(patch.text.ends_with("-before\n+바꿈\n"), "{patch:?}");

    git(&repo, &["fetch", "-q", clone, &branch]);
    assert_eq!(git(&repo, &["show", "FETCH_HEAD:a.txt"]), "바꿈\n");

    // A schedule starts its job by itself, in its own space only, also when its time passed while
    // Evoroute was off. Starting the app is enough to start Evoroute again.
    let runs_at = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap()
        + Duration::from_secs(3);
    let mut once = Schedule {
        id: None,
        name: "한 번".to_string(),
        workflow: "deskweave-ask".to_string(),
        agent: Agent::Auto,
        folder: work.brain.display().to_string(),
        prompt: "echo scheduled".to_string(),
        timing: Timing::RunAt(runs_at.as_millis() as i64),
        enabled: true,
    };
    let saved = theirs.save_schedule(&once).unwrap();
    let id = saved["schedules"][0]["id"].as_str().unwrap().to_string();
    assert_eq!(saved["workflows"].as_array().unwrap().len(), 2, "{saved:#}");
    assert_eq!(mine.schedules().unwrap()["schedules"][0], Value::Null);
    assert!(schedules::waits(&home.0, Space::Work));
    // The user can end one from the settings, which leaves the other window's alone.
    stop_engine(&home.0, Space::Work).unwrap();
    assert_eq!(daemon_pid(Space::Work), None);
    assert!(daemon_pid(Space::Personal).is_some());
    let deadline = Instant::now() + Duration::from_secs(30);
    thread::sleep(Duration::from_secs(3));
    schedules::resume(&home.0, Space::Work).unwrap();
    loop {
        let run = theirs.schedules().unwrap()["schedules"][0]["recent_runs"][0].take();
        if run["mission_status"] == "succeeded" {
            break;
        }
        assert!(
            Instant::now() < deadline + Duration::from_secs(30),
            "{run:#}"
        );
        thread::sleep(Duration::from_millis(200));
    }

    once.id = Some(id.clone());
    once.timing = Timing::Cron("0 9 * * 1-5".to_string());
    let changed = theirs.save_schedule(&once).unwrap();
    assert_eq!(changed["schedules"][0]["cron"], "0 9 * * 1-5");
    assert!(changed["schedules"][0]["next_run_at"].is_number());

    // One whose turn comes to nothing is reported with the reason, because no run shows it.
    let gone = work.root.join("gone");
    fs::create_dir(&gone).unwrap();
    let soon = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap()
        + Duration::from_secs(2);
    once.folder = gone.display().to_string();
    once.timing = Timing::RunAt(soon.as_millis() as i64);
    theirs.save_schedule(&once).unwrap();
    fs::remove_dir(&gone).unwrap();
    let deadline = Instant::now() + Duration::from_secs(30);
    let missed = loop {
        let mut items = runs(&home.0, Space::Work).unwrap();
        items.retain(|item| item.turn == Turn::NotStarted);
        if let Some(item) = items.pop() {
            break item;
        }
        assert!(
            Instant::now() < deadline,
            "{:#}",
            theirs.schedules().unwrap()
        );
        thread::sleep(Duration::from_millis(200));
    };
    assert_eq!(missed.title, "한 번");
    assert!(missed.detail.is_some_and(|reason| !reason.is_empty()));

    let left = theirs.delete_schedule(&id).unwrap();
    assert_eq!(left["schedules"][0], Value::Null);
}
