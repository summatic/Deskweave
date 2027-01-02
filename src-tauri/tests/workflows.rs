//! Runs workflows through the real Evoroute with a stand-in agent, so a run shows what each node
//! was told, where it worked and what it handed on.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::thread;
use std::time::{Duration, Instant, SystemTime};

use deskweave_lib::attention::Turn;
use deskweave_lib::bots::{Bot, Knowledge, Limits, McpServer};
use deskweave_lib::chain::Verdict;
use deskweave_lib::evoroute::{Agent, Evoroute, Mode};
use deskweave_lib::history::{Query, Recorder};
use deskweave_lib::joined::{Joined, Member};
use deskweave_lib::machine::Machine;
use deskweave_lib::records::Store;
use deskweave_lib::runs::runs;
use deskweave_lib::schedules::{Schedule, Timing};
use deskweave_lib::space::{Space, SpaceDirs, EVOROUTE_PORTS};
use deskweave_lib::workflows::{Choice, Level, Levels, Node, Worker, Workflow, Workflows};
use serde_json::Value;

/// Runs the `$ ` lines of its prompt, asks when told to, and answers with what it was given.
const AGENT: &str = r###"#!/usr/bin/env node
const { execSync } = require("node:child_process");
const prompt = require("node:fs").readFileSync(0, "utf8");
const own = prompt.split("\n\n# ")[0];
let text = "args: " + process.argv.slice(2).join(" ") + "\n" + prompt.split("# 사용자에게 물어야 할 때")[0];
const answered = prompt.split("사용자 입력 응답(JSON): ")[1];
if (own.includes("ASK") && !answered) {
  text = JSON.stringify({ request_input: { title: "색", text: "어느 색?", options: [{ id: "red", label: "빨강" }, { id: "own", label: "직접 답하기", modal: { title: "답", inputLabel: "답" } }] } });
} else if (answered) {
  text = "answer: " + answered;
}
let failed = false;
for (const line of own.split("\n").filter((line) => line.startsWith("$ "))) {
  try { text += "\nran: " + execSync(line.slice(2), { encoding: "utf8", stdio: "pipe" }); }
  catch (error) { failed = true; text += "\nfailed: " + error.stderr; }
}
console.log(JSON.stringify({ type: "result", subtype: failed ? "error" : "success", is_error: failed, result: text }));
"###;

struct Home(PathBuf);

impl Home {
    fn new() -> Self {
        let path = PathBuf::from(format!("/tmp/dw-w-{}", std::process::id()));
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
        std::env::set_var(EVOROUTE_PORTS, "17821");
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

fn claude(model: &str, effort: &str) -> Choice {
    Choice {
        agent: Agent::Claude,
        model: model.into(),
        effort: effort.into(),
    }
}

fn node(id: &str, mode: Mode, prompt: &str, after: &[&str]) -> Node {
    Node {
        id: id.into(),
        name: format!("노드 {id}"),
        prompt: prompt.into(),
        mode,
        worker: Worker::Choice(claude("", "")),
        after: after.iter().map(|id| id.to_string()).collect(),
        check: String::new(),
        tidy: false,
        review: false,
        bot: None,
        x: 0.0,
        y: 0.0,
    }
}

fn start(flows: &Workflows, id: &str, folder: &Path, prompt: &str) -> String {
    let answer = flows
        .run(id, &folder.display().to_string(), prompt)
        .unwrap();
    answer["id"].as_str().unwrap().to_string()
}

fn wait(engine: &Evoroute, run: &str, until: impl Fn(&str) -> bool) -> Value {
    let deadline = Instant::now() + Duration::from_secs(60);
    loop {
        let detail = engine.mission(run).unwrap();
        if until(detail["mission"]["status"].as_str().unwrap()) {
            return detail;
        }
        assert!(Instant::now() < deadline, "{detail:#}");
        thread::sleep(Duration::from_millis(200));
    }
}

fn finished(status: &str) -> bool {
    !["queued", "running", "waiting_input"].contains(&status)
}

fn step<'a>(detail: &'a Value, id: &str) -> &'a Value {
    let steps = detail["steps"].as_array().unwrap();
    steps.iter().find(|step| step["step_id"] == id).unwrap()
}

/// What the node answered last.
fn output(engine: &Evoroute, detail: &Value, id: &str) -> String {
    let attempts = step(detail, id)["attempts"].as_array().unwrap();
    let last = attempts.last().unwrap()["id"].as_str().unwrap();
    let answer = engine.attempt(last).unwrap();
    answer["final_output"]["text"].as_str().unwrap().to_string()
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
fn a_workflow_hands_results_on_and_stops_for_the_user() {
    let home = Home::new();
    let dirs = SpaceDirs::new(&home.0, Space::Personal);
    let engine = Evoroute::new(&home.0, Space::Personal).unwrap();
    engine.start().unwrap();
    let flows = Workflows::new(Evoroute::new(&home.0, Space::Personal).unwrap());
    let repo = dirs.root.join("repo");
    fs::create_dir(&repo).unwrap();
    fs::write(repo.join("a.txt"), "before\n").unwrap();
    git(&repo, &["init", "-q"]);
    git(&repo, &["add", "."]);
    git(&repo, &["commit", "-qm", "first"]);

    // Text that Evoroute would read as a template reaches the agent as it was typed.
    let mut plan = node("plan", Mode::Ask, "계획 {{inputs.nothing}}", &[]);
    plan.worker = Worker::Level { level: Level::High };
    let mut edit = node("edit", Mode::Change, "$ echo after > a.txt", &["plan"]);
    // The check is a command that an agent may have written, so it is under the same limits.
    let token = dirs.evoroute.join(".token");
    assert!(token.exists());
    edit.check = format!("grep -q after a.txt && ! cat {}", token.display());
    let review = node("review", Mode::Ask, "$ cat a.txt", &["edit"]);
    let mut flow = Workflow {
        id: "flow1".into(),
        name: "만들고 검토".into(),
        nodes: vec![plan, edit, review],
        given: Vec::new(),
        files: Vec::new(),
    };

    // Saved but not ready: no model was chosen for the level yet.
    assert!(flows.save(&flow).unwrap().unwrap().contains("난이도별"));
    let levels = Levels {
        high: Some(claude("opus", "high")),
        ..Levels::default()
    };
    flows.save_levels(&levels).unwrap();
    let library = flows.library().unwrap();
    assert_eq!(
        (library.workflows, library.levels),
        (vec![flow.clone()], levels)
    );

    let first = start(&flows, "flow1", &repo, "빨리 해 줘");
    let detail = wait(&engine, &first, finished);
    assert_eq!(detail["mission"]["status"], "succeeded", "{detail:#}");
    assert_eq!(detail["mission"]["workflow_ver"], 1);
    let plan = output(&engine, &detail, "plan");
    assert!(plan.contains("--model opus --effort high"), "{plan}");
    assert!(plan.contains("계획 {{inputs.nothing}}"), "{plan}");
    assert!(plan.contains("# 전체 요청\n빨리 해 줘"), "{plan}");
    let edit = output(&engine, &detail, "edit");
    assert!(
        edit.contains("# 앞 노드 ‘노드 plan’의 결과\nargs:"),
        "{edit}"
    );
    let review = output(&engine, &detail, "review");
    assert!(review.contains("--permission-mode plan"), "{review}");
    assert!(review.contains("ran: after"), "{review}");
    assert_eq!(fs::read_to_string(repo.join("a.txt")).unwrap(), "before\n");

    // An edit makes a new version, saving the same again does not, and the old run keeps its graph.
    flow.nodes[2].name = "검토".into();
    flow.nodes[2].prompt = "ASK".into();
    assert_eq!(flows.save(&flow).unwrap(), None);
    assert_eq!(flows.publish(&flow).unwrap().version, 2);
    let drawn = &flows.run_detail(&first).unwrap()["graph"];
    assert_eq!(drawn["nodes"][2]["name"], "노드 review");

    let second = start(&flows, "flow1", &repo, "");
    wait(&engine, &second, |status| status == "waiting_input");
    let questions = flows.questions().unwrap();
    let question = &questions["interactions"][0];
    assert_eq!(question["target_id"], second.as_str());
    assert_eq!(question["payload"]["text"], "어느 색?");
    let id = question["id"].as_str().unwrap();
    let listed = runs(&home.0, Space::Personal).unwrap();
    assert_eq!(
        listed.iter().map(|item| item.turn).collect::<Vec<_>>(),
        [Turn::Answer, Turn::Done]
    );
    assert_eq!(listed[0].id, format!("run:{id}"));
    assert_eq!(listed[0].detail.as_deref(), Some("어느 색?"));
    flows.answer(id, "own", "파랑").unwrap();
    let detail = wait(&engine, &second, finished);
    let review = output(&engine, &detail, "review");
    assert!(
        review.starts_with("answer: ") && review.contains("파랑"),
        "{review}"
    );
    assert_eq!(
        flows.runs("flow1").unwrap()["missions"]
            .as_array()
            .unwrap()
            .len(),
        2
    );

    // Nodes that do not follow each other run together, each in its own clone. Each of these waits
    // for the other one's file.
    let meet = |own: &str, other: &str| {
        let root = dirs.root.display();
        let wait =
            format!("for i in $(seq 200); do test -e {root}/{other} && break; sleep 0.1; done");
        let prompt =
            format!("$ touch {root}/{own}; {wait}; test -e {root}/{other} && echo {own} > {own}");
        node(own, Mode::Change, &prompt, &[])
    };
    let together = Workflow {
        id: "flow3".into(),
        name: "함께".into(),
        nodes: vec![
            meet("left", "right"),
            meet("right", "left"),
            node("both", Mode::Ask, "$ cat left right", &["left", "right"]),
        ],
        given: Vec::new(),
        files: Vec::new(),
    };
    assert_eq!(flows.save(&together).unwrap(), None);
    let run = start(&flows, "flow3", &repo, "");
    let detail = wait(&engine, &run, finished);
    assert_eq!(detail["mission"]["status"], "succeeded", "{detail:#}");
    let both = output(&engine, &detail, "both");
    assert!(both.contains("ran: left\nright"), "{both}");
    assert_eq!(
        detail["mission"]["workspace"],
        step(&detail, "both")["workspace"]
    );

    // A node of a bot follows the bot's changes, and keeps the bot from being deleted.
    let mut bot = Bot {
        id: "bot1".into(),
        name: "검토자".into(),
        description: "검토".into(),
        instructions: "꼼꼼히 {{읽는다}}".into(),
        choice: Some(claude("haiku", "")),
        mode: Mode::Ask,
        review: false,
        limits: Limits::default(),
        hooks: Vec::new(),
        max_minutes: None,
        paused: false,
        knows: Knowledge::default(),
        mcp: Vec::new(),
        ignored: Vec::new(),
    };
    assert_eq!(flows.save_bot(&bot).unwrap(), None);
    let mut by_bot = node("own", Mode::Ask, "일", &[]);
    by_bot.worker = Worker::Bot {
        bot: "bot1".into(),
        level: Level::Easy,
    };
    let mut staffed = Workflow {
        id: "flow5".into(),
        name: "봇".into(),
        nodes: vec![by_bot],
        given: Vec::new(),
        files: Vec::new(),
    };
    assert_eq!(flows.save(&staffed).unwrap(), None);
    bot.limits.files = vec![".env".into()];
    assert_eq!(flows.save_bot(&bot).unwrap(), None);
    // A bot that rests gets nothing new from a lead, and a workflow that has it still runs.
    assert_eq!(flows.bots_at_work().unwrap(), [bot.clone()]);
    flows.pause_bot("bot1", true).unwrap();
    assert!(flows.bots_at_work().unwrap().is_empty());
    let resting = &flows.bots().unwrap().bots[0];
    assert!(resting.paused && resting.limits == bot.limits);
    let recipe = dirs.brain.join("요리.md");
    let skill = dirs.claude.join("skills/pdf");
    bot.knows = Knowledge {
        documents: vec!["요리.md".into()],
        skills: vec!["pdf".into()],
        remembers: true,
    };
    bot.mcp = vec![McpServer {
        name: "notes".into(),
        tools: vec!["search".into()],
    }];
    let missing = flows.save_bot(&bot).unwrap().unwrap();
    assert!(missing.contains("‘요리.md’"), "{missing}");
    fs::write(&recipe, "된장").unwrap();
    fs::create_dir_all(&skill).unwrap();
    fs::write(skill.join("SKILL.md"), "---\ndescription: PDF 읽기\n---\n").unwrap();
    let missing = flows.save_bot(&bot).unwrap().unwrap();
    assert!(missing.contains("MCP 서버 ‘notes’"), "{missing}");
    let servers =
        r#"{"mcpServers":{"notes":{"command":"x","env":{"KEY":"made-up-token"}},"한글":{}}}"#;
    fs::write(dirs.claude.join(".claude.json"), servers).unwrap();
    assert_eq!(deskweave_lib::mcp::servers(&dirs), ["notes"]);
    assert_eq!(flows.save_bot(&bot).unwrap(), None);
    staffed.nodes[0].prompt = "$ echo; echo '기억할 것: 된장은 나중에 넣는다'".into();
    assert_eq!(flows.save(&staffed).unwrap(), None);
    let run = start(&flows, "flow5", &repo, "");
    let detail = wait(&engine, &run, finished);
    assert_eq!(detail["mission"]["workflow_ver"], 4);
    let own = output(&engine, &detail, "own");
    for part in [
        "--model haiku",
        "Read(.env)",
        "당신은 ‘검토자’입니다.\n꼼꼼히 {{읽는다}}",
        recipe.to_str().unwrap(),
        "- pdf: PDF 읽기 (",
        "memory/bot1.md",
        "Read|Grep|Glob",
        "mcp__notes__search",
        "--mcp-config",
    ] {
        assert!(own.contains(part), "{part}: {own}");
    }
    assert!(!own.contains("made-up-token"), "{own}");
    assert!(flows.delete_bot("bot1").unwrap_err().contains("‘봇’"));
    staffed.nodes[0].mode = Mode::Change;
    assert!(flows.save(&staffed).unwrap().unwrap().contains("읽기만"));
    // Its documents are on this Mac, so it cannot work on another machine.
    let studio = Machine {
        host: "studio".into(),
        work: true,
        ports: Vec::new(),
    };
    studio.save(&home.0, Space::Personal).unwrap();
    let away = Workflows::new(Evoroute::new(&home.0, Space::Personal).unwrap());
    let refused = away.save(&staffed).unwrap().unwrap();
    assert!(refused.contains("다른 컴퓨터"), "{refused}");
    Machine::forget(&home.0, Space::Personal).unwrap();
    // What it wanted to keep is added when the run is recorded, once, and the user can take it out.
    let store = Store::open(&dirs).unwrap();
    let recorder = || Recorder::new(&home.0, Space::Personal).unwrap();
    recorder().look(&store).unwrap();
    let kept = "- 된장은 나중에 넣는다\n";
    assert_eq!(flows.memory("bot1").unwrap(), kept);
    assert!(flows.save_memory("bot1", "", "x").is_err());
    flows.save_memory("bot1", kept, "").unwrap();
    recorder().look(&store).unwrap();
    assert_eq!(flows.memory("bot1").unwrap(), "");
    flows.delete("flow5").unwrap();
    flows.delete_bot("bot1").unwrap();
    assert!(!dirs.workflows.join("memory/bot1.md").exists());

    // A node that fails is not started again, and the ones after it do not run.
    let broken = Workflow {
        id: "flow2".into(),
        name: "실패".into(),
        nodes: vec![
            node("bad", Mode::Ask, "$ cat missing.txt", &[]),
            node("next", Mode::Ask, "다음", &["bad"]),
        ],
        given: Vec::new(),
        files: Vec::new(),
    };
    assert_eq!(flows.save(&broken).unwrap(), None);
    let third = start(&flows, "flow2", &repo, "");
    let detail = wait(&engine, &third, finished);
    assert_eq!(detail["mission"]["status"], "failed");
    assert_eq!(
        step(&detail, "bad")["attempts"].as_array().unwrap().len(),
        1
    );
    assert_eq!(step(&detail, "next")["status"], "upstream_failed");

    // The other window's programs cannot read what this one's agents are told.
    let work = SpaceDirs::new(&home.0, Space::Work);
    let mut cat = deskweave_lib::guard::Guard::new(&home.0, &work, &dirs)
        .unwrap()
        .command("cat")
        .unwrap();
    let read = cat.arg(dirs.workflows.join("flow1.json")).output().unwrap();
    assert!(!read.status.success() && read.stdout.is_empty());

    // A schedule starts a workflow made here, and keeps it from being deleted.
    let runs_at = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap()
        + Duration::from_secs(2);
    let saved = engine
        .save_schedule(&Schedule {
            id: None,
            name: "예약".into(),
            workflow: "dw-flow2".into(),
            agent: Agent::Auto,
            folder: repo.display().to_string(),
            prompt: String::new(),
            timing: Timing::RunAt(runs_at.as_millis() as i64),
            enabled: true,
        })
        .unwrap();
    assert_eq!(saved["workflows"].as_array().unwrap().len(), 5, "{saved:#}");
    let deadline = Instant::now() + Duration::from_secs(30);
    let run = loop {
        let now = engine.schedules().unwrap();
        if let Some(run) = now["schedules"][0]["recent_runs"][0]["mission_id"].as_str() {
            break run.to_string();
        }
        assert!(Instant::now() < deadline, "{now:#}");
        thread::sleep(Duration::from_millis(200));
    };
    let detail = wait(&engine, &run, finished);
    assert_eq!(detail["mission"]["workflow_id"], "dw-flow2");
    assert_eq!(step(&detail, "bad")["attempts"][0]["agent"], "claude");
    assert!(flows.delete("flow2").unwrap_err().contains("예약"));
    engine
        .delete_schedule(saved["schedules"][0]["id"].as_str().unwrap())
        .unwrap();

    flows.delete("flow2").unwrap();
    let left = engine.schedules().unwrap();
    assert_eq!(left["workflows"].as_array().unwrap().len(), 4, "{left:#}");
    assert_eq!(flows.library().unwrap().workflows.len(), 2);

    results_wait_for_the_user(&flows, &repo, &home);
    a_failed_run_goes_on_from_the_node_that_failed(&flows, &repo);
    joined_workflows_follow_each_other(&flows, &engine, &repo);
    a_paused_run_takes_over_edits(&flows, &repo);
    ended_runs_are_kept_in_the_records(&flows, &home, &first, &second);
}

fn ended_runs_are_kept_in_the_records(flows: &Workflows, home: &Home, first: &str, asked: &str) {
    let store = Store::open(&SpaceDirs::new(&home.0, Space::Personal)).unwrap();
    let mut recorder = Recorder::new(&home.0, Space::Personal).unwrap();
    recorder.look(&store).unwrap();
    recorder.look(&store).unwrap();
    let of = |work: &str| {
        let query = Query {
            work: work.into(),
            ..Query::default()
        };
        store.find(&query).unwrap()
    };
    // Also of a workflow that was deleted.
    assert_eq!(of("workflow:flow2").entries.len(), 2);
    let ended = flows.all_runs().unwrap()["missions"]
        .as_array()
        .unwrap()
        .len();
    assert_eq!(of("").entries.len(), ended);
    let bots = store.bot_records().unwrap();
    assert_eq!((bots.len(), bots[0].bot.as_str()), (1, "bot1"));
    assert_eq!((bots[0].done, bots[0].failed), (1, 0));

    let run = |id: &str| store.past(&format!("run:{id}")).unwrap().run.unwrap();
    let kept = run(first);
    assert_eq!(kept.name, "만들고 검토");
    assert_eq!(kept.request, "빨리 해 줘");
    let names: Vec<_> = kept.nodes.iter().map(|node| node.name.as_str()).collect();
    assert_eq!(names, ["노드 plan", "노드 edit", "노드 review"]);
    let plan = &kept.nodes[0].attempts[0];
    assert_eq!(
        (plan.agent.as_str(), plan.effort.as_deref()),
        ("claude", Some("high"))
    );
    assert!(plan.ended >= plan.begun && plan.begun.is_some());
    assert_eq!(kept.nodes[2].after, ["노드 edit"]);
    assert!(kept.nodes[2].attempts[0].output.contains("ran: after"));
    let checks = kept.nodes[1].attempts[0].checks.as_array().unwrap();
    assert!(checks
        .iter()
        .any(|it| it["type"] == "command" && it["verdict"] == "pass"));

    let question = &run(asked).nodes[2].questions[0];
    assert_eq!(question.question, "어느 색?");
    assert_eq!(question.answer.as_deref(), Some("직접 답하기: 파랑"));

    // The parts of a run that was carried on are one entry, with every attempt.
    let carried = of("workflow:flow4").entries;
    assert_eq!(carried.len(), 1);
    let kept = run(carried[0].id.strip_prefix("run:").unwrap());
    assert_eq!(kept.status, "succeeded");
    assert_eq!(kept.nodes[0].attempts.len(), 2);
    assert_eq!(kept.nodes[0].review.as_ref().unwrap()["verdict"], "approve");
}

fn wait_for(flows: &Workflows, run: &str, status: &str) -> Value {
    let deadline = Instant::now() + Duration::from_secs(60);
    loop {
        let detail = flows.run_detail(run).unwrap();
        if detail["mission"]["status"] == status {
            return detail;
        }
        assert!(Instant::now() < deadline, "{status}: {detail:#}");
        thread::sleep(Duration::from_millis(200));
    }
}

fn statuses(detail: &Value) -> Vec<&str> {
    let steps = detail["steps"].as_array().unwrap();
    steps
        .iter()
        .map(|s| s["status"].as_str().unwrap())
        .collect()
}

fn last_attempt(detail: &Value, id: &str) -> String {
    let attempts = step(detail, id)["attempts"].as_array().unwrap();
    attempts.last().unwrap()["id"].as_str().unwrap().to_string()
}

fn results_wait_for_the_user(flows: &Workflows, repo: &Path, home: &Home) {
    let engine = Evoroute::new(&home.0, Space::Personal).unwrap();
    let mut edit = node("edit", Mode::Change, "$ echo one >> b.txt", &[]);
    edit.review = true;
    let mut flow = Workflow {
        id: "flow4".into(),
        name: "승인".into(),
        nodes: vec![
            edit,
            node("read", Mode::Ask, "읽기", &["edit"]),
            node("more", Mode::Change, "$ cat b.txt", &["read"]),
        ],
        given: Vec::new(),
        files: Vec::new(),
    };
    assert_eq!(flows.save(&flow).unwrap(), None);
    let run = start(flows, "flow4", repo, "전체 요청");
    let detail = wait_for(flows, &run, "waiting_review");
    assert_eq!(statuses(&detail), ["waiting_review", "pending", "pending"]);
    let listed = runs(&home.0, Space::Personal).unwrap();
    let attempt = last_attempt(&detail, "edit");
    assert_eq!(listed[0].id, format!("run:{attempt}"));
    assert_eq!(listed[0].turn, Turn::Answer);

    // Done again with the note, on top of the first change. That needs its own approval.
    assert!(flows.review(&run, &attempt, Verdict::Revise, " ").is_err());
    flows
        .review(&run, &attempt, Verdict::Revise, "한 줄 더")
        .unwrap();
    assert!(flows.review(&run, &attempt, Verdict::Approve, "").is_err());
    let detail = wait_for(flows, &run, "waiting_review");
    let again = last_attempt(&detail, "edit");
    assert_ne!(attempt, again);
    assert_eq!(
        step(&detail, "edit")["attempts"].as_array().unwrap().len(),
        2
    );
    let told = output(&engine, &detail, "edit");
    assert!(told.contains("# 사용자의 수정 지시\n한 줄 더"), "{told}");

    // Rejecting stops, and the user can still change their mind.
    flows.review(&run, &again, Verdict::Reject, "").unwrap();
    let detail = wait_for(flows, &run, "rejected");
    assert_eq!(statuses(&detail), ["rejected", "pending", "pending"]);

    // What has not started yet can be told something else.
    flow.nodes[2].prompt = "$ cat b.txt; echo edited".into();
    assert_eq!(flows.save(&flow).unwrap(), None);
    flows.review(&run, &again, Verdict::Approve, "").unwrap();
    let detail = wait_for(flows, &run, "succeeded");
    assert_eq!(statuses(&detail), ["succeeded"; 3]);
    let more = output(&engine, &detail, "more");
    assert!(more.contains("ran: one\none\nedited"), "{more}");
    let read = output(&engine, &detail, "read");
    assert!(read.contains("# 전체 요청\n전체 요청"), "{read}");
    assert!(
        read.contains("# 앞 노드 ‘노드 edit’의 결과\nargs:"),
        "{read}"
    );
    assert!(!repo.join("b.txt").exists());

    // The three parts are one run everywhere.
    let rows = flows.runs("flow4").unwrap();
    assert_eq!(rows["missions"].as_array().unwrap().len(), 1);
    assert_eq!(rows["missions"][0]["id"], run.as_str());
    assert_eq!(rows["missions"][0]["status"], "succeeded");
    let all = flows.all_runs().unwrap();
    let own = all["missions"].as_array().unwrap().iter();
    assert_eq!(
        own.filter(|row| row["workflow_id"] == "dw-flow4").count(),
        1
    );
    let offered = engine.schedules().unwrap();
    let mut offered = offered["workflows"].as_array().unwrap().iter();
    assert!(!offered.any(|row| row["id"].as_str().unwrap().contains("-r-")));
}

fn a_paused_run_takes_over_edits(flows: &Workflows, repo: &Path) {
    let mut flow = Workflow {
        id: "flow6".into(),
        name: "멈춤".into(),
        nodes: vec![
            node("make", Mode::Change, "$ sleep 2; echo x >> d.txt", &[]),
            node("end", Mode::Ask, "$ cat d.txt", &["make"]),
        ],
        given: Vec::new(),
        files: Vec::new(),
    };
    for edited in [false, true] {
        assert_eq!(flows.save(&flow).unwrap(), None);
        let run = start(flows, "flow6", repo, "");
        flows.pause(&run, true).unwrap();
        let detail = wait_for(flows, &run, "paused");
        // Paused before or while the first node ran.
        if detail["steps"][0]["status"] == "pending" {
            flows.pause(&run, false).unwrap();
            wait_for(flows, &run, "running");
            flows.pause(&run, true).unwrap();
            wait_for(flows, &run, "paused");
        }
        assert_eq!(
            flows.runs("flow6").unwrap()["missions"][0]["status"],
            "paused"
        );
        if edited {
            flow.nodes[1].prompt = "$ cat d.txt d.txt".into();
            assert_eq!(flows.save(&flow).unwrap(), None);
        }
        flows.pause(&run, false).unwrap();
        let detail = wait_for(flows, &run, "succeeded");
        let tries = |id| step(&detail, id)["attempts"].as_array().unwrap().len();
        assert_eq!([tries("make"), tries("end")], [1, 1]);
        assert_eq!(detail["mission"]["id"] == run.as_str(), !edited);
        assert_eq!(detail["graph"]["nodes"][1]["prompt"], flow.nodes[1].prompt);
    }
}

/// Goes on with the joined workflows, as the app's watcher does, until the run looks as wanted.
fn wait_joined(flows: &Workflows, run: &str, wanted: [Option<&str>; 3]) -> Value {
    let deadline = Instant::now() + Duration::from_secs(90);
    loop {
        flows.go_on_joined().unwrap();
        let shown = flows.joined_run(run).unwrap();
        let items = shown["items"].as_array().unwrap();
        if items.iter().map(|item| item["status"].as_str()).eq(wanted) {
            return shown;
        }
        assert!(Instant::now() < deadline, "{shown:#}");
        thread::sleep(Duration::from_millis(200));
    }
}

fn joined_workflows_follow_each_other(flows: &Workflows, engine: &Evoroute, repo: &Path) {
    let one = |id: &str, node: Node| Workflow {
        id: id.into(),
        name: format!("흐름 {id}"),
        nodes: vec![node],
        given: Vec::new(),
        files: Vec::new(),
    };
    let mut make = node(
        "n",
        Mode::Change,
        "$ echo joined-work > joined.txt; echo MADE-IT",
        &[],
    );
    make.review = true;
    flows.save(&one("make", make)).unwrap();
    flows
        .save(&one(
            "look",
            node("n", Mode::Ask, "$ cat gate-file joined.txt", &[]),
        ))
        .unwrap();
    flows
        .save(&one("tell", node("n", Mode::Ask, "정리", &[])))
        .unwrap();
    let member = |id: &str, after: &[&str]| Member {
        id: id.into(),
        after: after.iter().map(|id| id.to_string()).collect(),
        x: 0.0,
        y: 0.0,
    };
    let mut joined = Joined {
        id: "join1".into(),
        name: "한 줄".into(),
        items: vec![
            member("make", &[]),
            member("look", &["make"]),
            member("tell", &["make", "look"]),
        ],
    };
    assert_eq!(flows.save_joined(&joined).unwrap(), None);

    // A refused connection leaves what was saved.
    let good = joined.clone();
    joined.items[0].after.push("tell".into());
    assert!(flows.save_joined(&joined).unwrap_err().contains("서로의"));
    assert_eq!(flows.joined().unwrap()[0].joined, good);
    assert!(flows.delete("make").unwrap_err().contains("한 줄"));

    // Only an approved result goes on.
    let run = flows
        .start_joined("join1", &repo.display().to_string(), "전체 일")
        .unwrap();
    let shown = wait_joined(flows, &run.id, [Some("waiting_review"), None, None]);
    let first = shown["items"][0]["run"].as_str().unwrap().to_string();
    flows.go_on_joined().unwrap();
    assert!(flows.joined_run(&run.id).unwrap()["items"][1]["run"].is_null());
    assert_eq!(
        flows.runs("make").unwrap()["missions"][0]["id"],
        first.as_str()
    );
    let attempt = last_attempt(&flows.run_detail(&first).unwrap(), "n");
    flows
        .review(&first, &attempt, Verdict::Approve, "")
        .unwrap();

    // The next one fails, and the one after it waits until the user has carried it on.
    let shown = wait_joined(flows, &run.id, [Some("succeeded"), Some("failed"), None]);
    // It may have failed just after the last look.
    flows.go_on_joined().unwrap();
    assert_eq!(flows.joined_run(&run.id).unwrap()["settled"], true);
    assert!(!flows.go_on_joined().unwrap());
    let second = shown["items"][1]["run"].as_str().unwrap().to_string();
    let detail = flows.run_detail(&second).unwrap();
    let folder = detail["mission"]["inputs"]["folder"].as_str().unwrap();
    assert_eq!(
        fs::read_to_string(format!("{folder}/joined.txt")).unwrap(),
        "joined-work\n"
    );
    assert!(!repo.join("joined.txt").exists());
    flows
        .save(&one("look", node("n", Mode::Ask, "$ cat joined.txt", &[])))
        .unwrap();
    flows.resume(&second).unwrap();
    let shown = wait_joined(flows, &run.id, [Some("succeeded"); 3]);
    let said = |at: usize| {
        let id = shown["items"][at]["run"].as_str().unwrap();
        output(engine, &flows.run_detail(id).unwrap(), "n")
    };
    // What came before is also there after the retry.
    let look = said(1);
    assert!(look.contains("# 앞 워크플로우 ‘흐름 make’의 결과") && look.contains("ran: MADE-IT"));
    assert!(
        look.contains("ran: joined-work") && look.contains("전체 일"),
        "{look}"
    );
    let tell = said(2);
    assert!(
        tell.contains("‘흐름 make’") && tell.contains("‘흐름 look’의 결과"),
        "{tell}"
    );
    assert!(tell.contains("ran: joined-work"), "{tell}");

    // Held, the running one ends and no other starts. One that cannot start says so once.
    let run = flows
        .start_joined("join1", &repo.display().to_string(), "")
        .unwrap();
    flows.hold_joined(&run.id, true).unwrap();
    let shown = wait_joined(flows, &run.id, [Some("waiting_review"), None, None]);
    let first = shown["items"][0]["run"].as_str().unwrap().to_string();
    let attempt = last_attempt(&flows.run_detail(&first).unwrap(), "n");
    flows
        .review(&first, &attempt, Verdict::Approve, "")
        .unwrap();
    let shown = wait_joined(flows, &run.id, [Some("succeeded"), None, None]);
    assert!(shown["items"][1]["run"].is_null());
    let mut look = one("look", node("n", Mode::Ask, "보기", &[]));
    look.nodes[0].prompt.clear();
    flows.save(&look).unwrap();
    flows.hold_joined(&run.id, false).unwrap();
    let shown = flows.joined_run(&run.id).unwrap();
    assert!(shown["items"][1]["error"]["text"].is_string(), "{shown:#}");
    look.nodes[0].prompt = "보기".into();
    flows.save(&look).unwrap();
    flows.retry_joined(&run.id, "look").unwrap();
    wait_joined(flows, &run.id, [Some("succeeded"); 3]);
}

fn a_failed_run_goes_on_from_the_node_that_failed(flows: &Workflows, repo: &Path) {
    let mut flow = Workflow {
        id: "flow5".into(),
        name: "다시".into(),
        nodes: vec![
            node("make", Mode::Change, "$ echo x >> c.txt", &[]),
            node("fail", Mode::Ask, "$ cat missing.txt", &["make"]),
            node("end", Mode::Ask, "$ cat c.txt", &["fail"]),
        ],
        given: Vec::new(),
        files: Vec::new(),
    };
    assert_eq!(flows.save(&flow).unwrap(), None);
    let run = start(flows, "flow5", repo, "");
    let detail = wait_for(flows, &run, "failed");
    assert_eq!(detail["mission"]["resumable"], true);

    flow.nodes[1].prompt = "$ cat c.txt".into();
    assert_eq!(flows.save(&flow).unwrap(), None);
    flows.resume(&run).unwrap();
    assert!(flows.resume(&run).is_err(), "started twice");
    let detail = wait_for(flows, &run, "succeeded");
    assert_eq!(detail["mission"]["resumable"], false);
    // The finished node did not run again.
    assert_eq!(
        step(&detail, "make")["attempts"].as_array().unwrap().len(),
        1
    );
    assert_eq!(
        step(&detail, "fail")["attempts"].as_array().unwrap().len(),
        2
    );
    let fetched = detail["mission"]["workspace"].as_str().unwrap();
    assert_eq!(
        fs::read_to_string(Path::new(fetched).join("c.txt")).unwrap(),
        "x\n"
    );
}
