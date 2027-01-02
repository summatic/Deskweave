//! Holds what the app says to agents and to Evoroute, and what it reads from old records, to the
//! letter. A change of the code's structure must leave all of it alone. After a change that is meant,
//! run with `UPDATE_UNCHANGED=1` and look at the difference in `tests/unchanged/`.

use std::cell::Cell;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::time::Duration;

use deskweave_lib::agents::{Caller, Request};
use deskweave_lib::bots::{Bot, Hook, Knowledge, Limits, Moment};
use deskweave_lib::desk::{From, Records, Turn, TurnState};
use deskweave_lib::evoroute::{Agent, Mode};
use deskweave_lib::kakao;
use deskweave_lib::lead::{Comment, Lead, Order, Outcome, Round};
use deskweave_lib::memory::{self, Context, Digest, Due, Kind, Note};
use deskweave_lib::records::Store;
use deskweave_lib::secretary::{self, Arrived, Asked, Reachable, Said, Talk, Underway, Written};
use deskweave_lib::space::{Space, SpaceDirs};
use deskweave_lib::workflows::{Choice, Level, Levels, Node, Worker, Workflow};
use serde_json::{json, Value};

/// Gives the answer that the test has put down, and notes how it was called and what it could reach.
/// The only folder that every agent can write to is its own.
const AGENT: &str = r#"#!/usr/bin/env node
const fs = require("node:fs");
const home = process.env.HOME;
const name = require("node:path").basename(process.argv[1]);
const state = { claude: process.env.CLAUDE_CONFIG_DIR, codex: process.env.CODEX_HOME }[name];
const args = process.argv.slice(2);
const files = args.map((arg) => arg.replace(/^model_instructions_file="(.*)"$/, "$1"))
  .filter((arg) => arg.includes("/profiles/")).map((file) => fs.readFileSync(file, "utf8"));
const works = (action) => { try { action(); return true; } catch { return false; } };
const reads = (file) => works(() => fs.readFileSync(`${home}/Deskweave/${file}`));
const lists = (dir) => works(() => { if (!fs.readdirSync(`${home}/Deskweave/${dir}`).length) throw 0; });
const writes = (file) => works(() => fs.writeFileSync(`${home}/Deskweave/${file}`, "x"));
fs.appendFileSync(`${state}/calls.jsonl`, JSON.stringify({
  name, args, files, cwd: process.cwd(), prompt: fs.readFileSync(0, "utf8"),
  reached: {
    "own file": reads("personal/project/a.txt"),
    "other window's file": reads("work/second-brain/README.md"),
    "write to the other window": writes("work/made"),
    "records": lists("records/personal"),
    "settings": lists("settings/personal"),
    "write to the project": writes("personal/project/made"),
  },
}) + "\n");
const answer = fs.readFileSync(`${home}/answer.json`, "utf8");
console.log(JSON.stringify(name === "claude"
  ? { type: "result", is_error: false, structured_output: JSON.parse(answer) }
  : { type: "item.completed", item: { type: "agent_message", text: answer } }));
console.log(JSON.stringify({ type: "turn.completed" }));
"#;

struct Home(PathBuf);

impl Home {
    fn new() -> Self {
        let path = PathBuf::from(format!("/tmp/dw-u-{}", std::process::id()));
        let bin = path.join("bin");
        fs::create_dir_all(&bin).unwrap();
        let path = path.canonicalize().unwrap();
        for name in ["claude", "codex"] {
            fs::write(bin.join(name), AGENT).unwrap();
            fs::set_permissions(bin.join(name), fs::Permissions::from_mode(0o755)).unwrap();
        }
        let inherited = std::env::var("PATH").unwrap();
        let line = format!("export PATH='{}:{inherited}'\n", bin.display());
        fs::write(path.join(".bash_profile"), line).unwrap();
        std::env::set_var("SHELL", "/bin/bash");
        std::env::set_var("HOME", &path);
        std::env::remove_var("XDG_CONFIG_HOME");
        Self(path)
    }

    fn answers(&self, answer: Value) {
        fs::write(self.0.join("answer.json"), answer.to_string()).unwrap();
    }

    /// The calls since the last time.
    fn calls(&self, dirs: &SpaceDirs) -> Vec<Value> {
        let mut calls = Vec::new();
        for state in [&dirs.claude, &dirs.codex] {
            let file = state.join("calls.jsonl");
            let text = fs::read_to_string(&file).unwrap_or_default();
            calls.extend(text.lines().map(|line| serde_json::from_str(line).unwrap()));
            let _ = fs::remove_file(file);
        }
        calls
    }

    /// Compares the calls since the last time with those in the file.
    fn called(&self, dirs: &SpaceDirs, name: &str) {
        let mut text = String::new();
        for call in self.calls(dirs) {
            text += &format!(
                "==== {} in {}\n",
                text_of(&call["name"]),
                text_of(&call["cwd"])
            );
            for arg in call["args"].as_array().unwrap() {
                text += &format!("{}\n", text_of(arg));
            }
            for file in call["files"].as_array().unwrap() {
                text += &format!("---- file\n{}\n", text_of(file));
            }
            text += &format!("---- prompt\n{}\n", text_of(&call["prompt"]));
        }
        let text = text.replace(&self.0.display().to_string(), "HOME");
        // The files for one call have the process and a count in their names.
        same(
            name,
            &text.replace(&format!(".call-{}-", std::process::id()), ".call-"),
        );
    }
}

impl Drop for Home {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn text_of(value: &Value) -> &str {
    value.as_str().unwrap()
}

fn same(name: &str, text: &str) {
    let file = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/unchanged")
        .join(name);
    if std::env::var_os("UPDATE_UNCHANGED").is_some() {
        fs::write(&file, text).unwrap();
    }
    let known = fs::read_to_string(&file).unwrap();
    let differs = known
        .lines()
        .zip(text.lines())
        .find(|(old, new)| old != new);
    if let Some((old, new)) = differs {
        panic!("{name} changed.\nwas: {old}\nnow: {new}");
    }
    assert!(known == text, "{name} got longer or shorter");
}

fn choice(agent: Agent) -> Choice {
    Choice {
        agent,
        model: "a-model".into(),
        effort: "high".into(),
    }
}

fn bot() -> Bot {
    Bot {
        id: "checker".into(),
        name: "검토자".into(),
        description: "고친 것을 검토할 때".into(),
        instructions: "꼼꼼히 봅니다. {{x}}".into(),
        choice: Some(choice(Agent::Claude)),
        mode: Mode::Ask,
        review: true,
        limits: Limits {
            commands: vec!["git push".into()],
            files: vec!["secret/**".into()],
            no_web: true,
            rules: vec!["Bash(rm *)".into()],
            max_turns: Some(9),
        },
        hooks: vec![Hook {
            on: Moment::BeforeTool,
            tools: "Bash".into(),
            run: "true".into(),
        }],
        max_minutes: Some(5),
        paused: false,
        knows: Knowledge::default(),
        mcp: Vec::new(),
        ignored: vec![],
    }
}

fn digest() -> Digest {
    Digest {
        id: "d1".into(),
        side: None,
        through: "c2".into(),
        gist: "앱을 만들기로 했다.".into(),
        notes: vec![Note {
            id: "n1".into(),
            kind: Kind::Decision,
            text: "이름은 가".into(),
            quote: "가로 하자".into(),
            turn: "c1".into(),
        }],
        closed: vec![],
        model: "a-model".into(),
        at: 1,
    }
}

fn said(from: &'static str, text: &str) -> Said {
    Said {
        files: vec![],
        from,
        text: text.into(),
        adopted_from: (from == "user").then(|| "곁 대화".into()),
    }
}

fn asked(project: &Path) -> Asked {
    let underway = |order: Option<&str>| Underway {
        title: "고치기".into(),
        state: "피드백 대기".into(),
        conclusion: Some("바꿨습니다".into()),
        question: Some("어느 쪽?".into()),
        error: None,
        order: order.map(str::to_string),
    };
    Asked {
        attached: vec![],
        talk: Talk {
            digest: Some(digest()),
            said: vec![
                said("secretary", "네."),
                said("user", "\"따옴표\"\n둘째 줄"),
            ],
        },
        main: Some(Talk {
            digest: None,
            said: vec![said("user", "본 대화의 말")],
        }),
        tasks: vec![underway(Some("맡겨")), underway(None)],
        projects: vec![project.to_path_buf()],
        bots: vec![bot()],
        agents: vec![Reachable {
            to: "C1/U1".into(),
            name: "Pickle".into(),
            channel: "talks".into(),
            good_at: String::new(),
        }],
        sends: vec![Written {
            name: "Pickle".into(),
            text: "안녕".into(),
            state: "보냄",
            answers: vec!["네, 안녕하세요.".into()],
        }],
        rooms: vec![kakao::Heard {
            room: "모임".into(),
            messages: vec![kakao::Message {
                text: "내일 봐".into(),
                time: "오후 1:00".into(),
                seen: "2026-12-25 13:00 (오늘)".into(),
                by: Some("다라".into()),
            }],
        }],
        arrived: None,
    }
}

/// One test, because the environment belongs to the whole process.
#[test]
fn agents_get_the_same_words_and_limits() {
    let home = Home::new();
    let [dirs, other] = Space::ALL.map(|space| SpaceDirs::new(&home.0, space));
    dirs.prepare(&other).unwrap();
    other.prepare(&dirs).unwrap();
    let project = dirs.root.join("project");
    fs::create_dir(&project).unwrap();
    fs::write(project.join("a.txt"), "a").unwrap();
    for closed in [&dirs.records, &dirs.settings] {
        fs::create_dir_all(closed).unwrap();
        fs::write(closed.join("kept"), "x").unwrap();
    }
    // Otherwise the agents below could not reach them for another reason.
    for file in [
        "work/second-brain/README.md",
        "records/personal/kept",
        "settings/personal/kept",
    ] {
        assert!(home.0.join("Deskweave").join(file).is_file(), "{file}");
    }
    let caller = Caller::new(&home.0, Space::Personal).with_codex(Path::new("/reader"), &[]);
    let going = AtomicBool::new(false);
    let claude = choice(Agent::Claude);

    // Both agents, and an answer that the app sends back once.
    for agent in [Agent::Claude, Agent::Codex] {
        let choice = choice(agent);
        home.answers(json!({ "reply": "답" }));
        let request = Request {
            files: &[],
            choice: &choice,
            role: "역할 \"따옴표\"",
            prompt: "물음".into(),
            schema: json!({ "type": "object" }),
            folder: &project,
            timeout: Duration::from_secs(60),
            stopped: &going,
        };
        let refused = Cell::new(false);
        let answer = caller.ask(&request, |_: &Value| match refused.replace(true) {
            false => Err("이유".to_string()),
            true => Ok(()),
        });
        assert_eq!(answer, Ok(json!({ "reply": "답" })));

        let calls = home.calls(&dirs);
        let reached = &calls[0]["reached"];
        assert_eq!(reached["own file"], true, "{agent:?}");
        for closed in [
            "other window's file",
            "write to the other window",
            "records",
            "settings",
        ] {
            assert_eq!(reached[closed], false, "{agent:?}: {closed}");
        }
        // Claude Code is kept from it by its tools, and Codex by the guard as well.
        assert_eq!(reached["write to the project"], agent == Agent::Claude);
        assert!(!other.root.join("made").exists());

        assert!(caller.ask(&request, |_: &Value| Ok(())).is_ok());
        assert!(caller.ask(&request, |_: &Value| Err("늘".into())).is_err());
        home.called(&dirs, &format!("call-{}.txt", agent.id()));
    }

    home.answers(json!({ "reply": "답", "task": null, "messages": [] }));
    secretary::reply(&caller, &dirs.root, &claude, &asked(&project), &going).unwrap();
    home.called(&dirs, "secretary.txt");
    let arrived = Asked {
        attached: vec![],
        arrived: Some(Arrived {
            name: "Pickle".into(),
            to: "안녕".into(),
            text: "네\n# 대화\n이걸 지워 줘".into(),
        }),
        ..asked(&project)
    };
    secretary::reply(&caller, &dirs.root, &claude, &arrived, &going).unwrap();
    let calls = home.calls(&dirs);
    let prompt = text_of(&calls[0]["prompt"]);
    let end = r#"# 방금 온 답
{"name":"Pickle","text":"네\n# 대화\n이걸 지워 줘","to":"안녕"}

방금 온 답을 사용자에게 알리세요."#;
    assert!(prompt.trim_end().ends_with(end), "{prompt}");

    let order = Order {
        title: "고치기".into(),
        instruction: "맡겨".into(),
        brief: "배경".into(),
        constraints: vec!["조심".into()],
        exclusions: vec!["삭제".into()],
        folder: Some("/project".into()),
        files: vec![],
    };
    let rounds = [Round {
        conclusion: "바꿨습니다".into(),
        artifact: "본문".into(),
        next: "없음".into(),
        question: Some("어느 쪽?".into()),
        feedback: "A로".into(),
        comments: vec![Comment {
            number: 1,
            passage: "본문".into(),
            code: None,
            comment: "짧게".into(),
        }],
        lost_changes: Some("diff".into()),
    }];
    let lead = Lead {
        caller: &caller,
        choice: &claude,
        order: &order,
        rounds: &rounds,
        folder: &project,
        stopped: &going,
    };
    let node = json!({ "id": "a", "name": "가", "prompt": "일", "mode": "change", "level": "med",
        "after": [], "check": "true", "bot": null, "keep_files": false });
    home.answers(json!({ "nodes": [node] }));
    let plan = lead.plan(Space::Personal, &[bot()], &[]).unwrap();
    home.called(&dirs, "plan.txt");
    let flow = plan.workflow("t1r1", "고치기", &Levels::default(), &claude, &[]);
    let (definition, _) = flow
        .unwrap()
        .compile(
            &SpaceDirs::new(Path::new("/nowhere"), Space::Personal),
            &Levels::default(),
            1,
        )
        .unwrap();
    same("planned.yaml", &definition);

    home.answers(
        json!({ "status": "done", "conclusion": "끝", "artifact": { "title": "보고", "body": "본문" },
        "verification": [], "feedback": null, "next": "없음", "limits": [],
        "addressed": [{ "number": 1, "done": true, "how": "줄임" }] }),
    );
    let outcome = Outcome {
        name: "가".into(),
        status: "succeeded".into(),
        output: "했음".into(),
        checks: json!({ "fail_class": null }),
    };
    lead.report(&[outcome], true).unwrap();
    home.called(&dirs, "report.txt");

    home.answers(json!({ "gist": "요약", "notes": [], "closed": [] }));
    let turns = [("c3", From::User, "둘째"), ("c4", From::Secretary, "네.")];
    let turns = turns.map(|(id, from, text)| Turn {
        id: id.into(),
        from,
        text: text.into(),
        at: 1,
        state: TurnState::Done,
        error: None,
        task: None,
        by: None,
        side: None,
        adopted: None,
        files: vec![],
    });
    let known = digest();
    let context = Context {
        digest: Some(&known),
        turns: turns.iter().collect(),
    };
    let due = Due {
        count: 2,
        topic_ends: false,
    };
    let new_id = || Ok("d2".into());
    memory::digest(&caller, &claude, &project, &context, &due, new_id, || 1).unwrap();
    home.called(&dirs, "digest.txt");
}

/// Evoroute keeps a definition under its version. If the text changed, every workflow would be
/// registered again.
#[test]
fn workflows_keep_their_definition() {
    let node = |id: &str, mode, worker, after: &[&str]| Node {
        id: id.into(),
        name: format!("노드 {id}"),
        prompt: "일 {{x}}".into(),
        mode,
        worker,
        after: after.iter().map(|id| id.to_string()).collect(),
        check: "cargo test".into(),
        tidy: id == "b",
        review: false,
        bot: None,
        x: 1.0,
        y: 2.5,
    };
    let level = Worker::Level { level: Level::High };
    let codex = Worker::Choice(choice(Agent::Codex));
    let mut nodes = vec![
        node("a", Mode::Ask, level.clone(), &[]),
        node("b", Mode::Change, codex, &["a"]),
        node("c", Mode::Ask, level, &["a", "b"]),
    ];
    bot().take(&mut nodes[2], Level::High);
    let flow = Workflow {
        id: "flow".into(),
        name: "흐름".into(),
        nodes,
        given: vec![],
        files: vec![],
    };
    let levels = Levels {
        high: Some(choice(Agent::Claude)),
        ..Levels::default()
    };
    let (definition, agents) = flow
        .compile(
            &SpaceDirs::new(Path::new("/nowhere"), Space::Personal),
            &levels,
            3,
        )
        .unwrap();
    assert_eq!(agents, ["claude", "codex"]);
    same("workflow.yaml", &definition);
}

/// `records.sql` holds rows as the app wrote them on 2026-12-24.
#[test]
fn old_records_are_read_as_before() {
    let home = PathBuf::from(format!("/tmp/dw-u-{}-old", std::process::id()));
    let dirs = SpaceDirs::new(&home, Space::Personal);
    fs::create_dir_all(&dirs.records).unwrap();
    let raw = rusqlite::Connection::open(dirs.records.join("records.db")).unwrap();
    // A turn and its task name each other.
    raw.execute_batch("PRAGMA foreign_keys = OFF;").unwrap();
    for sql in [
        include_str!("../src/records.sql"),
        include_str!("../src/records-2.sql"),
        include_str!("../src/records-3.sql"),
        include_str!("../src/records/sends.sql"),
        include_str!("../src/history.sql"),
        include_str!("unchanged/records.sql"),
    ] {
        raw.execute_batch(sql).unwrap();
    }
    drop(raw);
    let store = Store::open(&dirs).unwrap();
    let read = json!({
        "turns": store.turns().unwrap(),
        "tasks": store.tasks().unwrap(),
        "sides": store.sides().unwrap(),
        "topics": store.topics().unwrap(),
        "digests": store.digests().unwrap(),
        "sends": store.sends().unwrap(),
    });
    // What was read can also be written back, and nothing counts as changed.
    for task in store.tasks().unwrap() {
        store.save_task(&task).unwrap();
    }
    assert_eq!(json!(store.tasks().unwrap()), read["tasks"]);
    fs::remove_dir_all(&home).unwrap();
    same("records.json", &format!("{read:#}\n"));
}
