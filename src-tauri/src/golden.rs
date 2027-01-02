//! Tries bots on their golden sets. Evoroute runs the bot on every example, under the same limits as
//! in a workflow, and then the app marks each answer: texts and commands by itself, and the rest by
//! asking an agent that judges. The rules are in `core/golden.rs`.
//!
//! What was started is kept in a file, and `watch` goes on with it when the app is opened again. The
//! files are where no agent can read them, because they hold the expected answers.

use std::collections::HashMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::sync::{Mutex, MutexGuard};
use std::thread;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tauri::WebviewWindow;

use crate::agents::{readable, Caller};
use crate::attention::{now, Item, Open, Turn};
use crate::chain::MOST_OF_A_RESULT;
use crate::changes::{Projects, Since};
use crate::core::golden::{passed, question, schema, By, Example, Golden, Judged, Mark, JUDGE};
use crate::core::ports::{Request, Runs};
use crate::core::workflow::Bot;
use crate::evoroute::runs::Engine;
use crate::evoroute::{checked, Agent, Evoroute, Mode};
use crate::language;
use crate::learn::NOT_ITS_FAULT;
use crate::space::{replace_file, Space};
use crate::workflows::{
    workflows_for, Choice, Level, Node, Worker, Workflow, Workflows, MAX_NODES,
};

/// In front of the ids that Evoroute knows trials by.
const TRIAL: &str = "deskweave-trial-";
const FOLDER: &str = "golden";
const SUMMARIES: &str = "summaries";
const SET: &str = "set";
/// The oldest evaluations of a bot are deleted beyond this.
const MOST_KEPT: usize = 50;
const JUDGE_TIMEOUT: Duration = Duration::from_secs(5 * 60);
const LOOK_EVERY: Duration = Duration::from_secs(3);
/// After something did not work, such as when Evoroute takes no more runs in this hour.
const LOOK_LATER: Duration = Duration::from_secs(60);

pub(crate) const NOBODY_ANSWERS: &str = "# 물어볼 사람이 없음\n지금은 물음에 답할 사용자가 없습니다. 꼭 물어야 할 것이 있으면 그 물음을 최종 답으로 적습니다.";

/// Files are read, changed and written by the watcher and by the user's clicks.
static CHANGING: Mutex<()> = Mutex::new(());

fn changing() -> MutexGuard<'static, ()> {
    CHANGING.lock().unwrap_or_else(|err| err.into_inner())
}

pub(crate) fn is_trial(workflow: &str) -> bool {
    workflow.starts_with(TRIAL)
}

/// One time that a bot was tried on its whole set, with everything as it was then.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct Evaluation {
    pub id: String,
    pub bot: Bot,
    /// The model it ran on, also if that came from the difficulty.
    pub choice: Choice,
    pub judge: Choice,
    pub folder: String,
    pub begun: u64,
    pub ended: Option<u64>,
    /// Whether the user stopped it.
    pub stopped: bool,
    /// Why it does not go on right now.
    pub problem: Option<String>,
    pub trials: Vec<Trial>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct Trial {
    pub example: Example,
    pub state: TrialState,
    /// Evoroute's run. Trials of a bot that only reads share one.
    pub mission: Option<String>,
    pub attempt: Option<String>,
    pub answer: String,
    /// The code that the bot changed.
    pub changes: Option<String>,
    /// Where it changed that.
    pub copy: Option<String>,
    /// Why there is no answer or no judgement. Evoroute's word for it, or a sentence.
    pub error: Option<String>,
    /// How long the bot took.
    pub ms: Option<u64>,
    pub marks: Vec<Mark>,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum TrialState {
    Waiting,
    Running,
    /// The bot has answered, and the judge has not yet.
    Judging,
    Done,
    /// The bot did not get to an answer. That counts against it.
    Failed,
    /// It could not be tried, which says nothing about the bot.
    Skipped,
    /// The judge gave no answer.
    Unjudged,
}

/// What the lists show of an evaluation.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct Summary {
    pub id: String,
    pub bot: String,
    pub name: String,
    pub choice: Choice,
    pub begun: u64,
    pub ended: Option<u64>,
    pub stopped: bool,
    pub problem: Option<String>,
    pub total: usize,
    pub passed: usize,
    pub failed: usize,
    /// How many of them are over, whatever came of them.
    pub over: usize,
}

impl Trial {
    fn new(example: Example) -> Self {
        Self {
            example,
            state: TrialState::Waiting,
            mission: None,
            attempt: None,
            answer: String::new(),
            changes: None,
            copy: None,
            error: None,
            ms: None,
            marks: Vec::new(),
        }
    }

    /// Whether the bot still has to answer.
    fn is_open(&self) -> bool {
        matches!(self.state, TrialState::Waiting | TrialState::Running)
    }

    fn is_over(&self) -> bool {
        !self.is_open() && self.state != TrialState::Judging
    }

    /// None if nobody can tell yet, or if it says nothing about the bot.
    fn passed(&self) -> Option<bool> {
        match self.state {
            TrialState::Done => passed(&self.marks),
            TrialState::Failed => Some(false),
            _ => None,
        }
    }

    fn end(&mut self, state: TrialState, error: &str) {
        self.state = state;
        self.error = Some(error.to_string());
    }
}

impl Evaluation {
    /// Which trials share a run of Evoroute. Changes must not meet, so each of those is alone.
    fn at_once(&self) -> usize {
        match self.bot.mode {
            Mode::Ask => MAX_NODES,
            Mode::Change => 1,
        }
    }

    fn summary(&self) -> Summary {
        let count = |wanted: bool| {
            let trials = self.trials.iter();
            trials.filter(|it| it.passed() == Some(wanted)).count()
        };
        Summary {
            id: self.id.clone(),
            bot: self.bot.id.clone(),
            name: self.bot.name.clone(),
            choice: self.choice.clone(),
            begun: self.begun,
            ended: self.ended,
            stopped: self.stopped,
            problem: self.problem.clone(),
            total: self.trials.len(),
            passed: count(true),
            failed: count(false),
            over: self.trials.iter().filter(|it| it.is_over()).count(),
        }
    }

    fn workflow(&self, group: usize) -> Workflow {
        let size = self.at_once();
        let trials = self.trials.iter().skip(group * size).take(size);
        let node = |trial: &Trial| Node {
            id: trial.example.id.clone(),
            name: trial.example.id.clone(),
            prompt: trial.example.prompt.clone(),
            mode: self.bot.mode,
            worker: Worker::Choice(self.choice.clone()),
            after: Vec::new(),
            check: trial.example.command(&self.bot).to_string(),
            tidy: false,
            review: false,
            bot: Some(Box::new(self.bot.clone())),
            x: 0.0,
            y: 0.0,
        };
        Workflow {
            id: self.id.clone(),
            name: self.bot.name.clone(),
            nodes: trials.map(node).collect(),
            given: Vec::new(),
            files: Vec::new(),
        }
    }
}

impl Workflows {
    fn golden_folder(&self) -> PathBuf {
        self.dirs().records.join(FOLDER)
    }

    fn golden_file(&self, bot: &str, name: &str) -> Result<PathBuf, String> {
        let folder = self.golden_folder().join(checked(bot)?);
        Ok(folder.join(format!("{}.json", checked(name)?)))
    }

    fn summary_file(&self, bot: &str, id: &str) -> Result<PathBuf, String> {
        let name = format!("{}-{}.json", checked(bot)?, checked(id)?);
        Ok(self.golden_folder().join(SUMMARIES).join(name))
    }

    /// An empty set if the bot has none yet.
    pub fn golden(&self, bot: &str) -> Result<Golden, String> {
        let known = read(&self.golden_file(bot, SET)?)?;
        Ok(known.unwrap_or_else(|| Golden {
            folder: self.dirs().root.display().to_string(),
            level: Level::Med,
            judge: Choice::default_of(Agent::Claude),
            examples: Vec::new(),
        }))
    }

    pub fn save_golden(&self, bot: &str, golden: &Golden) -> Result<(), String> {
        golden.check()?;
        self.can_judge(&golden.judge)?;
        write(&self.golden_file(bot, SET)?, golden)
    }

    fn can_judge(&self, judge: &Choice) -> Result<(), String> {
        match (judge.agent, self.dirs().space) {
            (Agent::Claude, _) | (Agent::Codex, Space::Personal) => Ok(()),
            (Agent::Codex, Space::Work) => {
                Err("이 창에서는 Claude Code만 심사를 맡을 수 있습니다.".into())
            }
            _ => Err("심사는 Claude Code나 Codex만 맡을 수 있습니다.".into()),
        }
    }

    /// Of one bot, or of all. Newest first.
    pub fn evaluations(&self, bot: Option<&str>) -> Result<Vec<Summary>, String> {
        let entries = match fs::read_dir(self.golden_folder().join(SUMMARIES)) {
            Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
            entries => entries.map_err(|err| format!("평가를 읽지 못했습니다: {err}"))?,
        };
        let mut all: Vec<Summary> = Vec::new();
        for path in entries.flatten().map(|entry| entry.path()) {
            if path.extension().is_some_and(|kind| kind == "json") {
                all.extend(read::<Summary>(&path)?);
            }
        }
        all.retain(|it| bot.is_none_or(|bot| it.bot == bot));
        all.sort_by(|a, b| b.begun.cmp(&a.begun).then_with(|| b.id.cmp(&a.id)));
        Ok(all)
    }

    pub fn evaluation(&self, bot: &str, id: &str) -> Result<Evaluation, String> {
        read(&self.golden_file(bot, id)?)?.ok_or("평가를 찾지 못했습니다.".to_string())
    }

    fn keep(&self, evaluation: &Evaluation) -> Result<(), String> {
        let (bot, id) = (&evaluation.bot.id, &evaluation.id);
        write(&self.golden_file(bot, id)?, evaluation)?;
        write(&self.summary_file(bot, id)?, &evaluation.summary())
    }

    fn drop_evaluation(&self, bot: &str, id: &str) -> Result<(), String> {
        // The list goes by the summaries, so an evaluation without one is as good as gone.
        for file in [self.summary_file(bot, id)?, self.golden_file(bot, id)?] {
            match fs::remove_file(&file) {
                Err(err) if err.kind() != io::ErrorKind::NotFound => {
                    return Err(format!("{}: {err}", file.display()))
                }
                _ => {}
            }
        }
        Ok(())
    }

    /// Reads it again before the change, because the user or the watcher may have changed it since.
    fn change(
        &self,
        bot: &str,
        id: &str,
        change: impl FnOnce(&mut Evaluation) -> Result<(), String>,
    ) -> Result<Evaluation, String> {
        let _changing = changing();
        let before = self.evaluation(bot, id)?;
        let mut evaluation = before.clone();
        change(&mut evaluation)?;
        if !evaluation.trials.iter().all(Trial::is_over) {
            evaluation.ended = None;
        } else if evaluation.ended.is_none() {
            evaluation.ended = Some(now());
            evaluation.problem = None;
        }
        if evaluation != before {
            self.keep(&evaluation)?;
        }
        Ok(evaluation)
    }

    pub(crate) fn is_on_trial(&self, bot: &str) -> Result<bool, String> {
        let known = self.evaluations(Some(bot))?;
        Ok(known.iter().any(|it| it.ended.is_none()))
    }

    pub(crate) fn forget_golden(&self, bot: &str) -> Result<(), String> {
        for summary in self.evaluations(Some(bot))? {
            self.drop_evaluation(bot, &summary.id)?;
        }
        match fs::remove_dir_all(self.golden_folder().join(checked(bot)?)) {
            Err(err) if err.kind() != io::ErrorKind::NotFound => {
                Err(format!("봇의 골든셋을 지우지 못했습니다: {err}"))
            }
            _ => Ok(()),
        }
    }

    /// Tries the bot as it is saved now on its whole set.
    pub fn evaluate(&self, bot: &str) -> Result<Evaluation, String> {
        static STARTING: Mutex<()> = Mutex::new(());
        let _starting = STARTING.lock().unwrap_or_else(|err| err.into_inner());
        let golden = self.golden(bot)?;
        let known = self.bots()?.bots;
        let bot = known
            .into_iter()
            .find(|it| it.id == bot)
            .ok_or("봇을 찾지 못했습니다. 먼저 저장해 주세요.")?;
        if self.engine.is_far() {
            return Err("다른 컴퓨터의 Evoroute에서는 봇을 평가할 수 없습니다.".into());
        }
        if self.is_on_trial(&bot.id)? {
            return Err("이 봇을 이미 평가하고 있습니다.".into());
        }
        if golden.examples.is_empty() {
            return Err("골든셋에 예제를 먼저 추가해 주세요.".into());
        }
        golden.check()?;
        self.can_judge(&golden.judge)?;
        if let Some(at) = golden.examples.iter().position(|it| !it.suits(&bot)) {
            return Err(format!(
                "{}번 예제: 확인 명령은 수정하는 봇에서만 돌기 때문에 이 봇을 채점할 기준이 없습니다.",
                at + 1
            ));
        }
        let choice = match &bot.choice {
            Some(choice) => choice.clone(),
            None => self
                .levels()?
                .get(golden.level)
                .cloned()
                .ok_or("난이도별 모델을 먼저 정해 주세요.")?,
        };
        self.reach()?;
        let evaluation = Evaluation {
            id: format!("g{:x}", now()),
            bot,
            choice,
            judge: golden.judge,
            folder: self.engine.folder(golden.folder.trim()),
            begun: now(),
            ended: None,
            stopped: false,
            problem: None,
            trials: golden.examples.into_iter().map(Trial::new).collect(),
        };
        let (bot, id) = (evaluation.bot.id.clone(), evaluation.id.clone());
        self.keep(&evaluation)?;
        if let Err(err) = self.begin(&bot, &id, 0) {
            self.drop_evaluation(&bot, &id)?;
            return Err(err);
        }
        for old in self.evaluations(Some(&bot))?.iter().skip(MOST_KEPT) {
            self.drop_evaluation(&bot, &old.id)?;
        }
        self.evaluation(&bot, &id)
    }

    fn reach(&self) -> Result<(), String> {
        let engine = Engine {
            home: self.dirs().home.clone(),
            space: self.dirs().space,
        };
        engine.reach()
    }

    /// Starts the run for one group of trials.
    fn begin(&self, bot: &str, id: &str, group: usize) -> Result<(), String> {
        // The user's click and the watcher can both get here.
        static BEGINNING: Mutex<()> = Mutex::new(());
        let _beginning = BEGINNING.lock().unwrap_or_else(|err| err.into_inner());
        let evaluation = self.evaluation(bot, id)?;
        let size = evaluation.at_once();
        let first = evaluation.trials.get(group * size);
        if first.is_none_or(|trial| trial.mission.is_some() || !trial.is_open()) {
            return Ok(());
        }
        let id = format!("{TRIAL}{}-{group}", evaluation.id);
        // A crash may have come between the start and writing it down.
        let path = format!("/api/missions?workflow={id}&limit=1");
        let known = self.engine.call("GET", &path, None)?;
        let known = known["missions"][0]["id"].as_str().map(str::to_string);
        let mission = match known {
            Some(mission) => mission,
            None => {
                let published = self.publish_for(&evaluation.workflow(group), &id)?;
                let title = format!("평가 · {}", evaluation.bot.name);
                let inputs = json!({ "folder": evaluation.folder });
                let started = self.start(&published, inputs, &title)?;
                let mission = started["id"].as_str().ok_or("실행 ID를 받지 못했습니다.")?;
                mission.to_string()
            }
        };
        let changed = self.change(&evaluation.bot.id, &evaluation.id, |it| {
            for trial in it.trials.iter_mut().skip(group * size).take(size) {
                trial.mission = Some(mission.clone());
            }
            it.problem = None;
            Ok(())
        })?;
        if changed.stopped {
            self.engine.cancel(&mission)?;
        }
        Ok(())
    }

    /// Goes on with every evaluation that is under way. Returns whether there was one.
    pub fn go_on_trials(&self) -> Result<bool, String> {
        let mut open = self.evaluations(None)?;
        open.retain(|it| it.ended.is_none());
        if open.is_empty() {
            return Ok(false);
        }
        let mut result = Ok(true);
        for Summary { bot, id, .. } in open {
            let gone = self.reach().and_then(|()| self.go_on_trial(&bot, &id));
            if let Err(err) = gone {
                // It may be gone with its bot.
                let _ = self.change(&bot, &id, |it| {
                    it.problem = Some(err.clone());
                    Ok(())
                });
                result = Err(err);
            }
        }
        result
    }

    /// Takes what the bot has answered, and asks the judge about one answer.
    fn go_on_trial(&self, bot: &str, id: &str) -> Result<(), String> {
        let mut evaluation = self.evaluation(bot, id)?;
        // One run at a time. The others would only wait in Evoroute.
        if let Some(at) = evaluation.trials.iter().position(Trial::is_open) {
            match evaluation.trials[at].mission.clone() {
                Some(mission) => evaluation = self.collect(&evaluation, &mission)?,
                None => {
                    self.begin(bot, id, at / evaluation.at_once())?;
                    evaluation = self.evaluation(bot, id)?;
                }
            }
        }
        let waits = |trial: &&Trial| trial.state == TrialState::Judging;
        match evaluation.trials.iter().find(waits) {
            Some(trial) => self.judge(&evaluation, trial),
            None => Ok(()),
        }
    }

    fn collect(&self, evaluation: &Evaluation, mission: &str) -> Result<Evaluation, String> {
        let detail = self.engine.mission(mission)?;
        let status = detail["mission"]["status"].as_str().unwrap_or_default();
        let over = !detail["mission"]["finished_at"].is_null();
        if status == "waiting_input" {
            self.engine.cancel(mission)?;
        }
        let mut found: HashMap<String, Trial> = HashMap::new();
        let of_mission = |trial: &&Trial| trial.mission.as_deref() == Some(mission);
        for trial in evaluation.trials.iter().filter(of_mission) {
            if !trial.is_open() {
                continue;
            }
            let steps = detail["steps"].as_array().into_iter().flatten();
            let step = steps
                .into_iter()
                .find(|step| step["step_id"] == trial.example.id.as_str());
            let step = step.unwrap_or(&Value::Null);
            let mut trial = trial.clone();
            match step["status"].as_str().unwrap_or_default() {
                "succeeded" | "failed" => self.take(evaluation, &mut trial, step)?,
                _ if over => trial.end(TrialState::Skipped, "실행이 끝나기 전에 멈췄습니다."),
                "running" => trial.state = TrialState::Running,
                _ => {}
            }
            found.insert(trial.example.id.clone(), trial);
        }
        self.change(&evaluation.bot.id, &evaluation.id, |it| {
            it.problem =
                (status == "waiting_quota").then(|| "사용량이 회복되면 이어서 합니다.".to_string());
            for trial in it.trials.iter_mut().filter(|trial| trial.is_open()) {
                if let Some(next) = found.remove(&trial.example.id) {
                    *trial = next;
                }
            }
            Ok(())
        })
    }

    /// Reads what the bot came to, and marks what needs no judge.
    fn take(&self, evaluation: &Evaluation, trial: &mut Trial, step: &Value) -> Result<(), String> {
        let attempts = step["attempts"].as_array();
        let Some(last) = attempts.and_then(|all| all.last()) else {
            trial.end(TrialState::Skipped, "launch");
            return Ok(());
        };
        let id = last["id"].as_str().unwrap_or_default();
        let detail = self.engine.attempt(id)?;
        trial.attempt = Some(id.to_string());
        trial.ms = last["started_at"]
            .as_u64()
            .zip(last["finished_at"].as_u64())
            .map(|(from, to)| to.saturating_sub(from));
        let answer = detail["final_output"]["text"].as_str().unwrap_or_default();
        trial.answer = shortened(answer);

        let mut checks = detail["verifications"].as_array().into_iter().flatten();
        let command = checks
            .rfind(|check| check["type"] == "command")
            .map(|check| Mark {
                by: By::Command,
                what: trial.example.command(&evaluation.bot).to_string(),
                passed: Some(check["verdict"] == "pass"),
                reason: shortened(check["evidence"].as_str().unwrap_or_default()),
                own: None,
            });
        // A failed command fails the step, but the bot did answer.
        let refused = command.as_ref().is_some_and(|it| it.passed == Some(false));
        if step["status"] != "succeeded" && !refused {
            let class = last["fail_class"].as_str().unwrap_or("agent_error");
            let state = if NOT_ITS_FAULT.contains(&class) {
                TrialState::Skipped
            } else {
                TrialState::Failed
            };
            trial.end(state, class);
            return Ok(());
        }
        if evaluation.bot.mode == Mode::Change {
            let copy = last["workspace"].as_str().or(step["workspace"].as_str());
            let copy = copy.ok_or("봇이 일한 복제본을 찾지 못했습니다.")?;
            trial.changes = Some(self.changes_in(Path::new(copy))?);
            trial.copy = Some(copy.to_string());
        }
        trial.marks = trial.example.text_marks(&trial.answer);
        trial.marks.extend(command);
        trial.state = if trial.example.for_judge().is_empty() {
            TrialState::Done
        } else {
            TrialState::Judging
        };
        Ok(())
    }

    /// All that differs from where the bot began, as one patch.
    fn changes_in(&self, copy: &Path) -> Result<String, String> {
        let dirs = self.dirs();
        let projects = Projects::new(&dirs.home, dirs.space);
        let mut all = String::new();
        for file in projects.changes(copy, Some(Since::Job))?.files {
            let patch = projects.patch(copy, Since::Job, &file.path, file.old_path.as_deref())?;
            all += &patch.text;
            if all.len() > MOST_OF_A_RESULT {
                break;
            }
        }
        Ok(shortened(&all))
    }

    fn judge(&self, evaluation: &Evaluation, trial: &Trial) -> Result<(), String> {
        let dirs = self.dirs();
        let example = &trial.example;
        let folder = trial.copy.as_ref().unwrap_or(&evaluation.folder);
        let request = Request {
            choice: &evaluation.judge,
            role: JUDGE,
            prompt: question(example, &trial.answer, trial.changes.as_deref()),
            schema: schema(),
            folder: &readable(folder, dirs),
            files: &[],
            timeout: JUDGE_TIMEOUT,
            stopped: &AtomicBool::new(false),
        };
        let caller = Caller::new(&dirs.home, dirs.space);
        let judged = caller.ask(&request, |judged: &Judged| judged.check(example));
        self.change(&evaluation.bot.id, &evaluation.id, |it| {
            let waits =
                |it: &&mut Trial| it.example.id == example.id && it.state == TrialState::Judging;
            // The user may have stopped it meanwhile.
            if let Some(trial) = it.trials.iter_mut().find(waits) {
                match judged {
                    Ok(judged) => {
                        trial.marks.extend(judged.marks(example));
                        trial.state = TrialState::Done;
                        trial.error = None;
                    }
                    Err(err) => trial.end(TrialState::Unjudged, &err),
                }
            }
            Ok(())
        })?;
        Ok(())
    }

    /// What has ended by now stays.
    pub fn stop_evaluation(&self, bot: &str, id: &str) -> Result<Evaluation, String> {
        let before = self.evaluation(bot, id)?;
        let stopped = self.change(bot, id, |it| {
            if it.ended.is_some() {
                return Ok(());
            }
            it.stopped = true;
            for trial in it.trials.iter_mut().filter(|trial| !trial.is_over()) {
                let state = match trial.state {
                    TrialState::Judging => TrialState::Unjudged,
                    _ => TrialState::Skipped,
                };
                trial.end(state, "canceled");
            }
            Ok(())
        })?;
        let mut open = before.trials.iter().filter(|trial| trial.is_open());
        if let Some(mission) = open.find_map(|trial| trial.mission.as_ref()) {
            self.engine.cancel(mission)?;
        }
        Ok(stopped)
    }

    /// The user's own word on one mark. None takes it back.
    pub fn mark(
        &self,
        bot: &str,
        id: &str,
        example: &str,
        mark: usize,
        own: Option<bool>,
    ) -> Result<Evaluation, String> {
        self.change(bot, id, |it| {
            let trial = it.trials.iter_mut().find(|it| it.example.id == example);
            let mark = trial.and_then(|trial| trial.marks.get_mut(mark));
            mark.ok_or("채점을 찾지 못했습니다.")?.own = own;
            Ok(())
        })
    }

    /// Asks the judge again about the answers that it has not judged.
    pub fn judge_again(&self, bot: &str, id: &str) -> Result<Evaluation, String> {
        self.change(bot, id, |it| {
            for trial in &mut it.trials {
                if trial.state == TrialState::Unjudged {
                    trial.state = TrialState::Judging;
                    trial.error = None;
                    it.stopped = false;
                }
            }
            Ok(())
        })
    }

    /// The evaluations that go on, and those that ended after `since`.
    pub(crate) fn trials(&self, since: u64) -> Result<Vec<Item>, String> {
        let item = |it: Summary| {
            let detail = match (&it.problem, it.ended) {
                (Some(problem), _) => problem.clone(),
                (None, None) => format!("예제 {}개 중 {}개 끝남", it.total, it.over),
                (None, Some(_)) => format!("예제 {}개 중 {}개 통과", it.total, it.passed),
            };
            let turn = match (it.ended, &it.problem) {
                (Some(_), _) => Turn::Done,
                (None, Some(_)) => Turn::Waiting,
                (None, None) => Turn::Working,
            };
            Item {
                id: format!("run:golden:{}:{turn:?}", it.id),
                turn,
                agent: language::say("봇 평가", &[]),
                title: it.name,
                detail: Some(detail),
                since: Some(it.ended.unwrap_or(it.begun)),
                open: Open {
                    kind: "golden",
                    params: json!({ "bot": it.bot, "run": it.id }),
                },
            }
        };
        let mut all = self.evaluations(None)?;
        all.retain(|it| !it.stopped && it.ended.is_none_or(|ended| ended > since));
        Ok(all.into_iter().map(item).collect())
    }
}

fn read<T: for<'a> Deserialize<'a>>(path: &Path) -> Result<Option<T>, String> {
    match fs::read(path) {
        Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(None),
        read => read
            .and_then(|bytes| Ok(serde_json::from_slice(&bytes)?))
            .map(Some)
            .map_err(|err| format!("{}: {err}", path.display())),
    }
}

fn write(path: &Path, value: &impl Serialize) -> Result<(), String> {
    let content = serde_json::to_vec_pretty(value).map_err(|err| err.to_string())?;
    fs::create_dir_all(path.parent().unwrap_or(path))
        .and_then(|()| replace_file(path, &content))
        .map_err(|err| format!("{}: {err}", path.display()))
}

fn shortened(text: &str) -> String {
    match text.char_indices().nth(MOST_OF_A_RESULT) {
        Some((end, _)) => format!("{}\n(뒤는 생략)", &text[..end]),
        None => text.to_string(),
    }
}

/// Goes on with the evaluations of both windows for as long as the app is open. Each has a thread,
/// because an answer of the judge can take minutes.
pub fn watch(home: &Path) {
    for space in Space::ALL {
        let home = home.to_path_buf();
        thread::spawn(move || {
            let mut later = Instant::now();
            loop {
                thread::sleep(LOOK_EVERY);
                if Instant::now() < later {
                    continue;
                }
                let gone =
                    Evoroute::new(&home, space).and_then(|it| Workflows::new(it).go_on_trials());
                if let Err(err) = gone {
                    eprintln!(
                        "{} 창의 봇 평가를 이어 가지 못했습니다: {err}",
                        space.title()
                    );
                    later = Instant::now() + LOOK_LATER;
                }
            }
        });
    }
}

#[tauri::command(async)]
pub fn golden(window: WebviewWindow, bot: String) -> Result<Golden, String> {
    workflows_for(&window)?.golden(&bot)
}

#[tauri::command(async)]
pub fn golden_save(window: WebviewWindow, bot: String, golden: Golden) -> Result<(), String> {
    workflows_for(&window)?.save_golden(&bot, &golden)
}

#[tauri::command(async)]
pub fn golden_start(window: WebviewWindow, bot: String) -> Result<Evaluation, String> {
    workflows_for(&window)?.evaluate(&bot)
}

#[tauri::command(async)]
pub fn golden_stop(window: WebviewWindow, bot: String, id: String) -> Result<Evaluation, String> {
    workflows_for(&window)?.stop_evaluation(&bot, &id)
}

#[tauri::command(async)]
pub fn golden_runs(window: WebviewWindow, bot: String) -> Result<Vec<Summary>, String> {
    workflows_for(&window)?.evaluations(Some(&bot))
}

#[tauri::command(async)]
pub fn golden_run(window: WebviewWindow, bot: String, id: String) -> Result<Evaluation, String> {
    workflows_for(&window)?.evaluation(&bot, &id)
}

#[tauri::command(async)]
pub fn golden_mark(
    window: WebviewWindow,
    bot: String,
    id: String,
    example: String,
    mark: usize,
    own: Option<bool>,
) -> Result<Evaluation, String> {
    workflows_for(&window)?.mark(&bot, &id, &example, mark, own)
}

#[tauri::command(async)]
pub fn golden_judge_again(
    window: WebviewWindow,
    bot: String,
    id: String,
) -> Result<Evaluation, String> {
    workflows_for(&window)?.judge_again(&bot, &id)
}
