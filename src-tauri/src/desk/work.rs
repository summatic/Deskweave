//! What happens to a task between the order and the user's word on its result.

use std::collections::HashSet;
use std::fs::OpenOptions;
use std::io::Write;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use serde::Serialize;

use super::pick::GOOD_FOR;
use super::{lock, now, Desk};
use crate::agents::readable;
use crate::apply::{Applied, Work};
use crate::attention::agent_name;
use crate::balance::{self, Handover, Hold};
use crate::changes::{Changed, Patch};
use crate::core::ports::{Answer, Ended, RunState};
use crate::core::task::STOPPED;
use crate::core::task::{Action, Pass, Published, Remark, Stage, Task, TaskState};
use crate::lead::{self, Lead, Outcome, Report, Round, Status};
use crate::review;
use crate::space::SpaceDirs;
use crate::workflows::{Choice, Levels, Worker, Workflow, Workflows};

const POLL: Duration = Duration::from_secs(2);
/// How long Evoroute may be out of reach before a task stops waiting for it.
const PATIENCE: Duration = Duration::from_secs(5 * 60);
/// Evoroute gives an agent 10 seconds to stop.
const CANCEL_TIMEOUT: Duration = Duration::from_secs(30);
/// Evoroute takes requests up to 64 KB.
const MOST_REQUEST_BYTES: usize = 40_000;

/// A task as the page shows it.
#[derive(Debug, Serialize)]
pub struct TaskView {
    pub id: String,
    pub title: String,
    pub instruction: String,
    /// The original project.
    pub folder: Option<String>,
    pub state: TaskState,
    pub stage: Option<Stage>,
    pub error: Option<String>,
    /// Of the current pass.
    pub workflow: Option<String>,
    /// Of all passes, so that the page can leave them out of the user's own workflows.
    pub workflows: Vec<String>,
    pub run: Option<String>,
    /// Why the lead planned it like this. Empty if it did not say.
    pub why: String,
    /// The name of the user's own workflow that the lead chose.
    pub saved: Option<String>,
    /// See `Pass::moved`.
    pub moved: Vec<String>,
    pub result: Option<ResultView>,
    /// How many passes came to a result. See `task_versions`.
    pub versions: usize,
    /// Of the current pass.
    pub handovers: Vec<Handover>,
    pub hold: Option<Hold>,
    /// The last commit that the app made of the task's changes, in whichever pass.
    pub published: Option<Published>,
    pub created: u64,
    pub updated: u64,
}

#[derive(Debug, Serialize)]
pub struct ResultView {
    /// The number of its pass.
    pub version: usize,
    /// How many comments the user has on it.
    pub notes: usize,
    pub status: Status,
    pub conclusion: String,
    pub artifact: ArtifactView,
    pub verification: Vec<lead::Verification>,
    pub feedback: Option<lead::Feedback>,
    pub next: String,
    pub limits: Vec<String>,
    /// Whether there are changes that approving puts into the original project. See `task_changes`.
    pub changes: bool,
    pub applied: Option<u64>,
    /// Whether the app has made a commit of them, and whether that is on GitHub.
    pub committed: bool,
    pub pushed: bool,
}

#[derive(Debug, Serialize)]
pub struct ArtifactView {
    pub title: String,
    pub path: String,
}

impl Task {
    pub(super) fn view(&self) -> TaskView {
        let pass = self.pass();
        TaskView {
            id: self.id.clone(),
            title: self.order.title.clone(),
            instruction: self.order.instruction.clone(),
            folder: self.order.folder.clone(),
            state: self.state,
            stage: self.stage,
            error: self.error.clone(),
            workflow: pass.workflow.clone(),
            workflows: self
                .passes
                .iter()
                .filter_map(|pass| pass.workflow.clone())
                .collect(),
            run: pass.run.clone(),
            why: pass
                .plan
                .as_ref()
                .map_or(String::new(), |it| it.why.clone()),
            saved: pass
                .plan
                .as_ref()
                .and_then(|plan| Some(plan.saved.as_ref()?.name.clone())),
            moved: pass.moved.clone(),
            result: pass.report.clone().map(|report| ResultView {
                version: self.passes.len(),
                notes: pass.notes.len(),
                status: report.status,
                conclusion: report.conclusion,
                artifact: ArtifactView {
                    title: report.artifact.title,
                    path: pass.artifact.clone().unwrap_or_default(),
                },
                verification: report.verification,
                feedback: report.feedback,
                next: report.next,
                limits: report.limits,
                changes: self.work(self.passes.len()).is_some(),
                applied: pass.applied,
                committed: pass.published.is_some(),
                pushed: pass.published.as_ref().is_some_and(|it| it.pushed),
            }),
            versions: self.passes.iter().filter(|it| it.report.is_some()).count(),
            handovers: pass.handovers.clone(),
            hold: pass.hold.clone(),
            published: self.published().cloned(),
            created: self.created,
            updated: self.updated,
        }
    }

    /// The earlier pass's copy that the current one goes on with. None for the original.
    fn copy(&self) -> Option<&str> {
        if self.pass().fresh {
            return None;
        }
        let before = self.chain(self.passes.len() - 1);
        let mut copies = before.iter().rev().filter_map(|it| it.workspace.as_deref());
        copies.find(|folder| Path::new(folder).is_dir())
    }

    /// All changes made by the passes before `end`, if there are any.
    pub(super) fn work(&self, end: usize) -> Option<Work<'_>> {
        let chain = self.chain(end);
        let last = chain.iter().rev().find(|pass| pass.commit.is_some())?;
        Some(Work {
            copy: Path::new(last.workspace.as_deref()?),
            base: chain.iter().rev().find_map(|pass| pass.base.as_deref())?,
            commit: last.commit.as_deref()?,
        })
    }
}

impl Desk {
    /// Tries a failed step again, or starts over if the run had ended.
    pub fn retry(&self, id: &str) -> Result<(), String> {
        self.update(id, |task| {
            if task.state != TaskState::Failed {
                return Err("실패한 작업만 다시 시도할 수 있습니다.".into());
            }
            let pass = task.pass_mut();
            if pass.report.is_some() || pass.cancelled {
                begin_again(task);
            }
            let pass = task.pass_mut();
            pass.confirmed = pass.handovers.len();
            task.state = TaskState::Waiting;
            task.stage = None;
            task.error = None;
            Ok(())
        })?;
        self.start(id);
        Ok(())
    }

    /// Follows a run that had ended with its task, once the user has let it go on in the workflow.
    pub fn rejoin(&self, run: &str) -> Result<(), String> {
        let ended = |task: &Task| {
            let pass = task.pass();
            let over = match task.state {
                TaskState::Failed => true,
                TaskState::Feedback => pass.report.is_some(),
                _ => false,
            };
            over && pass.run.as_deref() == Some(run)
        };
        let Some(Task { id, .. }) = self.0.records.tasks()?.into_iter().find(ended) else {
            return Ok(());
        };
        let state = self.0.runs.look(run)?.state;
        if matches!(state, RunState::Ended(_) | RunState::Cancelled) {
            return Ok(());
        }
        self.update(&id, |task| {
            if !ended(task) {
                return Ok(());
            }
            let pass = task.pass().clone();
            if pass.report.is_some() || pass.cancelled {
                begin_again(task);
                *task.pass_mut() = Pass {
                    plan: pass.plan,
                    workflow: pass.workflow,
                    run: pass.run,
                    moved: pass.moved,
                    ..Pass::default()
                };
            }
            task.state = TaskState::Waiting;
            task.stage = None;
            task.error = None;
            Ok(())
        })?;
        self.start(&id);
        Ok(())
    }

    pub fn cancel(&self, id: &str) -> Result<(), String> {
        let stopped = lock(&self.0.working).get(id).cloned();
        stopped
            .ok_or("진행 중인 작업이 아닙니다.")?
            .store(true, Ordering::Relaxed);
        Ok(())
    }

    /// What the user says about a result.
    pub fn remark(&self, id: &str, action: Action, comment: &str) -> Result<(), String> {
        let goes_on = matches!(action, Action::Revise | Action::Answer);
        if action == Action::Retry {
            return Err("다시 시도는 따로 요청해 주세요.".into());
        }
        // One at a time, so that nothing is applied twice.
        let _deciding = lock(&self.0.deciding);
        let applied = match action {
            Action::Approve => self.apply(id)?,
            _ => None,
        };
        self.update(id, |task| {
            let state = task.state;
            let pass = task.pass_mut();
            let Some(report) = &pass.report else {
                return Err("아직 결과가 없습니다.".into());
            };
            if matches!(state, TaskState::Waiting | TaskState::Running) || pass.remark.is_some() {
                return Err("이미 답한 결과입니다.".into());
            }
            if action == Action::Answer && report.feedback.is_none() {
                return Err("리드가 물은 것이 없습니다.".into());
            }
            // Comments on parts of the result say what to do as well, but do not answer a question.
            let told = action == Action::Revise && !pass.notes.is_empty();
            if goes_on && comment.trim().is_empty() && !told {
                return Err("무엇을 할지 적어 주세요.".into());
            }
            pass.remark = Some(Remark {
                action,
                comment: comment.trim().to_string(),
                at: now(),
            });
            pass.applied = applied;
            pass.conflict &= applied.is_none();
            task.error = None;
            match action {
                Action::Approve => task.state = TaskState::Done,
                Action::Reject => {
                    task.state = TaskState::Failed;
                    task.error = Some("반려했습니다.".into());
                }
                _ => {
                    task.next_pass();
                    task.state = TaskState::Waiting;
                }
            }
            Ok(())
        })?;
        if goes_on {
            self.start(id);
        }
        Ok(())
    }

    /// Puts the task's changes into the original project, if it has any. Returns when that was.
    fn apply(&self, id: &str) -> Result<Option<u64>, String> {
        let task = self.task(id)?;
        let pass = task.pass();
        if pass.report.is_none() || pass.remark.is_some() {
            return Err("승인할 결과가 없습니다.".into());
        }
        if task.state == TaskState::Failed {
            return Err("실패한 결과는 승인할 수 없습니다.".into());
        }
        let (Some(work), Some(project)) = (task.work(task.passes.len()), &task.order.folder) else {
            return Ok(None);
        };
        match self.projects().apply(work, Path::new(project))? {
            Applied::Done => Ok(Some(now())),
            Applied::Conflict(files) => {
                let some = files.iter().take(5).cloned().collect::<Vec<_>>().join(", ");
                let more = match files.len().saturating_sub(5) {
                    0 => String::new(),
                    more => format!(" 외 {more}개"),
                };
                let problem = format!(
                    "작업을 시작한 뒤 원본에서 바뀐 파일이 있어 적용하지 않았습니다: {some}{more}. 원본을 되돌리고 다시 승인하거나, 원본에서 바꾼 것을 커밋한 뒤 수정 지시를 보내면 새 원본에서 다시 합니다."
                );
                self.update(id, |task| {
                    task.pass_mut().conflict = true;
                    task.state = TaskState::Feedback;
                    task.error = Some(problem.clone());
                    Ok(())
                })?;
                Err(problem)
            }
        }
    }

    /// What approving a task puts into the original project.
    pub fn changes(&self, id: &str) -> Result<Changed, String> {
        let task = self.task(id)?;
        match task.work(task.passes.len()) {
            Some(work) => self.projects().work_files(work),
            None => Ok(Changed {
                files: Vec::new(),
                truncated: false,
            }),
        }
    }

    pub fn patch(&self, id: &str, path: &str, old_path: Option<&str>) -> Result<Patch, String> {
        let task = self.task(id)?;
        let work = task
            .work(task.passes.len())
            .ok_or("바뀐 파일이 없습니다.")?;
        self.projects().work_patch(work, path, old_path)
    }

    /// Works on a task in the background until it ends or needs the user.
    pub(super) fn start(&self, id: &str) {
        let stopped = Arc::new(AtomicBool::new(false));
        {
            let mut working = lock(&self.0.working);
            if working.contains_key(id) {
                return;
            }
            working.insert(id.to_string(), stopped.clone());
        }
        let (desk, id) = (self.clone(), id.to_string());
        thread::spawn(move || {
            let ended = desk.work(&id, &stopped);
            // First, so that the user can try again as soon as the page shows the failure.
            lock(&desk.0.working).remove(&id);
            if let Err(error) = ended {
                let _ = desk.fail(&id, &error);
            }
        });
    }

    /// Each step is skipped if the records already have its outcome, so a retry goes on where the
    /// task stopped.
    fn work(&self, id: &str, stopped: &AtomicBool) -> Result<(), String> {
        let task = self.task(id)?;
        let flows = self.workflows()?;
        let dirs = self.dirs();
        let start = task.copy().or(task.order.folder.as_deref());
        let folder = readable(start.unwrap_or_default(), &dirs);
        let rounds = self.rounds(&task);

        if task.pass().plan.is_none() {
            let bots = flows.bots_at_work()?;
            let saved = self.saved(&flows)?;
            let plan = self.as_lead(id, Stage::Planning, stopped, |choice| {
                Lead {
                    caller: &*self.0.assistant,
                    choice,
                    order: &task.order,
                    rounds: &rounds,
                    folder: &folder,
                    stopped,
                }
                .plan(self.0.space, &bots, &saved)
            })?;
            self.update(id, |task| {
                task.pass_mut().plan = Some(plan);
                Ok(())
            })?;
        }

        if task.pass().run.is_none() {
            // Its nodes go to the lead's agent where the user has not chosen one.
            let lead = self.lead(id, stopped)?;
            self.enter(id, Stage::Running)?;
            if stopped.load(Ordering::Relaxed) {
                return Err(STOPPED.into());
            }
            if task.copy().is_none() && task.order.folder.is_some() {
                // A project without a commit can only be read, so it needs no base.
                let base = self.projects().head(&folder).ok();
                self.update(id, |task| {
                    task.pass_mut().base = base;
                    Ok(())
                })?;
            }
            let run = self.launch(id, &flows, &lead, &folder)?;
            self.update(id, |task| {
                task.pass_mut().run = Some(run);
                Ok(())
            })?;
        } else {
            self.0.runs.reach()?;
        }

        if self.task(id)?.pass().report.is_none() {
            let ended = self.follow(id, stopped)?;
            let task = self.task(id)?;
            let outcomes = self.outcomes(&task, &ended)?;
            let changed = ended.workspace.as_deref();
            // Fixed now, so that what the user sees and approves cannot change afterwards.
            self.update(id, |task| {
                task.pass_mut().workspace = changed.map(str::to_string);
                Ok(())
            })?;
            let commit = self.commit(id)?;
            let folder = changed.map_or(folder, |changed| readable(changed, &dirs));
            let report = self.as_lead(id, Stage::Reporting, stopped, |choice| {
                Lead {
                    caller: &*self.0.assistant,
                    choice,
                    order: &task.order,
                    rounds: &rounds,
                    folder: &folder,
                    stopped,
                }
                .report(&outcomes, ended.succeeded)
            })?;
            let artifact = write_artifact(&dirs, &task, &report)?;
            self.update(id, |task| {
                let pass = task.pass_mut();
                pass.commit = commit;
                pass.artifact = Some(artifact);
                pass.report = Some(report.clone());
                let unapplied = task.work(task.passes.len()).is_some();
                task.stage = None;
                task.state = match report.status {
                    // Changes go into the original only after the user has approved them.
                    Status::Done if unapplied => TaskState::Feedback,
                    Status::Done => TaskState::Done,
                    Status::Failed => TaskState::Failed,
                    Status::NeedsFeedback => TaskState::Feedback,
                };
                Ok(())
            })?;
        }
        Ok(())
    }

    /// The commit with the current pass's result, if it differs from the original.
    fn commit(&self, id: &str) -> Result<Option<String>, String> {
        let mut task = self.task(id)?;
        let Some(copy) = task.pass().workspace.clone() else {
            return Ok(None);
        };
        let commit = self.projects().head(Path::new(&copy))?;
        task.pass_mut().commit = Some(commit.clone());
        let Some(work) = task.work(task.passes.len()) else {
            return Ok(None);
        };
        let changed = self.projects().work_files(work)?;
        Ok((!changed.files.is_empty()).then_some(commit))
    }

    fn rounds(&self, task: &Task) -> Vec<Round> {
        let mut rounds = task.history();
        let before = task.passes.iter().rev().nth(1);
        let lost = task.pass().fresh && before.is_some_and(|pass| pass.applied.is_none());
        if let (true, Some(last)) = (lost, rounds.last_mut()) {
            last.lost_changes = task
                .work(task.passes.len() - 1)
                .and_then(|work| self.projects().work_text(work).ok());
        }
        rounds
    }

    /// The user's own workflows that could run now, without those that leads made.
    fn saved(&self, flows: &Workflows) -> Result<Vec<Workflow>, String> {
        let made: HashSet<String> = self
            .0
            .records
            .tasks()?
            .into_iter()
            .flat_map(|task| task.passes)
            .filter_map(|pass| pass.workflow)
            .collect();
        let mut saved = flows.ready()?;
        saved.retain(|flow| !made.contains(&flow.id));
        Ok(saved)
    }

    /// Gives nodes whose model for their difficulty is about to run out to another agent. Returns
    /// what to tell the user about it. A model that was chosen for one node stays. `lead` is given
    /// if nodes without a model for their difficulty went to the lead's.
    fn move_from_spent(
        &self,
        flow: &mut Workflow,
        levels: &Levels,
        lead: Option<&Choice>,
        may: impl Fn(&str) -> bool,
    ) -> Result<Vec<String>, String> {
        let assistants = self.assistants()?;
        let mut moved = Vec::new();
        for node in &mut flow.nodes {
            let wanted = match &node.worker {
                Worker::Level { level } => levels.get(*level),
                Worker::Choice(choice) if node.bot.is_none() => {
                    let from_lead = lead.map(|lead| lead::worker(lead, node.mode));
                    Some(choice).filter(|choice| from_lead.as_ref() == Some(choice))
                }
                _ => None,
            };
            let Some(wanted) = wanted.filter(|_| may(&node.id)) else {
                continue;
            };
            // Only Claude Code keeps a bot's limits.
            if node.bot.as_ref().is_some_and(|bot| bot.guard().is_some()) {
                continue;
            }
            let accounts = self.left(GOOD_FOR);
            let space = self.0.space;
            if let Some(to) = balance::stand_in(space, &accounts, &assistants, wanted, node.mode) {
                moved.push(format!(
                    "‘{}’ 노드는 {}에게 맡겼습니다. {}",
                    node.name,
                    agent_name(to.agent.id()),
                    balance::reason(&accounts, assistants.line, wanted, &to, wanted)
                ));
                node.worker = Worker::Choice(to);
            }
        }
        Ok(moved)
    }

    /// Gives what is left of a run that ran out of its agent's plan to another agent. False if none
    /// has enough.
    fn move_on(&self, id: &str, run: &str, open: &[String]) -> Result<bool, String> {
        let task = self.task(id)?;
        let pass = task.pass();
        let library = self.workflows()?.library()?;
        let mut flows = library.workflows.into_iter();
        let Some(mut flow) = flows.find(|flow| Some(&flow.id) == pass.workflow.as_ref()) else {
            return Ok(false);
        };
        let assistants = self.assistants()?;
        let lead = task.lead().unwrap_or(&assistants.lead);
        let planned = pass.plan.as_ref().is_some_and(|plan| plan.saved.is_none());
        let moved = self.move_from_spent(
            &mut flow,
            &library.levels,
            planned.then_some(lead),
            |node| open.iter().any(|id| id == node),
        )?;
        if moved.is_empty() || !self.0.runs.restart(run, &flow)? {
            return Ok(false);
        }
        self.update(id, |task| {
            task.pass_mut().moved.extend(moved);
            Ok(())
        })?;
        Ok(true)
    }

    /// Starts the plan's workflow, unless an earlier try did and its answer got lost.
    fn launch(
        &self,
        id: &str,
        flows: &Workflows,
        lead: &Choice,
        folder: &Path,
    ) -> Result<String, String> {
        self.0.runs.reach()?;
        let task = self.task(id)?;
        let plan = task.pass().plan.as_ref().ok_or("계획이 없습니다.")?;
        let flow_id = format!("{id}r{}", task.passes.len());
        let levels = flows.library()?.levels;
        let bots = flows.bots()?.bots;
        let mut flow = plan.workflow(&flow_id, &task.order.title, &levels, lead, &bots)?;
        flow.files = task.order.files.iter().map(|it| it.path.clone()).collect();
        let moved = self.move_from_spent(&mut flow, &levels, None, |_| true)?;
        let mut request = task.order.text();
        if request.len() > MOST_REQUEST_BYTES {
            for node in &mut flow.nodes {
                node.prompt += &format!("\n\n# 지시\n{request}");
            }
            request = "할 일 아래의 ‘지시’를 보세요.".to_string();
        }
        let runs = &self.0.runs;
        if let Some(run) = runs.find(&flow_id)? {
            return Ok(run);
        }
        if let Some(problem) = runs.save(&flow)? {
            return Err(format!("계획을 실행할 수 없습니다. {problem}"));
        }
        self.update(id, |task| {
            task.pass_mut().workflow = Some(flow_id.clone());
            task.pass_mut().moved = moved;
            Ok(())
        })?;
        runs.start(&flow_id, folder, &request)
    }

    /// Waits until the run has ended and returns what it came to.
    fn follow(&self, id: &str, stopped: &AtomicBool) -> Result<Ended, String> {
        let runs = &self.0.runs;
        let run = self.task(id)?.pass().run.clone().unwrap_or_default();
        let mut part = run.clone();
        self.enter(id, Stage::Running)?;
        let mut reached = Instant::now();
        let mut cancelled: Option<Instant> = None;
        let mut tried: Option<Instant> = None;
        loop {
            let seen = runs.look(&run)?;
            part = seen.part.unwrap_or(part);
            if !matches!(seen.state, RunState::OutOfReach(_)) {
                reached = Instant::now();
            }
            let left = match &seen.state {
                RunState::Spent(open) if tried.is_none_or(|at| at.elapsed() > GOOD_FOR) => {
                    tried = Some(Instant::now());
                    open.clone()
                }
                RunState::Ended(ended) => ended.spent(),
                _ => Vec::new(),
            };
            if !left.is_empty() && cancelled.is_none() && !stopped.load(Ordering::Relaxed) {
                // What was read before the agent refused is wrong by now.
                self.left(Duration::ZERO);
                // Without another agent the run waits or has failed, as it would have anyway.
                if self.move_on(id, &run, &left).unwrap_or(false) {
                    continue;
                }
            }
            let since = cancelled.map(|at| at.elapsed());
            let state = match next(seen.state, reached.elapsed(), since) {
                Next::Finish(ended) => return Ok(ended),
                Next::GiveUp(reason) => return Err(reason),
                Next::Stop(reason) => {
                    self.update(id, |task| {
                        task.pass_mut().cancelled = true;
                        Ok(())
                    })?;
                    return Err(reason.into());
                }
                Next::GoOn(state) => state,
            };
            if let Some(state) =
                state.filter(|state| self.task(id).is_ok_and(|t| t.state != *state))
            {
                self.update(id, |task| {
                    task.state = state;
                    task.pass_mut().hold = (state == TaskState::Waiting).then(|| Hold {
                        reason: "실행 중인 노드의 사용량이 떨어졌습니다. 회복되면 이어서 합니다."
                            .into(),
                        until: None,
                    });
                    Ok(())
                })?;
            }
            if stopped.load(Ordering::Relaxed) && cancelled.is_none() && runs.cancel(&part).is_ok()
            {
                cancelled = Some(Instant::now());
                continue;
            }
            thread::sleep(POLL);
        }
    }

    /// What each node said last.
    fn outcomes(&self, task: &Task, ended: &Ended) -> Result<Vec<Outcome>, String> {
        let plan = task.pass().plan.as_ref().ok_or("계획이 없습니다.")?;
        plan.steps()
            .iter()
            .map(|node| {
                let step = ended.steps.iter().find(|step| step.id == node.id);
                let answer = match step.and_then(|step| step.attempt.as_deref()) {
                    Some(attempt) => self.0.runs.answer(attempt)?,
                    None => Answer::default(),
                };
                Ok(Outcome {
                    name: node.name.to_string(),
                    status: step.map_or("unknown", |step| &step.status).to_string(),
                    output: answer.text,
                    checks: answer.checks,
                })
            })
            .collect()
    }

    pub(super) fn enter(&self, id: &str, stage: Stage) -> Result<(), String> {
        self.update(id, |task| {
            task.state = TaskState::Running;
            task.stage = Some(stage);
            task.pass_mut().hold = None;
            Ok(())
        })
    }

    pub(super) fn fail(&self, id: &str, error: &str) -> Result<(), String> {
        self.update(id, |task| {
            task.state = TaskState::Failed;
            task.error = Some(error.to_string());
            task.pass_mut().hold = None;
            Ok(())
        })
    }
}

/// Adds a pass for the work that the user wants done again.
fn begin_again(task: &mut Task) {
    // A remark the user already made says more than the button.
    task.pass_mut().remark.get_or_insert_with(|| Remark {
        action: Action::Retry,
        comment: String::new(),
        at: now(),
    });
    task.next_pass();
}

/// Writes the result where the Artifacts pane shows it. Each pass gets a new file, so the earlier
/// versions stay. The space's programs can change this folder, so a link out of it is refused.
fn write_artifact(dirs: &SpaceDirs, task: &Task, report: &Report) -> Result<String, String> {
    let title: String = report
        .artifact
        .title
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || " -_".contains(c) {
                c
            } else {
                ' '
            }
        })
        .take(50)
        .collect();
    let title = title.split_whitespace().collect::<Vec<_>>().join(" ");
    let short = &task.id[..task.id.len().min(7)];
    let base = format!("{title} {short} v{}", task.passes.len());
    let failed = |err: std::io::Error| format!("결과를 저장하지 못했습니다: {err}");
    let folder = dirs.artifacts.canonicalize().map_err(failed)?;
    if !folder.starts_with(dirs.root.canonicalize().map_err(failed)?) {
        return Err("Artifacts 폴더가 창 밖을 가리켜 결과를 저장하지 않았습니다.".into());
    }
    let mut name = format!("{}.md", base.trim());
    // A crash between writing the file and recording it leaves one behind.
    for count in 2.. {
        // Never follows a link and never replaces a file.
        let file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(folder.join(&name));
        match file {
            Ok(mut file) => {
                file.write_all(review::document(report).as_bytes())
                    .map_err(failed)?;
                break;
            }
            Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists && count < 100 => {
                name = format!("{} ({count}).md", base.trim());
            }
            Err(err) => return Err(failed(err)),
        }
    }
    Ok(name)
}

#[derive(Debug, PartialEq)]
enum Next {
    Finish(Ended),
    GiveUp(String),
    /// The user ended it.
    Stop(&'static str),
    /// The task's state changes to this, if it is known.
    GoOn(Option<TaskState>),
}

/// What follows from how a run looks. `silent` is how long it has been out of reach, and
/// `cancelled` how long ago it was told to stop.
fn next(state: RunState, silent: Duration, cancelled: Option<Duration>) -> Next {
    match state {
        RunState::OutOfReach(reason) if silent > PATIENCE => Next::GiveUp(reason),
        RunState::Cancelled => Next::Stop(STOPPED),
        RunState::Ended(_) if cancelled.is_some() => Next::Stop(STOPPED),
        RunState::Ended(ended) => Next::Finish(ended),
        _ if cancelled.is_some_and(|since| since > CANCEL_TIMEOUT) => {
            Next::Stop("중단을 요청했지만 끝났는지 확인하지 못했습니다.")
        }
        RunState::Asking => Next::GoOn(Some(TaskState::Feedback)),
        RunState::Spent(_) => Next::GoOn(Some(TaskState::Waiting)),
        RunState::Working => Next::GoOn(Some(TaskState::Running)),
        RunState::OutOfReach(_) | RunState::Unknown => Next::GoOn(None),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_run_is_followed_until_it_ends_or_is_lost() {
        let soon = Duration::from_secs(1);
        let lost = || RunState::OutOfReach("없음".into());
        assert_eq!(next(lost(), PATIENCE, None), Next::GoOn(None));
        let late = PATIENCE + soon;
        assert_eq!(next(lost(), late, None), Next::GiveUp("없음".into()));

        let now = Duration::ZERO;
        assert_eq!(next(RunState::Unknown, now, None), Next::GoOn(None));
        for (state, shown) in [
            (RunState::Working, TaskState::Running),
            (RunState::Asking, TaskState::Feedback),
            (RunState::Spent(vec![]), TaskState::Waiting),
        ] {
            assert_eq!(next(state, now, None), Next::GoOn(Some(shown)));
        }

        let ended = Ended {
            succeeded: false,
            workspace: None,
            steps: vec![],
        };
        let state = || RunState::Ended(ended.clone());
        assert_eq!(next(state(), now, None), Next::Finish(ended.clone()));
        assert_eq!(next(state(), now, Some(soon)), Next::Stop(STOPPED));
        assert_eq!(next(RunState::Cancelled, now, None), Next::Stop(STOPPED));

        // It gets time to stop, and is not called stopped if nobody knows.
        let working = || RunState::Working;
        let running = Next::GoOn(Some(TaskState::Running));
        assert_eq!(next(working(), now, Some(CANCEL_TIMEOUT)), running);
        let Next::Stop(reason) = next(working(), now, Some(CANCEL_TIMEOUT + soon)) else {
            panic!("it goes on forever");
        };
        assert_ne!(reason, STOPPED);
    }
}
