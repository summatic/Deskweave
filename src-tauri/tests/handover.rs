//! Lets stand-ins for Claude Code and Codex run out of their plans at each step, with the real
//! Evoroute running the lead's workflows.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::process::Command;
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use deskweave_lib::attention::Turn as Whose;
use deskweave_lib::desk::{Desk, TaskState, TurnState};
use deskweave_lib::evoroute::Agent;
use deskweave_lib::records::{Span, Store};
use deskweave_lib::space::{Space, SpaceDirs, EVOROUTE_PORTS};
use serde_json::json;

/// Installed as `claude` and as `codex`. The file `used` holds how much of each plan is used up.
/// An agent with nothing left fails, and "비움" in what it is asked uses up the plans named there.
const AGENT: &str = r###"#!/usr/bin/env node
const fs = require("node:fs");
const readline = require("node:readline");
const name = require("node:path").basename(process.argv[1]);
const args = process.argv.slice(2);
const root = process.env.HOME + "/Deskweave/personal";
const used = () => JSON.parse(fs.readFileSync(root + "/used", "utf8"));
const say = (line) => console.log(JSON.stringify(line));
const resets = Math.floor(Date.now() / 1000) + 7200;
const serve = (answer) => readline.createInterface({ input: process.stdin }).on("line", (line) => {
  const reply = answer(JSON.parse(line));
  if (reply) say(reply);
}).on("close", () => process.exit(0));
if (args[0] === "--version") { console.log("9.9.9"); process.exit(0); }
if (args[0] === "auth") { say({ loggedIn: true }); process.exit(0); }
if (args.includes("--input-format")) {
  const window = { utilization: used().claude, resets_at: new Date(resets * 1000).toISOString() };
  return serve(({ request_id }) => ({ type: "control_response", response: { request_id, response: { rate_limits: { five_hour: window } } } }));
}
if (args[0] === "app-server") {
  return serve(({ id, method }) => id === undefined ? null : { id, result:
    method === "account/read" ? { account: { type: "chatgpt", email: "a@example.com" } }
    : method === "account/rateLimits/read" ? { rateLimits: { primary: { usedPercent: used().codex, resetsAt: resets } } } : {} });
}
const prompt = fs.readFileSync(0, "utf8");
const claude = name === "claude";
const out = (value, failed) => {
  const text = typeof value === "string" ? value : JSON.stringify(value);
  if (claude) say({ type: "result", subtype: "success", is_error: Boolean(failed), result: text, ...(typeof value === "object" && { structured_output: value }) });
  else if (failed) say({ type: "turn.failed", error: { message: text } });
  else { say({ type: "item.completed", item: { type: "agent_message", text } }); say({ type: "turn.completed", usage: {} }); }
  process.exit(failed && !claude ? 1 : 0);
};
const instructions = args.find((arg) => arg.startsWith("model_instructions_file="));
const role = claude ? args[args.indexOf("--system-prompt") + 1]
  : instructions && fs.readFileSync(JSON.parse(instructions.split("=")[1]), "utf8");
if (!args.includes("--json-schema") && !instructions) {
  // The plan can run out in the middle of the work as well.
  if (prompt.startsWith("EDIT") && claude && prompt.includes("도중에")) {
    fs.writeFileSync("a.txt", "half\n");
    fs.writeFileSync(root + "/used", JSON.stringify({ ...used(), claude: 100 }));
    say({ type: "rate_limit_event", rate_limit_info: { status: "rejected", rateLimitType: "five_hour", resetsAt: Math.floor(Date.now() / 1000) + 8 } });
    out("You have reached your limit", true);
  }
  if (prompt.startsWith("EDIT")) fs.writeFileSync("a.txt", name + "\n");
  out("done by " + name);
}
const planning = role.includes("계획을 만듭니다");
const empty = planning && /비움:([a-z,]+)/.exec(prompt);
if (empty && !fs.existsSync(root + "/emptied")) {
  const now = used();
  for (const agent of empty[1].split(",")) now[agent] = 100;
  fs.writeFileSync(root + "/used", JSON.stringify(now));
  fs.writeFileSync(root + "/emptied", "");
}
if (used()[name] >= 100) out("You have reached your limit", true);
if (role.includes("비서입니다")) {
  const last = prompt.split("\n").filter((line) => line.startsWith('{"from"')).map((line) => JSON.parse(line)).at(-1).text;
  if (!last.startsWith("맡겨")) out({ reply: name + ": " + last, task: null });
  const [project] = JSON.parse(prompt.split("\n")[1]);
  out({ reply: "맡겼습니다.", task: { title: "a.txt", brief: "", constraints: [], exclusions: ["삭제"], folder: project } });
}
if (planning) {
  const node = { name: "노드", level: "med", check: "", keep_files: false };
  out({ nodes: [{ ...node, id: "edit", prompt: "EDIT", mode: "change", after: [] }, { ...node, id: "read", prompt: "READ", mode: "ask", after: ["edit"] }] });
}
out({ status: "done", feedback: null, conclusion: "바꿨습니다", artifact: { title: "보고", body: name + "\n" + prompt }, verification: [], next: "없음", limits: [] });
"###;

struct Home(PathBuf);

impl Home {
    fn new() -> Self {
        let path = PathBuf::from(format!("/tmp/dw-h-{}", std::process::id()));
        let bin = path.join("bin");
        fs::create_dir_all(&bin).unwrap();
        let path = path.canonicalize().unwrap();
        for name in ["claude", "codex"] {
            let agent = bin.join(name);
            fs::write(&agent, AGENT).unwrap();
            fs::set_permissions(&agent, fs::Permissions::from_mode(0o755)).unwrap();
        }
        let inherited = std::env::var("PATH").unwrap();
        let path_line = format!("export PATH='{}:{inherited}'\n", bin.display());
        fs::write(path.join(".bash_profile"), path_line).unwrap();
        std::env::set_var("SHELL", "/bin/bash");
        std::env::set_var(EVOROUTE_PORTS, "17851");
        std::env::set_var("HOME", &path);
        std::env::remove_var("XDG_CONFIG_HOME");
        Self(path)
    }

    fn uses(&self, claude: u8, codex: u8) {
        let used = json!({ "claude": claude, "codex": codex }).to_string();
        fs::write(self.0.join("Deskweave/personal/used"), used).unwrap();
        let _ = fs::remove_file(self.0.join("Deskweave/personal/emptied"));
    }
}

impl Drop for Home {
    fn drop(&mut self) {
        let space = Space::Personal;
        let url = format!("http://127.0.0.1:{}/api/health", space.evoroute_port());
        if let Ok(output) = Command::new("curl").args(["-s", &url]).output() {
            let health: serde_json::Value =
                serde_json::from_slice(&output.stdout).unwrap_or_default();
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

fn until<T>(what: impl Fn() -> Option<T>) -> T {
    let deadline = Instant::now() + Duration::from_secs(60);
    loop {
        if let Some(found) = what() {
            return found;
        }
        assert!(Instant::now() < deadline, "waited too long");
        thread::sleep(Duration::from_millis(100));
    }
}

/// One test, because the environment and the port belong to the whole process.
#[test]
fn another_agent_goes_on_when_one_runs_out() {
    let home = Home::new();
    let dirs = SpaceDirs::new(&home.0, Space::Personal);
    dirs.prepare(&SpaceDirs::new(&home.0, Space::Work)).unwrap();
    let repo = dirs.root.join("repo");
    fs::create_dir(&repo).unwrap();
    fs::write(repo.join("a.txt"), "before\n").unwrap();
    for args in [
        &["init", "-q"][..],
        &["add", "."],
        &[
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@localhost",
            "commit",
            "-qm",
            "first",
        ],
    ] {
        let status = Command::new("git").args(args).current_dir(&repo).status();
        assert!(status.unwrap().success());
    }
    let records = Arc::new(Store::open(&dirs).unwrap());
    let open = || Desk::open(&home.0, Space::Personal, records.clone(), || {}).unwrap();
    let desk = open();
    let answered = || {
        until(|| {
            let turn = desk.chat().unwrap().turns.pop()?;
            assert_ne!(turn.state, TurnState::Failed, "{turn:?}");
            (turn.state == TurnState::Done).then_some(turn)
        })
    };
    let last_task = |desk: &Desk| desk.chat().unwrap().tasks.pop().unwrap();
    let ended = |desk: &Desk| {
        until(|| {
            let task = last_task(desk);
            let open = matches!(task.state, TaskState::Waiting | TaskState::Running);
            (!open).then_some(task)
        })
    };
    let held = |desk: &Desk| until(|| Some(last_task(desk)).filter(|task| task.hold.is_some()));

    // The secretary changes below the line, before the plan is used up.
    home.uses(90, 10);
    desk.say("r1", "안녕").unwrap();
    let turn = answered();
    assert_eq!(turn.text, "codex: 안녕");
    assert_eq!(turn.by.unwrap().agent, Agent::Codex);
    until(|| (desk.chat().unwrap().secretary.model.as_deref() == Some("Codex")).then_some(()));

    // With nobody left the words are kept, and answered as soon as somebody can.
    home.uses(100, 100);
    desk.look_again();
    desk.say("r2", "둘 다 없음").unwrap();
    let hold = until(|| desk.chat().unwrap().secretary.hold);
    assert!(
        hold.until.is_some() && hold.reason.contains("Codex"),
        "{hold:?}"
    );
    assert_eq!(
        desk.chat().unwrap().turns.pop().unwrap().state,
        TurnState::Waiting
    );
    home.uses(0, 100);
    desk.look_again();
    assert_eq!(answered().text, "claude: 둘 다 없음");
    assert_eq!(desk.chat().unwrap().secretary.hold, None);

    // The lead runs out in the middle of planning. The other one plans, and does the work too.
    home.uses(0, 0);
    desk.look_again();
    desk.say("r3", "맡겨 비움:claude").unwrap();
    answered();
    let task = ended(&desk);
    assert_eq!(task.state, TaskState::Feedback, "{task:#?}");
    assert_eq!(task.handovers.len(), 1);
    let handover = &task.handovers[0];
    assert_eq!(
        (handover.from.agent, handover.to.agent),
        (Agent::Claude, Agent::Codex)
    );
    assert!(handover.reason.contains("0%"), "{handover:?}");
    let written = dirs.artifacts.join(task.result.unwrap().artifact.path);
    let written = fs::read_to_string(written).unwrap();
    for part in [
        "codex\n",
        "비움:claude",
        "하지 않을 것",
        "done by codex",
        "done by claude",
    ] {
        assert!(written.contains(part), "{part}: {written}");
    }
    let events = records.events(&Span::default()).unwrap();
    let handed = events.iter().filter(|event| event.kind == "pass.handovers");
    assert_eq!(handed.count(), 1);

    // A node runs out in the middle of its work. Another agent does it, and the run stays the same.
    home.uses(0, 0);
    desk.look_again();
    desk.say("r3b", "맡겨 도중에").unwrap();
    answered();
    let task = until(|| Some(last_task(&desk)).filter(|task| !task.moved.is_empty()));
    let run = task.run.clone();
    assert!(task.moved[0].contains("Codex에게"), "{:?}", task.moved);
    // Reading cannot go to Codex, so that waits some seconds until Claude Code is back.
    fs::write(dirs.root.join("used"), r#"{"claude":0,"codex":0}"#).unwrap();
    let task = ended(&desk);
    assert_eq!(task.state, TaskState::Feedback, "{task:#?}");
    assert_eq!((task.run, task.moved.len()), (run, 1));
    let written = dirs.artifacts.join(task.result.unwrap().artifact.path);
    let written = fs::read_to_string(written).unwrap();
    assert!(written.contains("done by codex"), "{written}");

    // With nobody left the task waits, also through a restart, and says so.
    home.uses(0, 0);
    desk.look_again();
    desk.say("r4", "맡겨 비움:claude,codex").unwrap();
    let id = answered().task.unwrap();
    let task = held(&desk);
    assert_eq!(task.state, TaskState::Waiting);
    assert!(task.hold.unwrap().until.is_some());
    let told = desk.news().unwrap().items.pop().unwrap();
    assert_eq!(told.turn, Whose::Waiting);
    desk.cancel(&id).unwrap();
    let task = ended(&desk);
    assert_eq!((task.state, task.hold), (TaskState::Failed, None));
    desk.retry(&id).unwrap();
    held(&desk);
    let again = open();
    fs::write(dirs.root.join("used"), r#"{"claude":0,"codex":100}"#).unwrap();
    again.look_again();
    let task = ended(&again);
    assert_eq!(task.state, TaskState::Feedback, "{task:#?}");
    assert_eq!(task.handovers.len(), 0);
}
