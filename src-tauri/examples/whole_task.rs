//! Takes one task the whole way with the real, signed-in Claude Code and the Evoroute that already
//! runs for the space: a question, an instruction, the lead's workflow, its report, the approval,
//! and what is then in the original project. Uses the account's limit for four calls and the nodes.
//!
//! The project, the records, the report and the workflow of this check are deleted at the end. The
//! run stays in Evoroute's list with its copy of the project, as Evoroute never deletes either.
//!
//! cargo run --example whole_task -- <personal|work>

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::time::{Duration, Instant};
use std::{env, fs, thread};

use deskweave_lib::desk::{Action, Desk, TaskState, TaskView, Turn, TurnState};
use deskweave_lib::evoroute::{Evoroute, Status};
use deskweave_lib::reader;
use deskweave_lib::records::Store;
use deskweave_lib::space::{Space, SpaceDirs};
use deskweave_lib::workflows::Workflows;

const PATIENCE: Duration = Duration::from_secs(20 * 60);

const CODE: &str = "def greet(name):\n    return 'Hello ' + nam\n";
const TEST: &str = "import unittest\n\nfrom greet import greet\n\n\nclass GreetTest(unittest.TestCase):\n    def test_greet(self):\n        self.assertEqual(greet('Kim'), 'Hello Kim')\n";

fn main() -> Result<(), String> {
    // Codex, if it stands in for Claude Code, reads through this program.
    if reader::serve_if_asked() {
        return Ok(());
    }
    let space = env::args()
        .nth(1)
        .and_then(|label| Space::from_label(&label))
        .ok_or("usage: whole_task <personal|work>")?;
    let home = PathBuf::from(env::var_os("HOME").ok_or("HOME is not set")?);
    let dirs = SpaceDirs::new(&home, space);
    // One started here would not be the app's, so this only uses one that is there.
    match Evoroute::new(&home, space)?.status() {
        Status::Running { address, version } => println!("Evoroute {version} at {address}"),
        _ => {
            return Err("Evoroute is not running for this space. Start it in the app first.".into())
        }
    }

    let name = format!("whole-check-{}", std::process::id());
    let project = dirs.root.join(&name);
    let mut kept_apart = dirs.clone();
    kept_apart.records = env::temp_dir().join(&name);
    let mut made = Vec::new();
    let result = check(&home, &dirs, &kept_apart, &project, &mut made);
    for path in [&project, &kept_apart.records].into_iter().chain(&made) {
        let gone = if path.is_dir() {
            fs::remove_dir_all(path)
        } else if path.exists() {
            fs::remove_file(path)
        } else {
            Ok(())
        };
        if let Err(err) = gone {
            eprintln!("left behind: {}: {err}", path.display());
        }
    }
    result
}

fn check(
    home: &Path,
    dirs: &SpaceDirs,
    kept_apart: &SpaceDirs,
    project: &Path,
    made: &mut Vec<PathBuf>,
) -> Result<(), String> {
    let text = |err: std::io::Error| err.to_string();
    fs::create_dir(project).map_err(text)?;
    fs::write(project.join("greet.py"), CODE).map_err(text)?;
    fs::write(project.join("test_greet.py"), TEST).map_err(text)?;
    git(project, &["init", "-q"])?;
    git(project, &["add", "."])?;
    git(project, &["commit", "-qm", "first"])?;
    let first = git(project, &["rev-parse", "HEAD"])?;

    let store = Arc::new(Store::open(kept_apart)?);
    let desk = Desk::open(home, dirs.space, store, || {})?;

    let answer = say(&desk, "question", "이 앱에서 비서와 리드는 뭐가 달라?")?;
    if answer.task.is_some() {
        return Err("a question started a lead".into());
    }

    let folder = project.file_name().unwrap_or_default().to_string_lossy();
    let instruction = format!(
        "{folder} 프로젝트의 greet.py에 버그가 있어. greet.py만 고치고, 확인은 `python3 -m unittest`로 해 줘."
    );
    let id = say(&desk, "instruction", &instruction)?
        .task
        .ok_or("an instruction did not start a lead")?;
    let started = Instant::now();
    let task = settled(&desk, &id);
    // A run that is still open would go on after the project is gone.
    if task.is_err() {
        let _ = desk.cancel(&id);
        let asked = Instant::now();
        while view(&desk, &id)?.state != TaskState::Failed && asked.elapsed().as_secs() < 30 {
            thread::sleep(Duration::from_millis(500));
        }
    }
    let last = view(&desk, &id)?;
    let flows = Workflows::new(Evoroute::new(home, dirs.space)?);
    for flow in &last.workflows {
        if let Err(err) = flows.delete(flow) {
            eprintln!("left behind: workflow {flow}: {err}");
        }
    }
    if let Some(result) = &last.result {
        made.push(dirs.artifacts.join(&result.artifact.path));
    }
    let task = task?;
    println!("\n[{:.1?}] task\n{task:#?}", started.elapsed());
    if let Some(run) = &task.run {
        let detail = Evoroute::new(home, dirs.space)?.mission(run)?;
        for step in detail["steps"].as_array().into_iter().flatten() {
            println!("node {}: {}", step["step_id"], step["status"]);
        }
    }
    let result = task.result.as_ref().ok_or("the task has no result")?;
    if task.state != TaskState::Feedback || !result.changes {
        return Err("the task has no change to approve".into());
    }
    println!("\nin the result:");
    for file in &desk.changes(&id)?.files {
        println!("{file:?}");
    }
    let before = git(project, &["status", "--porcelain", "--ignored"])?;
    if !before.is_empty() {
        return Err(format!(
            "the original changed before the approval:\n{before}"
        ));
    }

    desk.remark(&id, Action::Approve, "")?;
    let task = view(&desk, &id)?;
    println!("\nafter the approval: {:?}", task.state);
    println!(
        "git status:\n{}",
        git(project, &["status", "--porcelain", "--ignored"])?
    );
    println!("git diff:\n{}", git(project, &["diff"])?);
    println!("files:");
    let mut unwanted = Vec::new();
    for path in files(project, project).map_err(text)? {
        println!("{path}");
        if path != "greet.py" && path != "test_greet.py" {
            unwanted.push(path);
        }
    }
    if task.state != TaskState::Done || git(project, &["rev-parse", "HEAD"])? != first {
        return Err("the approval did not end as it should".into());
    }
    if fs::read_to_string(project.join("greet.py")).map_err(text)? == CODE {
        return Err("greet.py did not change in the original".into());
    }
    if !unwanted.is_empty() {
        return Err(format!("the approval also brought {unwanted:?}"));
    }
    println!("\nok");
    Ok(())
}

/// Waits for the secretary's answer.
fn say(desk: &Desk, request: &str, text: &str) -> Result<Turn, String> {
    let started = Instant::now();
    let asked = desk.say(request, text)?;
    loop {
        let turns = desk.chat()?.turns;
        let mine = turns.iter().find(|turn| turn.id == asked.id);
        match mine.map(|turn| turn.state) {
            Some(TurnState::Waiting) if started.elapsed() < PATIENCE => {}
            Some(TurnState::Done) => {
                let answer = turns.last().cloned().ok_or("no answer")?;
                println!("\n[{:.1?}] {text}\n{}", started.elapsed(), answer.text);
                return Ok(answer);
            }
            _ => return Err(format!("the secretary did not answer: {mine:?}")),
        }
        thread::sleep(Duration::from_millis(500));
    }
}

fn view(desk: &Desk, id: &str) -> Result<TaskView, String> {
    let mut tasks = desk.chat()?.tasks.into_iter();
    tasks
        .find(|task| task.id == id)
        .ok_or_else(|| "the task is gone".to_string())
}

/// Waits until the task needs the user or has ended.
fn settled(desk: &Desk, id: &str) -> Result<TaskView, String> {
    let started = Instant::now();
    loop {
        let task = view(desk, id)?;
        match task.state {
            TaskState::Waiting | TaskState::Running if started.elapsed() < PATIENCE => {}
            TaskState::Waiting | TaskState::Running => return Err("the task took too long".into()),
            // Nobody answers a node's question here.
            TaskState::Feedback if task.result.is_none() => {
                return Err("a node asked the user something".into())
            }
            _ => return Ok(task),
        }
        thread::sleep(Duration::from_millis(500));
    }
}

fn git(folder: &Path, args: &[&str]) -> Result<String, String> {
    let output = Command::new("git")
        .args(["-c", "user.name=check", "-c", "user.email=check@localhost"])
        .args(["-c", "commit.gpgsign=false"])
        .args(args)
        .current_dir(folder)
        .output()
        .map_err(|err| err.to_string())?;
    if output.status.success() {
        Ok(String::from_utf8_lossy(&output.stdout).into_owned())
    } else {
        Err(String::from_utf8_lossy(&output.stderr).into_owned())
    }
}

/// All files but Git's own, as paths inside the project.
fn files(project: &Path, folder: &Path) -> std::io::Result<Vec<String>> {
    let mut found = Vec::new();
    for entry in fs::read_dir(folder)? {
        let path = entry?.path();
        if path.is_dir() && path != project.join(".git") {
            found.extend(files(project, &path)?);
        } else if !path.is_dir() {
            let inside = path.strip_prefix(project).unwrap_or(&path);
            found.push(inside.display().to_string());
        }
    }
    found.sort();
    Ok(found)
}
