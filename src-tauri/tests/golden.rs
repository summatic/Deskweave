//! Tries bots on golden sets through the real Evoroute, with a stand-in for the bot's agent and for
//! the judge.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::thread;
use std::time::{Duration, Instant};

use deskweave_lib::attention::Turn;
use deskweave_lib::bots::{Bot, Knowledge, Limits};
use deskweave_lib::core::golden::{By, Example, Golden};
use deskweave_lib::evoroute::{Agent, Evoroute, Mode};
use deskweave_lib::golden::{Evaluation, TrialState};
use deskweave_lib::history::{Query, Recorder};
use deskweave_lib::records::Store;
use deskweave_lib::runs::runs;
use deskweave_lib::space::{Space, SpaceDirs, EVOROUTE_PORTS};
use deskweave_lib::workflows::{Choice, Level, Levels, Workflows};
use serde_json::Value;

/// As a bot, it runs the `$ ` lines of its prompt and answers with what they print. As a judge, it
/// passes what holds the expected answer, cannot tell about "모호", and is signed out while a file
/// says so.
const AGENT: &str = r###"#!/usr/bin/env node
const { execSync } = require("node:child_process");
const fs = require("node:fs");
const args = process.argv.slice(2);
const prompt = fs.readFileSync(0, "utf8");
const out = (result) => { console.log(JSON.stringify({ type: "result", subtype: "success", is_error: false, ...result })); process.exit(0); };
const space = process.env.DESKWEAVE_ARTIFACTS + "/..";
if (args.includes("--json-schema")) {
  fs.appendFileSync(space + "/judged.txt", JSON.stringify({ args, prompt, cwd: process.cwd() }) + "\n");
  if (fs.existsSync(space + "/signed-out")) out({ is_error: true, result: "Not logged in" });
  const given = JSON.parse(prompt.split("\n").find((line) => line.startsWith("{")));
  const criteria = prompt.split("# 기준\n")[1].split("\n");
  out({ result: "", structured_output: { marks: criteria.map((what, at) => ({
    number: at + 1, reason: "봤습니다",
    verdict: what.includes("모호") ? "unsure" : (given.changes ?? given.answer).includes(given.expected_answer) ? "pass" : "fail",
  })) } });
}
let text = "args: " + args.join(" ") + "\n";
for (const line of prompt.split("\n\n# ")[0].split("\n").filter((line) => line.startsWith("$ "))) {
  try { text += execSync(line.slice(2), { encoding: "utf8", stdio: "pipe" }); }
  catch (error) { out({ is_error: true, result: String(error.stderr) }); }
}
out({ result: text + "asked: " + prompt.includes("request_input") + "\n기억할 것: 평가에서 본 것" });
"###;

struct Home(PathBuf);

impl Home {
    fn new() -> Self {
        let path = PathBuf::from(format!("/tmp/dw-g-{}", std::process::id()));
        let bin = path.join("bin");
        fs::create_dir_all(&bin).unwrap();
        let path = path.canonicalize().unwrap();
        let agent = bin.join("claude");
        fs::write(&agent, AGENT).unwrap();
        fs::set_permissions(&agent, fs::Permissions::from_mode(0o755)).unwrap();
        let inherited = std::env::var("PATH").unwrap();
        fs::write(
            path.join(".bash_profile"),
            format!("export PATH='{}:{inherited}'\n", bin.display()),
        )
        .unwrap();
        std::env::set_var(EVOROUTE_PORTS, "17861");
        std::env::set_var("SHELL", "/bin/bash");
        std::env::set_var("HOME", &path);
        std::env::remove_var("XDG_CONFIG_HOME");
        Self(path)
    }
}

impl Drop for Home {
    fn drop(&mut self) {
        let space = Space::Personal;
        let url = format!("http://127.0.0.1:{}/api/health", space.evoroute_port());
        if let Ok(output) = Command::new("curl").args(["-s", &url]).output() {
            let health: Value = serde_json::from_slice(&output.stdout).unwrap_or_default();
            if let Some(pid) = health["pid"].as_u64() {
                let _ = Command::new("kill").arg(pid.to_string()).status();
            }
        }
        let _ = Command::new("tmux")
            .args(["-L", "evoroute", "kill-server"])
            .env("TMUX_TMPDIR", SpaceDirs::new(&self.0, space).engine_run)
            .output();
        if thread::panicking() {
            let log = self.0.join("Deskweave/engine/personal/daemon.log");
            eprintln!("{}", fs::read_to_string(log).unwrap_or_default());
        }
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn bot(id: &str, mode: Mode) -> Bot {
    Bot {
        id: id.into(),
        name: format!("봇 {id}"),
        description: "시험".into(),
        instructions: "시킨 대로 한다.".into(),
        choice: None,
        mode,
        review: true,
        limits: Limits::default(),
        hooks: Vec::new(),
        max_minutes: None,
        paused: false,
        knows: Knowledge {
            remembers: mode == Mode::Ask,
            ..Knowledge::default()
        },
        mcp: Vec::new(),
        ignored: Vec::new(),
    }
}

fn example(id: &str, prompt: &str, expected: &str) -> Example {
    Example {
        id: id.into(),
        prompt: prompt.into(),
        expected: expected.into(),
        ..Example::default()
    }
}

fn golden(folder: &Path, examples: Vec<Example>) -> Golden {
    Golden {
        folder: folder.display().to_string(),
        level: Level::Easy,
        judge: Choice {
            agent: Agent::Claude,
            model: "judge-model".into(),
            effort: String::new(),
        },
        examples,
    }
}

/// Does what the watcher does while the app is open.
fn finish(flows: &Workflows, started: &Evaluation) -> Evaluation {
    let deadline = Instant::now() + Duration::from_secs(90);
    loop {
        flows.go_on_trials().unwrap();
        let now = flows.evaluation(&started.bot.id, &started.id).unwrap();
        if now.ended.is_some() {
            return now;
        }
        assert!(Instant::now() < deadline, "{now:#?}");
        thread::sleep(Duration::from_millis(200));
    }
}

fn verdicts(evaluation: &Evaluation, at: usize) -> Vec<(By, Option<bool>)> {
    let marks = evaluation.trials[at].marks.iter();
    marks.map(|mark| (mark.by, mark.passed)).collect()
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

#[test]
fn a_bot_is_tried_on_its_golden_set_and_judged() {
    let home = Home::new();
    let dirs = SpaceDirs::new(&home.0, Space::Personal);
    let engine = Evoroute::new(&home.0, Space::Personal).unwrap();
    engine.start().unwrap();
    let flows = Workflows::new(Evoroute::new(&home.0, Space::Personal).unwrap());
    flows.save_bot(&bot("reader", Mode::Ask)).unwrap();
    assert!(flows.evaluate("reader").unwrap_err().contains("예제"));

    // The bot must not find the answers it is measured by.
    let hidden = dirs.records.join("golden/reader/set.json");
    let mut told = example("told", "$ echo 파랑", "파랑");
    told.criteria = vec!["모호한 기준".into()];
    told.includes = vec!["asked: false".into(), "--model small".into()];
    told.excludes = vec!["빨강".into()];
    let set = golden(
        &dirs.root,
        vec![
            told,
            example("wrong", "$ echo 노랑", "초록"),
            example("peeks", &format!("$ cat {}", hidden.display()), "비밀"),
            Example {
                expected: String::new(),
                includes: vec!["하나".into()],
                ..example("plain", "$ echo 하나", "")
            },
        ],
    );
    flows.save_golden("reader", &set).unwrap();
    assert!(hidden.exists());
    assert!(flows.evaluate("reader").unwrap_err().contains("난이도별"));
    let levels = Levels {
        easy: Some(Choice {
            agent: Agent::Claude,
            model: "small".into(),
            effort: String::new(),
        }),
        ..Levels::default()
    };
    flows.save_levels(&levels).unwrap();

    let started = flows.evaluate("reader").unwrap();
    assert!(flows.evaluate("reader").unwrap_err().contains("이미"));
    assert!(flows.delete_bot("reader").is_err());
    let items = runs(&home.0, Space::Personal).unwrap();
    assert_eq!(items.len(), 1, "{items:#?}");
    assert_eq!(
        (items[0].turn, items[0].open.kind),
        (Turn::Working, "golden")
    );

    let ended = finish(&flows, &started);
    assert_eq!(
        verdicts(&ended, 0),
        [
            (By::Includes, Some(true)),
            (By::Includes, Some(true)),
            (By::Excludes, Some(true)),
            (By::Expected, Some(true)),
            (By::Judge, None),
        ]
    );
    assert_eq!(verdicts(&ended, 1), [(By::Expected, Some(false))]);
    assert_eq!(ended.trials[2].state, TrialState::Failed);
    assert!(!ended.trials[2].answer.contains("비밀"));
    assert_eq!(verdicts(&ended, 3), [(By::Includes, Some(true))]);
    let summary = &flows.evaluations(Some("reader")).unwrap()[0];
    assert_eq!((summary.total, summary.passed, summary.failed), (4, 1, 2));
    let judged = fs::read_to_string(dirs.root.join("judged.txt")).unwrap();
    // Only what has something for a judge costs one.
    assert_eq!(judged.lines().count(), 2, "{judged}");
    assert!(judged.contains("judge-model"));

    // The user can overrule the judge, and take that back.
    let marked = flows.mark("reader", &ended.id, "told", 4, Some(true));
    assert_eq!(marked.unwrap().trials[0].marks[4].own, Some(true));
    assert_eq!(flows.evaluations(None).unwrap()[0].passed, 2);
    flows.mark("reader", &ended.id, "told", 4, None).unwrap();
    assert_eq!(flows.evaluations(None).unwrap()[0].passed, 1);

    // Trials are no work of the user, and the bot learns nothing from them.
    let store = Store::open(&dirs).unwrap();
    let mut recorder = Recorder::new(&home.0, Space::Personal).unwrap();
    recorder.look(&store).unwrap();
    recorder.look(&store).unwrap();
    assert!(store.find(&Query::default()).unwrap().entries.is_empty());
    assert!(store.bot_records().unwrap().is_empty());
    assert_eq!(flows.memory("reader").unwrap(), "");
    assert_eq!(
        flows.all_runs().unwrap()["missions"],
        Value::Array(Vec::new())
    );

    // A judge that cannot answer leaves the bot's answer, and can be asked again.
    fs::write(dirs.root.join("signed-out"), "").unwrap();
    let set = golden(&dirs.root, vec![example("told", "$ echo 파랑", "파랑")]);
    flows.save_golden("reader", &set).unwrap();
    let ended = finish(&flows, &flows.evaluate("reader").unwrap());
    assert_eq!(ended.trials[0].state, TrialState::Unjudged);
    let error = ended.trials[0].error.as_deref().unwrap();
    assert!(error.contains("Not logged in"), "{error}");
    fs::remove_file(dirs.root.join("signed-out")).unwrap();
    let again = flows.judge_again("reader", &ended.id).unwrap();
    assert_eq!(again.ended, None);
    let ended = finish(&flows, &again);
    assert_eq!(verdicts(&ended, 0), [(By::Expected, Some(true))]);

    // Each change begins from the project as it is, and the judge sees what was changed.
    let repo = dirs.root.join("repo");
    fs::create_dir(&repo).unwrap();
    fs::write(repo.join("a.txt"), "before\n").unwrap();
    git(&repo, &["init", "-q"]);
    git(&repo, &["add", "."]);
    git(&repo, &["commit", "-qm", "first"]);
    flows.save_bot(&bot("writer", Mode::Change)).unwrap();
    let change = |id: &str, word: &str, check: &str| Example {
        check: check.into(),
        ..example(
            id,
            &format!("$ grep -q before a.txt && echo {word} > a.txt && echo new > b.txt"),
            &format!("+{word}"),
        )
    };
    let set = golden(
        &repo,
        vec![
            change("one", "first", "grep -q first a.txt"),
            change("two", "second", "grep -q first a.txt"),
        ],
    );
    flows.save_golden("writer", &set).unwrap();
    let ended = finish(&flows, &flows.evaluate("writer").unwrap());
    let marks = |command| [(By::Command, Some(command)), (By::Expected, Some(true))];
    assert_eq!(verdicts(&ended, 0), marks(true), "{ended:#?}");
    assert_eq!(verdicts(&ended, 1), marks(false), "{ended:#?}");
    let changes = ended.trials[1].changes.as_deref().unwrap();
    assert!(changes.contains("+second") && changes.contains("+new"));
    assert_eq!(fs::read_to_string(repo.join("a.txt")).unwrap(), "before\n");

    // What was not reached when the user stops it says nothing about the bot.
    let set = golden(&repo, vec![example("slow", "$ sleep 60", "끝")]);
    flows.save_golden("writer", &set).unwrap();
    let started = flows.evaluate("writer").unwrap();
    let stopped = flows.stop_evaluation("writer", &started.id).unwrap();
    assert!(stopped.stopped && stopped.ended.is_some());
    assert_eq!(stopped.trials[0].state, TrialState::Skipped);
    let mission = stopped.trials[0].mission.as_deref().unwrap();
    let mission = engine.mission(mission).unwrap();
    assert!(!mission["mission"]["cancel_requested_at"].is_null());

    flows.delete_bot("writer").unwrap();
    assert!(!dirs.records.join("golden/writer").exists());
    assert!(flows.evaluations(Some("writer")).unwrap().is_empty());
}
