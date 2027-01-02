//! Talks to a stand-in secretary and lead, with the real Evoroute running the lead's workflows.
//! The stand-in checks what a real Claude Code cannot be made to do on demand: a plan that breaks
//! the rules, a sign-in that has ended, a question to the user.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use deskweave_lib::attachments::{self, Sent};
use deskweave_lib::attention::Turn as Whose;
use deskweave_lib::bots::{Bot, Knowledge, Limits};
use deskweave_lib::chain::Verdict;
use deskweave_lib::desk::{Action, Desk, From, Records, TaskState, TurnState};
use deskweave_lib::evoroute::{Evoroute, Mode};
use deskweave_lib::history::{Query, Recorder};
use deskweave_lib::lead::Status;
use deskweave_lib::records::{SendState, Span, Step, Store};
use deskweave_lib::review::{NewNote, Place, Side};
use deskweave_lib::slack::{ChannelAgent, Settings};
use deskweave_lib::space::{Space, SpaceDirs, EVOROUTE_PORTS};
use deskweave_lib::workflows::Workflows;

const AGENT: &str = r###"#!/usr/bin/env node
const { execSync } = require("node:child_process");
const fs = require("node:fs");
const args = process.argv.slice(2);
if (args[0] === "auth") { console.log(JSON.stringify({ loggedIn: true }, null, 2)); process.exit(0); }
if (args.includes("--input-format")) {
  console.log(JSON.stringify({ type: "control_response", response: { response: { rate_limits: { five_hour: { utilization: 5 } } } } }));
  process.exit(0);
}
const prompt = fs.readFileSync(0, "utf8");
const out = (result) => { console.log(JSON.stringify({ type: "result", subtype: "success", is_error: false, ...result })); process.exit(0); };
const role = args[args.indexOf("--system-prompt") + 1];
if (!args.includes("--json-schema")) {
  const own = prompt.split("\n\n# ")[0];
  let text = "";
  if (own === "ASK") {
    const answered = prompt.split("사용자 입력 응답(JSON): ")[1];
    if (answered) out({ result: answered });
    out({ result: JSON.stringify({ request_input: { title: "색", text: "어느 색?", options: [{ id: "red", label: "빨강" }] } }) });
  }
  for (const line of own.split("\n").filter((line) => line.startsWith("$ "))) {
    try { text += "ran: " + execSync(line.slice(2), { encoding: "utf8", stdio: "pipe" }); }
    catch (error) { out({ is_error: true, result: String(error.stderr) }); }
  }
  if (prompt.includes("# 맡은 역할")) text += args.join(" ") + "\nrole: " + prompt.split("# 맡은 역할\n")[1].split("\n\n# ")[0];
  out({ result: text + "\nasked: " + prompt.split("# 전체 요청")[1].split("# 사용자에게")[0] });
}
const answer = (structured_output) => out({ result: "", structured_output });
fs.appendFileSync(process.env.DESKWEAVE_ARTIFACTS + "/../calls.txt", JSON.stringify({ args, prompt, cwd: process.cwd() }) + "\n");
if (role.includes("비서입니다")) {
  const said = prompt.split("\n").filter((line) => /^\{"(files|from)"/.test(line)).map((line) => JSON.parse(line));
  const last = said.at(-1).text;
  if (last === "로그인" && !fs.existsSync(process.env.DESKWEAVE_ARTIFACTS + "/../signed-in")) out({ is_error: true, result: "Not logged in" });
  if (last.startsWith("전해")) {
    const [agent] = JSON.parse(prompt.split("# 채널 에이전트\n")[1].split("\n")[0]);
    answer({ reply: "썼습니다.", task: null, messages: [{ to: agent.to, text: agent.name + "에게 할 말" }] });
  }
  if (!last.startsWith("맡겨")) answer({ reply: said.length + "번째 말: " + last, task: null });
  const [project] = JSON.parse(prompt.split("\n")[1]);
  answer({ reply: "맡겼습니다.", task: { title: "a.txt 고치기", brief: "배경", constraints: ["조심"], exclusions: ["삭제"], folder: project } });
}
const again = prompt.includes("# 앞선 1회차");
const node = (id, mode, prompt, after = []) => ({ id, name: "노드 " + id, prompt, mode, level: "med", after, check: "" });
if (role.includes("계획을 만듭니다")) {
  const [bot] = JSON.parse(prompt.split("# 봇\n")[1].split("\n")[0]);
  if (prompt.includes("봇에게")) answer({ nodes: [{ ...node("own", prompt.includes("# 돌려받은 답") ? "ask" : "change", "일"), bot: bot.id }] });
  if (prompt.includes("물어봐")) answer({ nodes: [node("ask", "ask", "ASK")] });
  if (prompt.includes("멈췄다가")) answer({ nodes: [node("first", "ask", "$ sleep 3"), node("then", "ask", "$ echo old", ["first"])] });
  if (prompt.includes("느리게")) answer({ nodes: [node("slow", "ask", "$ sleep 60")] });
  if (prompt.includes('"lost_changes":"')) answer({ nodes: [node("edit", "change", "$ grep -q newer a.txt && echo after > a.txt")] });
  if (again) answer({ nodes: [node("look", "ask", "$ cat a.txt")] });
  if (!prompt.includes("# 돌려받은 답")) answer({ nodes: [node("edit", "change", "x", ["edit"])] });
  answer({ nodes: [{ ...node("edit", "change", "$ echo after > a.txt"), check: "mkdir left && touch left/over && grep -q after a.txt" }, node("read", "ask", "$ cat a.txt", ["edit"])] });
}
const { comments: commented = [] } = JSON.parse(prompt.split(/# 앞선 \d+회차\n/).at(-1).match(/^\{.*/)?.[0] ?? "{}");
const report = (status, feedback) => ({
  status, feedback, conclusion: "바꿨습니다", artifact: { title: "결과/../보고", body: prompt },
  verification: [{ what: "a.txt", criterion: "after", result: fs.existsSync("a.txt") ? fs.readFileSync("a.txt", "utf8") : "" }], next: "없음", limits: ["Mac"],
  ...(args[args.indexOf("--json-schema") + 1].includes('"addressed"') && { addressed: commented.map(({ number }) => ({ number, done: true, how: "고쳤습니다" })) }),
});
if (again) answer(report("done", null));
answer(report("needs_feedback", { question: "어느 쪽?", options: [{ label: "A", consequence: "a" }], blocks: "마무리" }));
"###;

struct Home(PathBuf);

impl Home {
    fn new() -> Self {
        let path = PathBuf::from(format!("/tmp/dw-d-{}", std::process::id()));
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
        std::env::set_var(EVOROUTE_PORTS, "17841");
        std::env::set_var("SHELL", "/bin/bash");
        std::env::set_var(EVOROUTE_PORTS, "17831");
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

fn git(folder: &Path, args: &[&str]) {
    let output = Command::new("git")
        .args(["-c", "user.name=t", "-c", "user.email=t@localhost"])
        .args(args)
        .current_dir(folder)
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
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
fn an_instruction_goes_from_the_secretary_to_a_result_and_a_question_does_not() {
    let home = Home::new();
    let dirs = SpaceDirs::new(&home.0, Space::Personal);
    dirs.prepare(&SpaceDirs::new(&home.0, Space::Work)).unwrap();
    let repo = dirs.root.join("repo");
    fs::create_dir(&repo).unwrap();
    fs::write(repo.join("a.txt"), "before\n").unwrap();
    git(&repo, &["init", "-q"]);
    git(&repo, &["add", "."]);
    git(&repo, &["commit", "-qm", "first"]);

    let records = Arc::new(Store::open(&dirs).unwrap());
    let open = || Desk::open(&home.0, Space::Personal, records.clone(), || {}).unwrap();
    let desk = open();
    let settled = || {
        until(|| {
            let turns = desk.chat().unwrap().turns;
            let waits = turns.iter().any(|turn| turn.state == TurnState::Waiting);
            (!waits).then_some(turns)
        })
    };
    let ended = |desk: &Desk, id: &str| {
        until(|| {
            let tasks = desk.chat().unwrap().tasks;
            let task = tasks.into_iter().find(|task| task.id == id).unwrap();
            let open = matches!(task.state, TaskState::Waiting | TaskState::Running);
            (!open).then_some(task)
        })
    };
    // What the user is told outside the page about one task.
    let told = |desk: &Desk, id: &str| {
        let mut items = desk.news().unwrap().items.into_iter();
        let item = items.find(|item| item.open.params["task"] == id);
        item.map(|item| (item.turn, item.detail.unwrap_or_default()))
    };
    let last_task = || records.tasks().unwrap().last().unwrap().clone();

    // A question is answered, once per request, in the order asked, and starts no lead.
    desk.say("r1", "안녕?").unwrap();
    desk.say("r1", "안녕?").unwrap();
    desk.say("r2", "또?").unwrap();
    let turns = settled();
    assert_eq!(turns.len(), 4, "{turns:#?}");
    assert_eq!(turns[2].text, "1번째 말: 안녕?");
    assert_eq!(turns[3].text, "3번째 말: 또?");
    assert!(records.tasks().unwrap().is_empty());
    until(|| desk.chat().unwrap().secretary.ready.then_some(()));

    // A message to an agent outside is kept for the user, together with the answer.
    let mut slack = Settings {
        enabled: true,
        ..Settings::default()
    };
    slack.set_agent(ChannelAgent {
        id: "U1".into(),
        name: "Pickle".into(),
        channel: "C1".into(),
        automatic: false,
        good_at: String::new(),
    });
    slack.save(&dirs.settings).unwrap();
    desk.say("r2b", "전해 줘").unwrap();
    let answer = settled().last().unwrap().id.clone();
    let send = desk.chat().unwrap().sends.pop().unwrap();
    assert_eq!(send.turn, Some(answer));
    assert_eq!((send.channel.as_str(), send.agent.as_str()), ("C1", "U1"));
    assert_eq!(send.text, "Pickle에게 할 말");
    assert_eq!(send.state, SendState::New);
    let wait = Step::to(SendState::Feedback);
    records.step_send(&send.id, &[send.state], &wait).unwrap();
    desk.announce();
    let news = desk.news().unwrap().items;
    assert_eq!(news[0].open.kind, "send");
    assert_eq!(news[0].turn, Whose::Answer);

    // A failed call keeps the words, and the next try answers them.
    let failed = desk.say("r3", "로그인").unwrap();
    let turns = settled();
    let turn = turns.iter().find(|turn| turn.id == failed.id).unwrap();
    assert_eq!(turn.state, TurnState::Failed);
    assert!(turn.error.as_ref().unwrap().contains("Not logged in"));
    fs::write(dirs.root.join("signed-in"), "").unwrap();
    desk.say_again(&failed.id).unwrap();
    assert_eq!(settled().last().unwrap().from, From::Secretary);
    assert!(desk.say_again(&failed.id).is_err());

    // An instruction becomes a workflow. The stand-in's first plan goes in a circle and is refused.
    // What the user attached goes along to everybody who works on it.
    let file = attachments::keep(&dirs, "메모 1.txt", "붙인 글".as_bytes()).unwrap();
    let sent = Sent {
        id: file,
        name: "메모 1.txt".into(),
    };
    let files = attachments::find(&dirs, vec![sent]).unwrap();
    let file = files[0].path.display().to_string();
    desk.say_in(None, "r4", "맡겨: 원문 그대로", files).unwrap();
    let id = settled().last().unwrap().task.clone().unwrap();
    let task = ended(&desk, &id);
    assert_eq!(task.state, TaskState::Feedback, "{task:#?}");
    assert_eq!(task.instruction, "맡겨: 원문 그대로");
    assert_eq!(task.folder.as_deref(), repo.to_str());
    let result = task.result.unwrap();
    assert_eq!(result.status, Status::NeedsFeedback);
    assert_eq!(told(&desk, &id), Some((Whose::Answer, "어느 쪽?".into())));
    assert!(desk.news().unwrap().workflows.contains(&format!("{id}r1")));
    assert_eq!(result.verification[0].result, "after\n");
    let written = dirs.artifacts.join(result.artifact.path);
    assert_eq!(written.parent().unwrap(), dirs.artifacts);
    let written = fs::read_to_string(written).unwrap();
    for part in ["ran: after", "원문 그대로", "- 조심", "하지 않을 것", &file] {
        assert!(written.contains(part), "{part}: {written}");
    }
    assert_eq!(fs::read_to_string(repo.join("a.txt")).unwrap(), "before\n");
    let calls = fs::read_to_string(dirs.root.join("calls.txt")).unwrap();
    let opened = format!("\"--add-dir\",\"{}\"", dirs.attachments.display());
    let about_it: Vec<&str> = calls.lines().filter(|it| it.contains(&file)).collect();
    // The secretary, two plans and the report.
    assert_eq!(about_it.len(), 4);
    assert!(about_it.iter().all(|call| call.contains(&opened)));
    let flow = last_task().passes[0].workflow.clone().unwrap();
    let flow = fs::read_to_string(dirs.workflows.join(format!("{flow}.json"))).unwrap();
    assert!(flow.contains(&file), "{flow}");

    // A comment on a part of the result is kept with it, and is no news to the user.
    let note = |start, end, text: &str| NewNote {
        start,
        end,
        passage: "결과/../보고".into(),
        text: text.into(),
        code: None,
    };
    let updated = last_task().updated;
    let shown = desk.versions(&id).unwrap().pop().unwrap();
    assert_eq!((shown.number, shown.text), (1, written));
    desk.add_note(&id, 1, note(0, 1, "지울 말")).unwrap();
    desk.add_note(&id, 1, note(0, 1, "제목을 짧게")).unwrap();
    for wrong in [note(0, 1, " "), note(1, 1, "a"), note(0, 9999, "a")] {
        assert!(desk.add_note(&id, 1, wrong).is_err());
    }
    // Also on lines of the changed code, but only of files that the task changed.
    let on_code = |path: &str, from| NewNote {
        passage: "-before\n+after".into(),
        text: "더 짧게".into(),
        code: Some(Place {
            path: path.into(),
            side: Side::New,
            from,
            to: 1,
        }),
        ..NewNote::default()
    };
    desk.add_note(&id, 1, on_code("a.txt", 1)).unwrap();
    assert!(desk.add_note(&id, 1, on_code("b.txt", 1)).is_err());
    assert!(desk.add_note(&id, 1, on_code("a.txt", 2)).is_err());
    let first = desk.versions(&id).unwrap()[0].notes[0].id.clone();
    desk.remove_note(&id, 1, &first).unwrap();
    assert_eq!(last_task().updated, updated);
    let events = records.events(&Span::default()).unwrap();
    assert!(events
        .iter()
        .any(|event| event.kind == "pass.notes" && event.body.to_string().contains("지울 말")));

    // The answer starts a second pass that knows the first one and works on its copy.
    assert!(desk.remark(&id, Action::Answer, " ").is_err());
    desk.remark(&id, Action::Answer, "A로").unwrap();
    assert_eq!(told(&desk, &id), None);
    assert!(desk.remark(&id, Action::Approve, "").is_err());
    let task = ended(&desk, &id);
    // Done, but the first pass's changes wait for the user.
    assert_eq!(task.state, TaskState::Feedback, "{task:#?}");
    let result = task.result.unwrap();
    assert_eq!((result.status, result.changes), (Status::Done, true));
    assert_eq!(result.verification[0].result, "after\n");
    let calls = fs::read_to_string(dirs.root.join("calls.txt")).unwrap();
    assert!(calls.contains(r#"\"feedback\":\"A로\""#), "{calls}");

    // It knows the comment as well and says what became of it. The first version stays as it was.
    assert!(calls.contains(r#"\"comment\":\"제목을 짧게\""#), "{calls}");
    assert!(
        calls.contains(r#"\"code\":{\"from\":1,\"path\":\"a.txt\",\"side\":\"new\",\"to\":1}"#),
        "{calls}"
    );
    assert!(!calls.contains("지울 말"), "{calls}");
    let versions = desk.versions(&id).unwrap();
    assert_eq!(versions.len(), 2);
    assert_eq!(versions[0].notes[0].text, "제목을 짧게");
    assert_eq!(versions[0].remark.as_ref().unwrap().comment, "A로");
    assert_eq!(versions[1].addressed[0].how, "고쳤습니다");
    assert_eq!((versions[0].open, versions[1].open), (false, true));
    assert!(desk.add_note(&id, 1, note(0, 1, "늦은 말")).is_err());

    // The app closed after the run had ended and before the report. The next start writes it.
    let run = last_task().passes[1].run.clone();
    rusqlite::Connection::open(dirs.records.join("records.db"))
        .unwrap()
        .execute_batch(
            "DROP TRIGGER outcomes_stay;
             DELETE FROM outcomes WHERE number = 2 AND name IN ('commit', 'report');
             UPDATE tasks SET state = 'running', stage = 'reporting';",
        )
        .unwrap();
    let again = open();
    assert_eq!(ended(&again, &id).state, TaskState::Feedback);
    assert_eq!(last_task().passes[1].run, run);

    // It closed after Evoroute had begun the run and before its ID was kept. Trying again finds that
    // run and does not start a second one.
    rusqlite::Connection::open(dirs.records.join("records.db"))
        .unwrap()
        .execute_batch(
            "DELETE FROM outcomes WHERE number = 2 AND name IN ('run', 'commit', 'report');
             UPDATE tasks SET state = 'running', stage = 'running';",
        )
        .unwrap();
    let again = open();
    assert_eq!(ended(&again, &id).state, TaskState::Failed);
    again.retry(&id).unwrap();
    assert_eq!(ended(&again, &id).state, TaskState::Feedback);
    assert_eq!(last_task().passes[1].run, run);
    let flows = Workflows::new(Evoroute::new(&home.0, Space::Personal).unwrap());
    let runs = flows.runs(&format!("{id}r2")).unwrap();
    assert_eq!(runs["missions"].as_array().unwrap().len(), 1);
    let view = desk.chat().unwrap().tasks.pop().unwrap();
    assert_eq!(view.workflows, [format!("{id}r1"), format!("{id}r2")]);

    // The original changed meanwhile, so nothing is applied, and a revision starts from it again.
    assert_eq!(desk.changes(&id).unwrap().files.len(), 1);
    assert!(desk
        .patch(&id, "a.txt", None)
        .unwrap()
        .text
        .contains("+after"));
    fs::write(repo.join("a.txt"), "newer\n").unwrap();
    git(&repo, &["commit", "-qam", "newer"]);
    let problem = desk.remark(&id, Action::Approve, "").unwrap_err();
    assert!(problem.contains("a.txt"), "{problem}");
    let task = ended(&desk, &id);
    assert_eq!(
        (task.state, task.error),
        (TaskState::Feedback, Some(problem))
    );
    // Comments alone say enough for a revision.
    assert!(desk.remark(&id, Action::Revise, "").is_err());
    desk.add_note(&id, 2, note(0, 1, "다시")).unwrap();
    desk.remark(&id, Action::Revise, "").unwrap();
    let task = ended(&desk, &id);
    assert_eq!(task.state, TaskState::Feedback, "{task:#?}");
    let calls = fs::read_to_string(dirs.root.join("calls.txt")).unwrap();
    assert!(
        calls.contains(r#"\"lost_changes\":\"diff --git a/a.txt"#),
        "{calls}"
    );
    desk.remark(&id, Action::Approve, "").unwrap();
    let task = ended(&desk, &id);
    assert_eq!(task.state, TaskState::Done, "{task:#?}");
    assert!(task.result.unwrap().applied.is_some());
    assert_eq!(fs::read_to_string(repo.join("a.txt")).unwrap(), "after\n");

    // Each pass is found with the run that belongs to it, and the runs are not listed again.
    let mut recorder = Recorder::new(&home.0, Space::Personal).unwrap();
    recorder.look(&records).unwrap();
    let found = records.find(&Query::default()).unwrap().entries;
    assert_eq!(found.len(), last_task().passes.len(), "{found:#?}");
    let past = records.past(&format!("pass:{id}:1")).unwrap();
    let nodes = past.run.unwrap().nodes;
    assert_eq!(nodes.len(), 2);
    assert!(nodes[1].attempts[0].output.contains("ran: after"));
    assert_eq!(past.remark.unwrap().comment, "A로");

    // A node's own question makes the task wait for the user, with no result yet.
    desk.say("r6", "맡겨: 물어봐").unwrap();
    let id = settled().last().unwrap().task.clone().unwrap();
    let task = ended(&desk, &id);
    assert_eq!(task.state, TaskState::Feedback, "{task:#?}");
    // The run tells of that question.
    assert_eq!(told(&desk, &id), None);
    assert!(task.result.is_none() && desk.remark(&id, Action::Approve, "").is_err());
    let flows = Workflows::new(Evoroute::new(&home.0, Space::Personal).unwrap());
    let questions = flows.questions().unwrap();
    let question = questions["interactions"][0]["id"].as_str().unwrap();
    flows.answer(question, "red", "").unwrap();
    until(|| last_task().passes[0].report.clone());
    assert_eq!(ended(&desk, &id).state, TaskState::Feedback);
    desk.remark(&id, Action::Reject, "").unwrap();
    assert_eq!(ended(&desk, &id).state, TaskState::Failed);

    // A bot gets its instructions and limits, and its result waits for the user if it has to. The
    // stand-in first gives it a change, which this bot may not make.
    let bot = Bot {
        id: "bot1".into(),
        name: "검토자".into(),
        description: "검토".into(),
        instructions: "꼼꼼히 읽는다".into(),
        choice: None,
        mode: Mode::Ask,
        review: true,
        limits: Limits {
            commands: vec!["git commit".into()],
            max_turns: Some(7),
            ..Limits::default()
        },
        hooks: Vec::new(),
        max_minutes: Some(5),
        paused: false,
        knows: Knowledge::default(),
        mcp: Vec::new(),
        ignored: Vec::new(),
    };
    assert_eq!(flows.save_bot(&bot).unwrap(), None);
    desk.say("r8", "맡겨: 봇에게").unwrap();
    let id = settled().last().unwrap().task.clone().unwrap();
    let task = ended(&desk, &id);
    assert!(
        task.state == TaskState::Feedback && task.result.is_none(),
        "{task:#?}"
    );
    let run = last_task().passes[0].run.clone().unwrap();
    let detail = flows.run_detail(&run).unwrap();
    assert_eq!(detail["graph"]["nodes"][0]["bot"]["name"], "검토자");
    let attempt = detail["mission"]["reviews"][0]["attempt"].as_str().unwrap();
    flows.review(&run, attempt, Verdict::Approve, "").unwrap();
    until(|| last_task().passes[0].report.clone());
    let task = ended(&desk, &id);
    let written = dirs.artifacts.join(task.result.unwrap().artifact.path);
    let written = fs::read_to_string(written).unwrap();
    for part in [
        "--max-turns 7",
        "Bash(git commit*)",
        "role: 당신은 ‘검토자’입니다.",
    ] {
        assert!(written.contains(part), "{part}: {written}");
    }
    // Finished work does not keep a bot from being deleted, and still shows who did it.
    flows.delete_bot("bot1").unwrap();
    assert!(flows.bots().unwrap().bots.is_empty());
    let detail = flows.run_detail(&run).unwrap();
    assert_eq!(detail["graph"]["nodes"][0]["bot"]["name"], "검토자");

    // Edits during a pause lead to a new Evoroute run, and the task follows it.
    desk.say("r7", "맡겨: 멈췄다가").unwrap();
    let id = settled().last().unwrap().task.clone().unwrap();
    let run = until(|| last_task().passes[0].run.clone());
    let detail = || flows.run_detail(&run).unwrap();
    until(|| (detail()["steps"][0]["status"] == "running").then_some(()));
    flows.pause(&run, true).unwrap();
    until(|| (detail()["mission"]["status"] == "paused").then_some(()));
    let flow = last_task().passes[0].workflow.clone().unwrap();
    let mut saved = flows.library().unwrap().workflows.into_iter();
    let mut flow = saved.find(|other| other.id == flow).unwrap();
    flow.nodes[1].prompt = "$ echo new".into();
    assert_eq!(flows.save(&flow).unwrap(), None);
    flows.pause(&run, false).unwrap();
    let task = ended(&desk, &id);
    assert_eq!(task.state, TaskState::Feedback, "{task:#?}");
    let written = dirs.artifacts.join(task.result.unwrap().artifact.path);
    assert!(fs::read_to_string(written).unwrap().contains("ran: new"));

    // Stopping ends the run and nothing starts by itself. Trying again is a new pass.
    desk.say("r5", "맡겨: 느리게").unwrap();
    let id = settled().last().unwrap().task.clone().unwrap();
    until(|| last_task().passes[0].run.clone());
    desk.cancel(&id).unwrap();
    let task = ended(&desk, &id);
    assert_eq!(task.state, TaskState::Failed);
    assert_eq!(task.error.as_deref(), Some("중단했습니다."));
    assert_eq!(told(&desk, &id), None);
    assert!(task.result.is_none());
    desk.retry(&id).unwrap();
    until(|| last_task().passes.get(1)?.run.clone());

    // What was under way without a run is not started again by itself.
    let mut task = last_task();
    task.id = "t0".into();
    task.passes.truncate(1);
    (task.passes[0].run, task.passes[0].remark) = (None, None);
    let mut turn = desk.chat().unwrap().turns.pop().unwrap();
    (turn.id, turn.from, turn.state) = ("c0".into(), From::User, TurnState::Waiting);
    turn.task = None;
    records.say("r0", turn.clone()).unwrap();
    (turn.id, turn.from, turn.state) = ("c00".into(), From::Secretary, TurnState::Done);
    turn.task = Some("t0".into());
    records.reply("c0", &turn, Some(&task), &[]).unwrap();
    desk.cancel(&id).unwrap();
    ended(&desk, &id);
    let again = open();
    let task = ended(&again, "t0");
    assert_eq!(task.state, TaskState::Failed);
    assert!(task.error.unwrap().contains("앱이 꺼져"));
    assert_eq!(
        told(&again, "t0"),
        Some((Whose::Done, "실패했습니다.".into()))
    );
}
