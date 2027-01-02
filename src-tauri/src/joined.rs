//! Workflows joined to each other: what one comes to goes to the next. A workflow starts when all of
//! those before it have succeeded, which includes the user's approval where a node asks for it. It
//! gets their results as text, and works on in the copy that they changed.
//!
//! Evoroute knows only single workflows, so the app starts them one after another. What has been
//! started is kept in a file, and `watch` goes on with it when the app is opened again.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::io;
use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard};
use std::thread;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tauri::WebviewWindow;

use crate::attention::{now, Item, Open, Turn};
use crate::chain::{joined_id, MOST_OF_A_RESULT};
use crate::evoroute::{checked, Evoroute, Status};
use crate::language;
use crate::space::Space;
use crate::workflows::{titled, workflows_for, Given, Workflow, Workflows};

const FOLDER: &str = "joined";
const RUNS: &str = "joined-runs";
const LOOK_EVERY: Duration = Duration::from_secs(3);
/// After Evoroute could not be reached.
const LOOK_LATER: Duration = Duration::from_secs(60);
const MOST_RUNS: usize = 30;
/// Each of these is a question to Evoroute, whenever the runs of one workflow are shown.
const MOST_IN_A_WORKFLOW: usize = 10;

/// A run's file is read, changed and written by the watcher and by the user's clicks.
static RUNNING: Mutex<()> = Mutex::new(());

fn running() -> MutexGuard<'static, ()> {
    RUNNING.lock().unwrap_or_else(|err| err.into_inner())
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct Joined {
    pub id: String,
    pub name: String,
    pub items: Vec<Member>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct Member {
    /// The workflow. It can be in the same join only once.
    pub id: String,
    /// The workflows whose results this one gets.
    pub after: Vec<String>,
    pub x: f64,
    pub y: f64,
}

/// A join as it was when it was started, with what has come of it.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct JoinedRun {
    pub id: String,
    pub joined: String,
    pub name: String,
    pub folder: String,
    pub prompt: String,
    pub created_at: u64,
    /// The user lets no further workflow start for now.
    pub held: bool,
    /// Nothing changes any more without the user.
    pub settled: bool,
    pub items: Vec<Started>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct Started {
    #[serde(flatten)]
    pub member: Member,
    pub name: String,
    /// The run of the workflow.
    pub run: Option<String>,
    /// Why it could not start. It is not tried again by itself.
    pub error: Option<Refused>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct Refused {
    pub text: String,
    pub at: u64,
}

#[derive(Debug, Serialize)]
pub struct Known {
    #[serde(flatten)]
    pub joined: Joined,
    /// Why it cannot run as it is, as after a change to one of its workflows.
    pub problem: Option<String>,
}

fn edges(members: &[Member]) -> HashSet<(&str, &str)> {
    members
        .iter()
        .flat_map(|member| {
            member
                .after
                .iter()
                .map(|from| (from.as_str(), member.id.as_str()))
        })
        .collect()
}

/// The members with those before them first. None if they go in a circle.
fn in_order(members: &[Member]) -> Option<Vec<&Member>> {
    let mut order: Vec<&Member> = Vec::new();
    while order.len() < members.len() {
        let done: HashSet<&str> = order.iter().map(|member| member.id.as_str()).collect();
        let next = members.iter().find(|member| {
            !done.contains(member.id.as_str())
                && member.after.iter().all(|id| done.contains(id.as_str()))
        })?;
        order.push(next);
    }
    Some(order)
}

/// For each member, the one whose changed copy it works on in, if any. Two copies cannot become
/// one, so of several the last has to contain the others. The members must be in order.
fn copies<'a>(
    order: &[&'a Member],
    changes: impl Fn(&str) -> bool,
) -> Result<HashMap<&'a str, &'a str>, (&'a str, [&'a str; 2])> {
    let mut before: HashMap<&str, HashSet<&str>> = HashMap::new();
    let mut copies: HashMap<&str, &str> = HashMap::new();
    for member in order {
        let mut all: HashSet<&str> = HashSet::new();
        let mut last: Option<&str> = None;
        for id in &member.after {
            let id = id.as_str();
            all.insert(id);
            all.extend(&before[id]);
            let Some(copy) = changes(id).then_some(id).or(copies.get(id).copied()) else {
                continue;
            };
            last = match last {
                None => Some(copy),
                Some(last) if last == copy || before[last].contains(copy) => Some(last),
                Some(last) if before[copy].contains(last) => Some(copy),
                Some(last) => return Err((&member.id, [last, copy])),
            };
        }
        before.insert(&member.id, all);
        if let Some(last) = last {
            copies.insert(&member.id, last);
        }
    }
    Ok(copies)
}

/// Why these cannot be joined like this.
fn problem(members: &[Member], known: &HashMap<String, Workflow>) -> Option<String> {
    let mut seen = HashSet::new();
    for member in members {
        let Some(workflow) = known.get(&member.id) else {
            return Some("이 창에 없는 워크플로우가 들어 있습니다. 빼 주세요.".into());
        };
        let name = &workflow.name;
        if !seen.insert(&member.id) {
            return Some(format!("‘{name}’ 워크플로우가 두 번 들어 있습니다."));
        }
        if member.after.contains(&member.id) {
            return Some(format!("‘{name}’의 결과를 자기 자신에게 넘길 수 없습니다."));
        }
        if workflow.nodes.is_empty() && !edges(members).is_empty() {
            return Some(format!(
                "‘{name}’에 노드가 없어서 주고받을 결과가 없습니다."
            ));
        }
        let mut before = HashSet::new();
        for id in &member.after {
            if !members.iter().any(|other| other.id == *id) {
                return Some(format!("‘{name}’ 앞의 워크플로우가 이 연결에 없습니다."));
            }
            if !before.insert(id) {
                return Some(format!("‘{name}’에 같은 결과를 두 번 넘길 수 없습니다."));
            }
        }
    }
    let Some(order) = in_order(members) else {
        return Some("이렇게 이으면 서로의 결과를 기다리느라 아무것도 시작하지 못합니다.".into());
    };
    let changes = |id: &str| known[id].changes();
    let (at, made) = copies(&order, changes).err()?;
    Some(format!(
        "‘{}’, ‘{}’가 파일을 따로 고쳐서 ‘{}’에서 하나로 합칠 수 없습니다. 고치는 워크플로우는 한 줄로 이어 주세요.",
        known[made[0]].name, known[made[1]].name, known[at].name
    ))
}

impl Workflow {
    fn changes(&self) -> bool {
        self.nodes
            .iter()
            .any(|node| node.mode == crate::evoroute::Mode::Change)
    }
}

impl JoinedRun {
    fn members(&self) -> Vec<Member> {
        self.items.iter().map(|item| item.member.clone()).collect()
    }

    fn file(&self) -> String {
        format!("{RUNS}/{}.json", self.id)
    }
}

fn status(detail: &Value) -> &str {
    detail["mission"]["status"].as_str().unwrap_or_default()
}

fn is_over(status: &str) -> bool {
    [
        "succeeded",
        "failed",
        "canceled",
        "aborted_limit",
        "rejected",
    ]
    .contains(&status)
}

impl Workflows {
    fn read_all<T: for<'a> Deserialize<'a>>(&self, folder: &str) -> Result<Vec<T>, String> {
        let entries = match fs::read_dir(self.folder.join(folder)) {
            Ok(entries) => entries,
            Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(err) => return Err(format!("연결을 읽지 못했습니다: {err}")),
        };
        entries
            .filter_map(|entry| entry.ok()?.file_name().into_string().ok())
            .filter(|name| name.ends_with(".json"))
            .map(|name| self.read(&format!("{folder}/{name}")))
            .collect()
    }

    fn known(&self) -> Result<HashMap<String, Workflow>, String> {
        let workflows = self.library()?.workflows.into_iter();
        Ok(workflows.map(|one| (one.id.clone(), one)).collect())
    }

    pub fn joined(&self) -> Result<Vec<Known>, String> {
        let known = self.known()?;
        let mut all: Vec<Joined> = self.read_all(FOLDER)?;
        all.sort_by(|a, b| a.name.cmp(&b.name).then_with(|| a.id.cmp(&b.id)));
        let with_problem = |joined: Joined| Known {
            problem: problem(&joined.items, &known),
            joined,
        };
        Ok(all.into_iter().map(with_problem).collect())
    }

    /// The name of a join that has this workflow.
    pub(crate) fn joined_with(&self, workflow: &str) -> Result<Option<String>, String> {
        let all: Vec<Joined> = self.read_all(FOLDER)?;
        let mut all = all.into_iter();
        Ok(all
            .find(|joined| joined.items.iter().any(|member| member.id == workflow))
            .map(|joined| joined.name))
    }

    /// Saves a join. A new member or connection that does not fit is refused with the reason, and
    /// what was saved stays. One that stopped fitting can still be moved, renamed and mended.
    pub fn save_joined(&self, joined: &Joined) -> Result<Option<String>, String> {
        let file = format!("{FOLDER}/{}.json", checked(&joined.id)?);
        let problem = problem(&joined.items, &self.known()?);
        let old: Vec<Member> = if self.folder.join(&file).exists() {
            self.read::<Joined>(&file)?.items
        } else {
            Vec::new()
        };
        let adds = joined.items.len() > old.len()
            || !edges(&joined.items).is_subset(&edges(&old))
            || joined
                .items
                .iter()
                .any(|member| old.iter().all(|other| other.id != member.id));
        if let Some(problem) = problem.as_ref().filter(|_| adds) {
            return Err(problem.clone());
        }
        self.write_json(&file, joined)?;
        Ok(problem)
    }

    /// Past runs stay, and one that is under way goes on.
    pub fn delete_joined(&self, id: &str) -> Result<(), String> {
        fs::remove_file(self.folder.join(format!("{FOLDER}/{}.json", checked(id)?)))
            .map_err(|err| format!("삭제 실패: {err}"))
    }

    /// Starts the workflows that follow no other one. Nothing starts if one of them is not ready.
    pub fn start_joined(&self, id: &str, folder: &str, prompt: &str) -> Result<JoinedRun, String> {
        let joined: Joined = self.read(&format!("{FOLDER}/{}.json", checked(id)?))?;
        let known = self.known()?;
        if joined.items.is_empty() {
            return Err("연결할 워크플로우를 먼저 추가해 주세요.".into());
        }
        if let Some(problem) = problem(&joined.items, &known) {
            return Err(problem);
        }
        let levels = self.levels()?;
        for member in &joined.items {
            let workflow = &known[&member.id];
            workflow
                .compile(self.engine.dirs(), &levels, 1)
                .map_err(|err| {
                    format!("‘{}’ 워크플로우를 실행할 수 없습니다. {err}", workflow.name)
                })?;
        }
        let _running = running();
        let mut run = JoinedRun {
            id: format!("j{:x}", now()),
            joined: joined.id,
            name: joined.name,
            folder: folder.to_string(),
            prompt: prompt.to_string(),
            created_at: now(),
            held: false,
            settled: false,
            items: joined
                .items
                .into_iter()
                .map(|member| Started {
                    name: known[&member.id].name.clone(),
                    member,
                    run: None,
                    error: None,
                })
                .collect(),
        };
        while self.folder.join(run.file()).exists() {
            run.id.push('x');
        }
        self.write_json(&run.file(), &run)?;
        self.go_on(&mut run)?;
        Ok(run)
    }

    /// Starts every workflow whose turn it is.
    fn go_on(&self, run: &mut JoinedRun) -> Result<(), String> {
        let before = run.clone();
        let mut details: HashMap<String, Value> = HashMap::new();
        for item in &run.items {
            if let Some(started) = &item.run {
                details.insert(item.member.id.clone(), self.run_detail(started)?);
            }
        }
        let mut going = details.values().any(|detail| !is_over(status(detail)));
        for at in 0..run.items.len() {
            let item = &run.items[at];
            let free = item.member.after.iter().all(|id| {
                let detail = details.get(id);
                detail.is_some_and(|detail| status(detail) == "succeeded")
            });
            if run.held || !free || item.run.is_some() || item.error.is_some() {
                continue;
            }
            match self.start_member(run, at, &details) {
                Ok(started) => {
                    going = true;
                    run.items[at].run = Some(started);
                }
                Err(text) => run.items[at].error = Some(Refused { text, at: now() }),
            }
            self.write_json(&run.file(), run)?;
        }
        run.settled = !going;
        if *run != before {
            self.write_json(&run.file(), run)?;
        }
        Ok(())
    }

    fn start_member(
        &self,
        run: &JoinedRun,
        at: usize,
        details: &HashMap<String, Value>,
    ) -> Result<String, String> {
        let member = &run.items[at].member;
        let id = joined_id(&member.id, &run.id);
        // The app may have been closed before it could keep the answer of an earlier start.
        let path = format!("/api/missions?workflow={id}&limit=1");
        let known = self.engine.call("GET", &path, None)?;
        if let Some(started) = known["missions"][0]["id"].as_str() {
            return Ok(started.to_string());
        }

        // Which ones changed files is known by now, also if they were edited since the start.
        let copy_of = |id: &str| details.get(id)?["mission"]["workspace"].as_str();
        let members = run.members();
        let mine: Vec<Member> = members
            .iter()
            .filter(|other| other.id == member.id || details.contains_key(&other.id))
            .cloned()
            .collect();
        let order = in_order(&mine).ok_or("실행 순서를 정하지 못했습니다.")?;
        let copies = copies(&order, |id| copy_of(id).is_some())
            .map_err(|_| "앞의 워크플로우들이 파일을 따로 고쳐서 하나로 합칠 수 없습니다.")?;
        let folder = copies.get(member.id.as_str()).and_then(|id| copy_of(id));

        let mut workflow: Workflow = self
            .read(&format!("{}.json", checked(&member.id)?))
            .map_err(|err| format!("워크플로우를 읽지 못했습니다. {err}"))?;
        workflow.given = member
            .after
            .iter()
            .map(|id| {
                let name = run.items.iter().find(|item| item.member.id == *id);
                Ok(Given {
                    name: name.map(|item| item.name.clone()).unwrap_or_default(),
                    result: self.outcome(&details[id])?,
                })
            })
            .collect::<Result<_, String>>()?;
        let mut inputs = json!({
            "folder": folder.map_or_else(|| self.engine.folder(&run.folder), str::to_string),
        });
        if !run.prompt.trim().is_empty() {
            inputs["prompt"] = json!(run.prompt);
        }
        let published = self.publish_for(&workflow, &id)?;
        let started = self.start(&published, inputs, &titled(&workflow.name, &run.prompt))?;
        let started = started["id"].as_str().ok_or("실행 ID를 받지 못했습니다.")?;
        Ok(started.to_string())
    }

    /// What a workflow came to: the results of the nodes that no other node follows.
    fn outcome(&self, detail: &Value) -> Result<String, String> {
        let graph: Workflow =
            serde_json::from_value(detail["graph"].clone()).map_err(|err| err.to_string())?;
        let followed: HashSet<&String> = graph.nodes.iter().flat_map(|node| &node.after).collect();
        let last = graph
            .nodes
            .iter()
            .filter(|node| !followed.contains(&node.id));
        let mut results = Vec::new();
        for node in last {
            let steps = detail["steps"].as_array().into_iter().flatten();
            let step = steps
                .clone()
                .find(|step| step["step_id"] == node.id.as_str());
            let attempt = step.and_then(|step| step["attempts"].as_array()?.last()?["id"].as_str());
            let Some(attempt) = attempt else { continue };
            let answer = self.engine.attempt(attempt)?;
            let text = answer["final_output"]["text"].as_str().unwrap_or_default();
            results.push((node.name.clone(), text.to_string()));
        }
        let whole = match results.as_slice() {
            [(_, text)] => text.clone(),
            all => {
                let all = all.iter().map(|(name, text)| format!("## {name}\n{text}"));
                all.collect::<Vec<_>>().join("\n\n")
            }
        };
        let kept: String = whole.chars().take(MOST_OF_A_RESULT).collect();
        Ok(if kept.len() < whole.len() {
            format!("{kept}\n\n(결과가 길어서 여기까지만 전달됐습니다.)")
        } else {
            kept
        })
    }

    fn read_run(&self, id: &str) -> Result<JoinedRun, String> {
        self.read(&format!("{RUNS}/{}.json", checked(id)?))
    }

    /// Newest first.
    fn all_joined_runs(&self) -> Result<Vec<JoinedRun>, String> {
        let mut runs: Vec<JoinedRun> = self.read_all(RUNS)?;
        runs.sort_by(|a, b| {
            b.created_at
                .cmp(&a.created_at)
                .then_with(|| b.id.cmp(&a.id))
        });
        Ok(runs)
    }

    pub fn joined_runs(&self, joined: &str) -> Result<Vec<JoinedRun>, String> {
        let mut runs = self.all_joined_runs()?;
        runs.retain(|run| run.joined == joined);
        runs.truncate(MOST_RUNS);
        Ok(runs)
    }

    /// A run with the `status` of each workflow in it. One that has not started has none.
    pub fn joined_run(&self, id: &str) -> Result<Value, String> {
        let run = self.read_run(id)?;
        let mut shown = json!(run);
        for (item, shown) in run.items.iter().zip(shown["items"].as_array_mut().unwrap()) {
            if let Some(started) = &item.run {
                let detail = self.run_detail(started)?;
                shown["status"] = detail["mission"]["status"].clone();
            }
        }
        Ok(shown)
    }

    /// Lets the workflows that run finish and starts no other, until it is let go.
    pub fn hold_joined(&self, id: &str, held: bool) -> Result<(), String> {
        let _running = running();
        let mut run = self.read_run(id)?;
        run.held = held;
        run.settled = false;
        self.write_json(&run.file(), &run)?;
        self.go_on(&mut run)
    }

    /// Starts a workflow again that could not start.
    pub fn retry_joined(&self, id: &str, member: &str) -> Result<(), String> {
        let _running = running();
        let mut run = self.read_run(id)?;
        for item in run.items.iter_mut().filter(|item| item.member.id == member) {
            item.error = None;
        }
        run.settled = false;
        self.write_json(&run.file(), &run)?;
        self.go_on(&mut run)
    }

    /// The user went on with this run of a workflow, so those after it may get their turn.
    pub(crate) fn look_again(&self, first: &str) -> Result<(), String> {
        let _running = running();
        for mut run in self.all_joined_runs()? {
            let has = |item: &Started| item.run.as_deref() == Some(first);
            if run.settled && run.items.iter().any(has) {
                run.settled = false;
                self.write_json(&run.file(), &run)?;
            }
        }
        Ok(())
    }

    /// Goes on with every run that is under way. Returns whether there was one.
    pub fn go_on_joined(&self) -> Result<bool, String> {
        let open: Vec<_> = self
            .all_joined_runs()?
            .into_iter()
            .filter(|run| !run.settled)
            .collect();
        if open.is_empty() {
            return Ok(false);
        }
        if let Status::Stopped { address, .. } = self.engine.start()? {
            return Err(format!("Evoroute에 연결하지 못했습니다: {address}"));
        }
        let mut result = Ok(true);
        for run in open {
            let _running = running();
            // Read again, because the user may have changed it since.
            let gone = self
                .read_run(&run.id)
                .and_then(|mut run| self.go_on(&mut run));
            if let Err(err) = gone {
                result = Err(err);
            }
        }
        result
    }

    /// Evoroute's rows of this workflow's runs that a join started.
    pub(crate) fn joined_missions(&self, workflow: &str) -> Result<Vec<Value>, String> {
        let mut rows = Vec::new();
        let started = |run: &JoinedRun| {
            let mut items = run.items.iter();
            items.any(|item| item.member.id == workflow && item.run.is_some())
        };
        let runs = self.all_joined_runs()?;
        for run in runs
            .iter()
            .filter(|run| started(run))
            .take(MOST_IN_A_WORKFLOW)
        {
            let id = joined_id(workflow, &run.id);
            let path = format!("/api/missions?workflow={id}&limit=1");
            let found = self.engine.call("GET", &path, None)?;
            rows.extend(found["missions"].as_array().into_iter().flatten().cloned());
        }
        Ok(rows)
    }

    /// The workflows that could not get their turn after `since`. Evoroute knows nothing of them.
    pub(crate) fn not_started(&self, since: u64) -> Result<Vec<Item>, String> {
        let mut items = Vec::new();
        for run in self.all_joined_runs()? {
            for item in &run.items {
                let Some(error) = item.error.as_ref().filter(|error| error.at > since) else {
                    continue;
                };
                items.push(Item {
                    id: format!("run:joined:{}:{}:{}", run.id, item.member.id, error.at),
                    turn: Turn::NotStarted,
                    agent: language::say("워크플로우 연결", &[]),
                    title: format!("{} · {}", run.name, item.name),
                    detail: Some(error.text.clone()),
                    since: Some(error.at),
                    open: Open {
                        kind: "workflows",
                        params: json!({
                            "view": "joined-run", "joined": run.joined, "joinedRun": run.id,
                        }),
                    },
                });
            }
        }
        Ok(items)
    }
}

/// Starts the next workflows of both windows for as long as the app is open.
pub fn watch(home: PathBuf) {
    thread::spawn(move || {
        let mut later: HashMap<Space, Instant> = HashMap::new();
        loop {
            for space in Space::ALL {
                if later.get(&space).is_some_and(|at| Instant::now() < *at) {
                    continue;
                }
                later.remove(&space);
                let gone =
                    Evoroute::new(&home, space).and_then(|one| Workflows::new(one).go_on_joined());
                if let Err(err) = gone {
                    eprintln!(
                        "{} 창의 연결한 워크플로우를 이어 가지 못했습니다: {err}",
                        space.title()
                    );
                    later.insert(space, Instant::now() + LOOK_LATER);
                }
            }
            thread::sleep(LOOK_EVERY);
        }
    });
}

#[tauri::command(async)]
pub fn joined_library(window: WebviewWindow) -> Result<Vec<Known>, String> {
    workflows_for(&window)?.joined()
}

#[tauri::command(async)]
pub fn joined_save(window: WebviewWindow, joined: Joined) -> Result<Option<String>, String> {
    workflows_for(&window)?.save_joined(&joined)
}

#[tauri::command(async)]
pub fn joined_delete(window: WebviewWindow, id: String) -> Result<(), String> {
    workflows_for(&window)?.delete_joined(&id)
}

#[tauri::command(async)]
pub fn joined_start(
    window: WebviewWindow,
    id: String,
    folder: String,
    prompt: String,
) -> Result<JoinedRun, String> {
    workflows_for(&window)?.start_joined(&id, &folder, &prompt)
}

#[tauri::command(async)]
pub fn joined_runs(window: WebviewWindow, id: String) -> Result<Vec<JoinedRun>, String> {
    workflows_for(&window)?.joined_runs(&id)
}

#[tauri::command(async)]
pub fn joined_run(window: WebviewWindow, id: String) -> Result<Value, String> {
    workflows_for(&window)?.joined_run(&id)
}

#[tauri::command(async)]
pub fn joined_hold(window: WebviewWindow, run: String, held: bool) -> Result<(), String> {
    workflows_for(&window)?.hold_joined(&run, held)
}

#[tauri::command(async)]
pub fn joined_retry(window: WebviewWindow, run: String, workflow: String) -> Result<(), String> {
    workflows_for(&window)?.retry_joined(&run, &workflow)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::evoroute::Mode;
    use crate::workflows::{Level, Node, Worker};

    fn workflow(id: &str, mode: Mode) -> (String, Workflow) {
        let node = Node {
            id: "n".into(),
            name: "n".into(),
            prompt: "일".into(),
            mode,
            worker: Worker::Level { level: Level::Med },
            after: Vec::new(),
            check: String::new(),
            tidy: false,
            review: false,
            bot: None,
            x: 0.0,
            y: 0.0,
        };
        let workflow = Workflow {
            id: id.into(),
            name: id.to_uppercase(),
            nodes: vec![node],
            given: Vec::new(),
            files: Vec::new(),
        };
        (id.into(), workflow)
    }

    fn members(joined: &[(&str, &[&str])]) -> Vec<Member> {
        let member = |(id, after): &(&str, &[&str])| Member {
            id: id.to_string(),
            after: after.iter().map(|id| id.to_string()).collect(),
            x: 0.0,
            y: 0.0,
        };
        joined.iter().map(member).collect()
    }

    #[test]
    fn what_does_not_fit_is_refused_with_the_reason() {
        let mut known: HashMap<_, _> = [
            workflow("read", Mode::Ask),
            workflow("look", Mode::Ask),
            workflow("make", Mode::Change),
            workflow("fix", Mode::Change),
        ]
        .into();
        known.insert("empty".into(), {
            let (_, mut empty) = workflow("empty", Mode::Ask);
            empty.nodes.clear();
            empty
        });
        let refused = |joined: &[(&str, &[&str])], reason: &str| {
            let text = problem(&members(joined), &known).unwrap_or_default();
            assert!(text.contains(reason), "{joined:?}: {text}");
        };
        refused(&[("read", &["look"]), ("look", &["read"])], "서로의 결과");
        refused(&[("read", &["read"])], "자기 자신");
        refused(&[("read", &[]), ("read", &[])], "두 번 들어");
        refused(&[("read", &[]), ("look", &["read", "read"])], "두 번 넘길");
        refused(&[("of-the-other-window", &[])], "이 창에 없는");
        refused(&[("read", &["look"])], "이 연결에 없습니다");
        refused(&[("empty", &[]), ("read", &["empty"])], "노드가 없어서");
        // Also through a workflow that only reads.
        refused(
            &[
                ("make", &[]),
                ("fix", &[]),
                ("look", &["fix"]),
                ("read", &["make", "look"]),
            ],
            "‘MAKE’, ‘FIX’가 파일을 따로",
        );

        // One after the other, the last copy has the changes of both.
        let line = members(&[
            ("make", &[]),
            ("fix", &["make"]),
            ("read", &["make", "fix"]),
        ]);
        assert_eq!(problem(&line, &known), None);
        let order = in_order(&line).unwrap();
        let copies = copies(&order, |id| known[id].changes()).unwrap();
        assert_eq!(copies.get("make"), None);
        assert_eq!((copies["fix"], copies["read"]), ("make", "fix"));
    }
}
