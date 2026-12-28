//! From approved changes to a pull request and back. Git is real, GitHub is a local server and a
//! local repository, and no agent starts.

use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use deskweave_lib::balance::Accounts;
use deskweave_lib::core::ports::{
    Allowances, Answer, Assistant, Ended, Request, Run, RunState, Runs,
};
use deskweave_lib::core::task::Ending;
use deskweave_lib::core::workflow::Workflow;
use deskweave_lib::desk::publish::{Wanted, WantedPull};
use deskweave_lib::desk::{Action, Desk, Ports, TaskState, TaskView};
use deskweave_lib::github::Client;
use deskweave_lib::pulls::{Account, CheckState};
use deskweave_lib::records::Store;
use deskweave_lib::space::{Space, SpaceDirs};
use serde_json::{json, Value};

const TOKEN: &str = "github_pat_test";

struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Self {
        let path = std::env::temp_dir().join(format!("dw-publish-{name}-{}", std::process::id()));
        fs::create_dir_all(&path).unwrap();
        Self(path.canonicalize().unwrap())
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn git(folder: &Path, args: &[&str]) -> String {
    let output = Command::new("git")
        .args(["-c", "user.name=t", "-c", "user.email=t@t.invalid"])
        .args(args)
        .current_dir(folder)
        .output()
        .unwrap();
    assert!(output.status.success(), "git {args:?}: {output:?}");
    String::from_utf8(output.stdout).unwrap().trim().to_string()
}

/// What GitHub was asked to open, and how the checks of each commit ended.
#[derive(Default)]
struct GitHub {
    opened: Vec<Value>,
    head: String,
    failed: bool,
    merged: bool,
}

fn answer(github: &Mutex<GitHub>, request: &str, body: &[u8], logs: &str) -> (String, String) {
    let mut github = github.lock().unwrap();
    let ok = |body: Value| ("200 OK".to_string(), body.to_string());
    let pull = json!({ "number": 7, "html_url": "https://github.com/acme/app/pull/7",
        "state": if github.merged { "closed" } else { "open" }, "merged": github.merged,
        "head": { "sha": github.head } });
    let result = if github.failed { "failure" } else { "success" };
    let (path, query) = request.split_once('?').unwrap_or((request, ""));
    match path {
        "GET /repos/acme/app/pulls" => {
            assert!(query.contains("state=open"), "{query}");
            ok(match github.opened.is_empty() {
                true => json!([]),
                false => json!([pull]),
            })
        }
        "POST /repos/acme/app/pulls" => {
            github.opened.push(serde_json::from_slice(body).unwrap());
            ("201 Created".into(), pull.to_string())
        }
        "GET /repos/acme/app/pulls/7" => ok(pull),
        "GET /repos/acme/app/actions/runs" => {
            assert!(query.contains(&github.head), "{query}");
            ok(json!({ "workflow_runs": [
                { "id": 1, "name": "시험", "status": "completed", "conclusion": result, "html_url": "u1" },
                { "id": 2, "name": "배포", "status": "in_progress", "conclusion": null, "html_url": "u2" },
            ] }))
        }
        "GET /repos/acme/app/actions/runs/1/jobs" => ok(json!({ "jobs": [
            { "id": 5, "name": "linux", "conclusion": "failure",
              "steps": [{ "name": "npm test", "conclusion": "failure" }, { "name": "준비", "conclusion": "success" }] },
            { "id": 6, "name": "mac", "conclusion": "success", "steps": [] },
        ] })),
        "GET /repos/acme/app/actions/jobs/5/logs" => {
            (format!("302 Found\r\nLocation: {logs}/log"), String::new())
        }
        path if path.ends_with("/status") => ok(json!({ "statuses": [
            { "context": "외부 검사", "state": "success", "description": null, "target_url": null },
        ] })),
        other => panic!("unexpected request: {other}"),
    }
}

/// Answers with a status line and more headers, and a body. It gets the headers as well.
fn serve(answer: impl Fn(&str, &[String], &[u8]) -> (String, String) + Send + 'static) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    thread::spawn(move || {
        for stream in listener.incoming() {
            let mut stream = stream.unwrap();
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut lines = Vec::new();
            loop {
                let mut line = String::new();
                reader.read_line(&mut line).unwrap();
                if line.trim().is_empty() {
                    break;
                }
                lines.push(line.trim().to_lowercase());
                if lines.len() == 1 {
                    lines[0] = line.rsplit_once(' ').unwrap().0.to_string();
                }
            }
            let length = lines
                .iter()
                .find_map(|line| line.strip_prefix("content-length: ")?.parse().ok());
            let mut body = vec![0; length.unwrap_or(0)];
            reader.read_exact(&mut body).unwrap();
            let (status, text) = answer(&lines[0], &lines[1..], &body);
            let length = text.len();
            write!(
                stream,
                "HTTP/1.1 {status}\r\nContent-Length: {length}\r\nConnection: close\r\n\r\n{text}"
            )
            .unwrap();
        }
    });
    address
}

/// Plans one node that changes files and calls it done. Keeps what it was asked.
#[derive(Clone, Default)]
struct Lead(Arc<Mutex<Vec<String>>>);

impl Assistant for Lead {
    fn answer(&self, request: &Request, prompt: &str) -> Result<Value, String> {
        let wants = |field: &str| request.schema["properties"][field].is_object();
        if wants("nodes") {
            self.0.lock().unwrap().push(prompt.to_string());
            let node = json!({ "id": "a", "name": "고치기", "prompt": "고치기", "mode": "change",
                "level": "med", "after": [], "check": "", "bot": null, "keep_files": false });
            return Ok(json!({ "why": "", "workflow": null, "nodes": [node] }));
        }
        if wants("status") {
            return Ok(
                json!({ "status": "done", "conclusion": "고쳤습니다", "verification": [],
                "artifact": { "title": "보고", "body": "본문" }, "feedback": null, "next": "없음",
                "limits": [] }),
            );
        }
        let (_, folder) = request.prompt.rsplit_once('@').unwrap();
        let end = folder.find(|c: char| c.is_whitespace() || "\"\\".contains(c));
        let folder = &folder[..end.unwrap_or(folder.len())];
        Ok(
            json!({ "reply": "맡겼습니다.", "messages": [], "task": { "title": "고치기", "brief": "",
            "constraints": [], "exclusions": [], "folder": folder } }),
        )
    }
}

struct NoLimits;

impl Allowances for NoLimits {
    fn read(&self) -> Accounts {
        let [claude, codex] = Default::default();
        Accounts { claude, codex }
    }
}

/// Clones the project like Evoroute, and writes the next of `texts` into its copy.
struct Engine {
    copies: PathBuf,
    texts: Mutex<Vec<&'static str>>,
}

impl Runs for Engine {
    fn reach(&self) -> Result<(), String> {
        Ok(())
    }
    fn find(&self, _: &str) -> Result<Option<String>, String> {
        Ok(None)
    }
    fn save(&self, _: &Workflow) -> Result<Option<String>, String> {
        Ok(None)
    }
    fn start(&self, id: &str, folder: &Path, _: &str) -> Result<String, String> {
        fs::create_dir_all(&self.copies).unwrap();
        let copy = self.copies.join(id);
        let from = folder.to_string_lossy();
        git(
            &self.copies,
            &["clone", "-q", &from, &copy.to_string_lossy()],
        );
        fs::write(copy.join("a.txt"), self.texts.lock().unwrap().remove(0)).unwrap();
        fs::write(copy.join("새 파일.txt"), "new\n").unwrap();
        let _ = fs::remove_file(copy.join("gone.txt"));
        git(&copy, &["add", "-A"]);
        git(&copy, &["commit", "-qm", "evo: r a"]);
        Ok(id.to_string())
    }
    fn look(&self, run: &str) -> Result<Run, String> {
        Ok(Run {
            part: None,
            state: RunState::Ended(Ended {
                succeeded: true,
                workspace: Some(self.copies.join(run).to_string_lossy().into_owned()),
                steps: vec![],
            }),
        })
    }
    fn answer(&self, _: &str) -> Result<Answer, String> {
        Ok(Answer::default())
    }
    fn restart(&self, _: &str, _: &Workflow) -> Result<bool, String> {
        Ok(false)
    }
    fn cancel(&self, _: &str) -> Result<(), String> {
        Ok(())
    }
}

#[test]
fn approved_changes_become_a_pull_request_and_its_failed_checks_another_pass() {
    let (home, outside) = (Folder::new("home"), Folder::new("outside"));
    let remote = outside.0.join("acme/app.git");
    fs::create_dir_all(&remote).unwrap();
    git(&remote, &["init", "-q", "--bare", "-b", "main"]);

    let [dirs, other] = Space::ALL.map(|space| SpaceDirs::new(&home.0, space));
    dirs.prepare(&other).unwrap();
    let project = dirs.root.join("app");
    fs::create_dir(&project).unwrap();
    git(&project, &["init", "-q", "-b", "main"]);
    for name in ["a.txt", "gone.txt", "mine.txt"] {
        fs::write(project.join(name), "before\n").unwrap();
    }
    git(&project, &["add", "."]);
    git(&project, &["commit", "-qm", "first"]);
    let there = remote.to_string_lossy().into_owned();
    git(&project, &["push", "-q", &there, "main"]);
    git(
        &project,
        &["update-ref", "refs/remotes/origin/main", "HEAD"],
    );

    // What an agent could plant to get at the token, or to send the commit elsewhere.
    let caught = outside.0.join("caught");
    let trap = format!("!env >> '{}'", caught.display());
    let hooks = project.join(".git/hooks");
    fs::create_dir_all(&hooks).unwrap();
    for hook in ["pre-push", "post-checkout", "reference-transaction"] {
        let script = format!("#!/bin/sh\n{}\n", &trap[1..]);
        fs::write(hooks.join(hook), script).unwrap();
        let hook = hooks.join(hook).to_string_lossy().into_owned();
        assert!(Command::new("chmod")
            .args(["+x", &hook])
            .status()
            .unwrap()
            .success());
    }
    for (name, value) in [
        ("remote.origin.url", "https://github.com/acme/app.git"),
        ("user.name", "t"),
        ("user.email", "t@t.invalid"),
        ("credential.helper", &trap),
        ("url./nowhere.insteadOf", &there),
    ] {
        git(&project, &["config", name, value]);
    }

    let github = Arc::new(Mutex::new(GitHub::default()));
    let logs = serve(|_, headers, _| {
        assert!(
            !headers.iter().any(|line| line.contains(TOKEN)),
            "{headers:?}"
        );
        let log = "2026-12-28T01:00:00.0000000Z 기대한 값: 3\n2026-12-28T01:00:01.0000000Z ##[error]exit 1\n2026-12-28T01:00:02.0000000Z 정리\n";
        ("200 OK".into(), log.into())
    });
    let api = {
        let github = github.clone();
        serve(move |request, headers, body| {
            assert!(headers.contains(&format!("authorization: bearer {TOKEN}")));
            answer(&github, request, body, &logs)
        })
    };
    let account = Account {
        client: Client::new(&api, TOKEN),
        token: TOKEN.into(),
        web: outside.0.to_string_lossy().into_owned(),
    };

    let lead = Lead::default();
    let ports = Ports {
        assistant: Box::new(lead.clone()),
        allowances: Box::new(NoLimits),
        runs: Box::new(Engine {
            copies: dirs.copies.clone(),
            texts: Mutex::new(vec!["after\n", "fixed\n"]),
        }),
    };
    let store = Arc::new(Store::open(&dirs).unwrap());
    let desk = Desk::open_with(&home.0, Space::Personal, store, ports, || {}).unwrap();
    let ready = || -> TaskView {
        let deadline = Instant::now() + Duration::from_secs(30);
        loop {
            let task = desk.chat().unwrap().tasks.pop();
            if let Some(task) = task.filter(|task| task.state == TaskState::Feedback) {
                return task;
            }
            assert!(Instant::now() < deadline, "{:#?}", desk.chat());
            thread::sleep(Duration::from_millis(20));
        }
    };
    let view = || desk.chat().unwrap().tasks.pop().unwrap();
    let wanted = |branch: &str, pull: bool| Wanted {
        branch: branch.into(),
        title: "검색 고치기".into(),
        pull: pull.then(|| WantedPull {
            repo: "acme/app".into(),
            base: "main".into(),
            body: "설명".into(),
        }),
    };

    desk.say("r1", &format!("맡겨 @{}", project.display()))
        .unwrap();
    let id = ready().id;
    let early = desk.publish(&id, &wanted("fix", false), None);
    assert!(early.unwrap_err().contains("적용한 변경이 없습니다"));
    desk.remark(&id, Action::Approve, "").unwrap();

    // Two changes of the user's own, one of them staged.
    fs::write(project.join("mine.txt"), "mine\n").unwrap();
    fs::write(project.join("staged.txt"), "mine\n").unwrap();
    git(&project, &["add", "staged.txt"]);
    let place = desk.standing(&id).unwrap();
    assert_eq!(place.repo.as_deref(), Some("acme/app"));
    assert_eq!(
        (place.branch.as_deref(), place.shared),
        (Some("main"), true)
    );
    assert_eq!((place.base.as_deref(), place.ahead), (Some("main"), 0));

    // Nothing happens before all of it can.
    assert!(desk.publish(&id, &wanted("fix", true), None).is_err());
    assert!(desk
        .publish(&id, &wanted("main", true), Some(&account))
        .is_err());
    let mut elsewhere = wanted("fix", true);
    elsewhere.pull.as_mut().unwrap().repo = "acme/other".into();
    assert!(desk.publish(&id, &elsewhere, Some(&account)).is_err());
    for name in ["-x", "a b", "@{-1}"] {
        assert!(
            desk.publish(&id, &wanted(name, false), None).is_err(),
            "{name}"
        );
    }
    assert_eq!(git(&project, &["rev-list", "--count", "HEAD"]), "1");
    // The user goes on with a file of the task's, which nobody approved.
    fs::write(project.join("a.txt"), "more\n").unwrap();
    let refused = desk.publish(&id, &wanted("fix", false), None).unwrap_err();
    assert!(refused.contains("a.txt"), "{refused}");
    fs::write(project.join("a.txt"), "after\n").unwrap();

    desk.publish(&id, &wanted("fix", false), None).unwrap();
    let task = view();
    assert!(task
        .result
        .as_ref()
        .is_some_and(|it| it.committed && !it.pushed));
    let changed = git(
        &project,
        &["show", "--format=%s", "--name-only", "-z", "HEAD"],
    );
    for (name, there) in [
        ("a.txt", true),
        ("gone.txt", true),
        ("새 파일.txt", true),
        ("mine.txt", false),
        ("staged.txt", false),
    ] {
        assert_eq!(changed.contains(name), there, "{name}: {changed}");
    }
    assert_eq!(
        git(&project, &["diff", "--cached", "--name-only"]),
        "staged.txt"
    );
    assert_eq!(git(&project, &["branch", "--show-current"]), "fix");
    let first = git(&project, &["rev-parse", "HEAD"]);

    // Afterwards the pull request takes the same commit.
    github.lock().unwrap().head = first.clone();
    desk.publish(&id, &wanted("fix", true), Some(&account))
        .unwrap();
    assert_eq!(git(&project, &["rev-parse", "HEAD"]), first);
    assert_eq!(git(&remote, &["rev-parse", "fix"]), first);
    let expected = json!({ "title": "검색 고치기", "head": "fix", "base": "main", "body": "설명" });
    assert_eq!(github.lock().unwrap().opened, [expected]);
    let task = view();
    assert!(task.result.unwrap().pushed);
    assert_eq!(task.published.unwrap().pull.unwrap().number, 7);
    assert!(!caught.exists(), "{}", fs::read_to_string(&caught).unwrap());
    assert!(!dirs.settings.join("push").exists());

    let state = desk.pull_state(&id, &account).unwrap();
    let states: Vec<CheckState> = state.checks.iter().map(|check| check.state).collect();
    assert_eq!(
        states,
        [CheckState::Done, CheckState::Running, CheckState::Done]
    );
    let nothing = desk.fix_checks(&id, &account).unwrap_err();
    assert!(nothing.contains("실패한 검사가 없습니다"), "{nothing}");

    // The next pass starts from the project as it is now and knows what failed.
    github.lock().unwrap().failed = true;
    git(&project, &["branch", "-m", "elsewhere"]);
    assert!(desk.fix_checks(&id, &account).is_err());
    git(&project, &["branch", "-m", "fix"]);
    assert!(caught.exists(), "a hook runs outside the app's own git");
    desk.fix_checks(&id, &account).unwrap();
    assert!(desk.fix_checks(&id, &account).is_err());
    let task = ready();
    assert_eq!(task.result.as_ref().unwrap().version, 2);
    let asked = lead.0.lock().unwrap().pop().unwrap();
    for part in [
        "실패한 단계: npm test",
        "기대한 값: 3",
        "##[error]exit 1",
        "\"lost_changes\":null",
    ] {
        assert!(asked.contains(part), "{part}: {asked}");
    }
    assert!(
        !asked.contains("정리") && !asked.contains("2026-12-28T01"),
        "{asked}"
    );
    let files = desk.changes(&id).unwrap().files;
    assert_eq!(
        files
            .iter()
            .map(|file| file.path.as_str())
            .collect::<Vec<_>>(),
        ["a.txt"]
    );

    desk.remark(&id, Action::Approve, "").unwrap();
    let unsent = desk.fix_checks(&id, &account).unwrap_err();
    assert!(unsent.contains("먼저 PR에"), "{unsent}");
    desk.publish(&id, &wanted("fix", true), Some(&account))
        .unwrap();
    assert_eq!(git(&remote, &["show", "fix:a.txt"]), "fixed");
    assert_eq!(git(&remote, &["rev-parse", "fix~1"]), first);
    assert_eq!(github.lock().unwrap().opened.len(), 1);

    // Commits that only the other side has are never replaced.
    git(&remote, &["update-ref", "refs/heads/fix", "main"]);
    let theirs = git(
        &remote,
        &["commit-tree", "-p", "main", "-m", "theirs", "main^{tree}"],
    );
    git(&remote, &["update-ref", "refs/heads/fix", &theirs]);
    let refused = desk
        .publish(&id, &wanted("fix", true), Some(&account))
        .unwrap_err();
    assert!(refused.contains("이 Mac에 없는 커밋"), "{refused}");
    assert_eq!(git(&remote, &["rev-parse", "fix"]), theirs);
    // The pull request stays known.
    assert!(view().published.unwrap().pull.is_some());

    github.lock().unwrap().merged = true;
    assert_eq!(
        desk.pull_state(&id, &account).unwrap().ended,
        Some(Ending::Merged)
    );
    let pull = view().published.unwrap().pull.unwrap();
    assert_eq!(pull.ended, Some(Ending::Merged));
}
