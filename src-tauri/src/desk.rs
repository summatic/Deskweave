//! One window's conversation with its secretary, and the tasks that came out of it. Everything is
//! written to the records before and after each step, so that a crash loses at most the step under
//! way, and nothing the user said.

use std::collections::{HashMap, HashSet};
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tauri::{AppHandle, Emitter, EventTarget, Manager, State, WebviewWindow};

use crate::accounts::{self, AccountStatus};
use crate::apply::{Applied, Work};
use crate::attention::{agent_name, Item, Open, Turn as Whose};
use crate::balance::{self, Handover, Hold, Pick, Role, MOST_HANDOVERS};
use crate::call::{readable, Caller};
use crate::changes::{Changed, Patch, Projects};
use crate::evoroute::{Agent, Evoroute, Status as EngineStatus};
use crate::kakao;
use crate::lead::{self, Lead, Order, Outcome, Plan, Report, Round, Status};
use crate::memory::{self, Context, Digest, Side, Topic};
use crate::records::{Send, SendState, Store};
use crate::review::{self, Note};
use crate::secretary::{self, Asked, Contacts, Said, Talk, Underway};
use crate::slack::Links;
use crate::space::{Space, SpaceDirs};
use crate::workflows::{Assistants, Choice, Workflows};

const POLL: Duration = Duration::from_secs(2);
/// How long Evoroute may be out of reach before a task stops waiting for it.
const PATIENCE: Duration = Duration::from_secs(5 * 60);
/// Evoroute gives an agent 10 seconds to stop.
const CANCEL_TIMEOUT: Duration = Duration::from_secs(30);
/// How long the answer to "is the secretary signed in" is good for.
const LOOK_AGAIN: Duration = Duration::from_secs(60);
/// How old the accounts' numbers may be when somebody is picked. One call uses up little.
const GOOD_FOR: Duration = Duration::from_secs(5 * 60);
/// How often to look whether something that waits can go on.
const LOOK_FOR_MORE: Duration = Duration::from_secs(5 * 60);
const WAIT_POLL: Duration = Duration::from_millis(200);
/// Evoroute takes requests up to 64 KB.
const MOST_REQUEST_BYTES: usize = 40_000;
const CLOSED: &str = "앱이 꺼져 멈췄습니다. 다시 시도해 주세요.";
/// Of a side chat, which is named after its first words.
const MOST_TITLE: usize = 40;
const STOPPED: &str = "중단했습니다.";

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum From {
    User,
    Secretary,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum TurnState {
    /// The user's words, not answered yet.
    Waiting,
    Done,
    /// Not answered. The words stay and can be tried again.
    Failed,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct Turn {
    pub id: String,
    pub from: From,
    pub text: String,
    /// Unix milliseconds.
    pub at: u64,
    pub state: TurnState,
    pub error: Option<String>,
    /// The task that this reply handed to a lead.
    pub task: Option<String>,
    /// Who wrote this reply.
    pub by: Option<Choice>,
    /// The side chat that it was said in. None for the main conversation.
    pub side: Option<String>,
    /// The side chat that the user took this over from. Nobody answers it.
    pub adopted: Option<String>,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum TaskState {
    Waiting,
    Running,
    Feedback,
    Done,
    Failed,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Stage {
    Planning,
    Running,
    Reporting,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Action {
    Approve,
    Reject,
    /// Do the work again as the comment says.
    Revise,
    /// The comment answers the lead's question.
    Answer,
    /// The user pressed "try again" on a task that had ended.
    Retry,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct Remark {
    pub action: Action,
    pub comment: String,
    pub at: u64,
}

/// One pass of the lead over a task: a plan, its run and the result.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(default)] // For passes recorded before a field was added.
pub struct Pass {
    pub plan: Option<Plan>,
    /// The workflow made from the plan. Each pass has its own, so its run can be found again.
    pub workflow: Option<String>,
    /// Evoroute's ID of the run.
    pub run: Option<String>,
    /// The copy that holds the run's changes.
    pub workspace: Option<String>,
    /// The original project's commit that the work started from. Only on a pass that did not go on
    /// from an earlier one's copy.
    pub base: Option<String>,
    /// The commit in `workspace` that holds the result, if it differs from the original.
    pub commit: Option<String>,
    /// The original had changed when the user approved, so nothing was applied.
    pub conflict: bool,
    /// Starts from the original again, because the pass before ended in a conflict.
    pub fresh: bool,
    /// When the changes went into the original project.
    pub applied: Option<u64>,
    pub report: Option<Report>,
    /// The written result, relative to the window's artifacts folder.
    pub artifact: Option<String>,
    /// The user's comments on parts of the result. They can change until there is a remark.
    pub notes: Vec<Note>,
    pub remark: Option<Remark>,
    /// The user ended the run, so it cannot go on.
    pub cancelled: bool,
    /// Every change of the lead, oldest first.
    pub handovers: Vec<Handover>,
    /// How many of them the user has seen and let go on.
    pub confirmed: usize,
    /// Set while no agent can go on.
    pub hold: Option<Hold>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct Task {
    pub id: String,
    pub order: Order,
    pub state: TaskState,
    pub stage: Option<Stage>,
    pub error: Option<String>,
    pub created: u64,
    pub updated: u64,
    /// Never empty. The last one is current.
    pub passes: Vec<Pass>,
}

/// Where a window's conversation and tasks are kept.
pub trait Records: std::marker::Send + Sync {
    /// All turns in the order they were said.
    fn turns(&self) -> Result<Vec<Turn>, String>;
    /// Adds what the user said, unless `request` was added before. Returns what is kept, and
    /// whether it is new.
    fn say(&self, request: &str, turn: Turn) -> Result<(Turn, bool), String>;
    fn set_turn(&self, id: &str, state: TurnState, error: Option<&str>) -> Result<(), String>;
    /// In one step: the user's turn `to` is done, `reply` follows, `task` begins, and `sends` wait.
    fn reply(
        &self,
        to: &str,
        reply: &Turn,
        task: Option<&Task>,
        sends: &[Send],
    ) -> Result<(), String>;
    /// All messages to agents in channels, in the order they were written.
    fn sends(&self) -> Result<Vec<Send>, String>;
    fn tasks(&self) -> Result<Vec<Task>, String>;
    /// Keeps the task as it now is. What it was before has to stay in the history.
    fn save_task(&self, task: &Task) -> Result<(), String>;
    /// Like `say`, and begins the side chat that `turn` is the first of.
    fn begin_side(&self, side: &Side, request: &str, turn: Turn) -> Result<(Turn, bool), String>;
    fn close_side(&self, id: &str, closed: bool) -> Result<(), String>;
    fn sides(&self) -> Result<Vec<Side>, String>;
    fn begin_topic(&self, topic: &Topic) -> Result<(), String>;
    fn topics(&self) -> Result<Vec<Topic>, String>;
    fn add_digest(&self, digest: &Digest) -> Result<(), String>;
    /// Of all conversations, oldest first.
    fn digests(&self) -> Result<Vec<Digest>, String>;
}

#[derive(Debug, Serialize)]
pub struct Chat {
    pub turns: Vec<Turn>,
    pub tasks: Vec<TaskView>,
    /// What was written to agents in channels.
    pub sends: Vec<Send>,
    pub sides: Vec<Side>,
    pub topics: Vec<Topic>,
    pub secretary: Secretary,
}

/// What the secretary would get of a conversation now, for the user to look at.
#[derive(Debug, Serialize)]
pub struct Memory {
    pub digest: Option<Digest>,
    /// How many turns only the digest covers.
    pub summarised: usize,
    /// How many turns go along word for word, and the first of them.
    pub verbatim: usize,
    pub verbatim_from: Option<String>,
    /// How many of the older ones do not fit, which happens only while they cannot be summarised.
    pub left_out: usize,
    /// Why the last summary did not come about.
    pub problem: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Secretary {
    pub ready: bool,
    pub model: Option<String>,
    /// Why it is not ready.
    pub problem: Option<String>,
    /// Set while what the user said waits because no agent can answer.
    pub hold: Option<Hold>,
}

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
    pub result: Option<ResultView>,
    /// How many passes came to a result. See `task_versions`.
    pub versions: usize,
    /// Of the current pass.
    pub handovers: Vec<Handover>,
    pub hold: Option<Hold>,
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
}

#[derive(Debug, Serialize)]
pub struct ArtifactView {
    pub title: String,
    pub path: String,
}

impl Task {
    fn new(id: String, order: Order) -> Self {
        let now = now();
        Self {
            id,
            order,
            state: TaskState::Waiting,
            stage: None,
            error: None,
            created: now,
            updated: now,
            passes: vec![Pass::default()],
        }
    }

    fn pass(&self) -> &Pass {
        self.passes.last().expect("a task has a pass")
    }

    fn pass_mut(&mut self) -> &mut Pass {
        self.passes.last_mut().expect("a task has a pass")
    }

    fn view(&self) -> TaskView {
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
            }),
            versions: self.passes.iter().filter(|it| it.report.is_some()).count(),
            handovers: pass.handovers.clone(),
            hold: pass.hold.clone(),
            created: self.created,
            updated: self.updated,
        }
    }

    /// Who the lead was last. None if it never changed.
    fn lead(&self) -> Option<&Choice> {
        let mut passes = self.passes.iter().rev();
        passes.find_map(|pass| Some(&pass.handovers.last()?.to))
    }

    /// Nothing while it runs, while a node asks, which the run tells by itself, or if the user ended it.
    fn news(&self) -> Option<Item> {
        let pass = self.pass();
        let decided = pass.remark.is_some();
        let (turn, detail) = match self.state {
            TaskState::Waiting => (Whose::Waiting, Some(pass.hold.as_ref()?.reason.clone())),
            TaskState::Feedback => {
                let report = pass.report.as_ref()?;
                let asked = report.feedback.as_ref().map(|it| it.question.clone());
                (Whose::Answer, asked.or(Some(report.conclusion.clone())))
            }
            TaskState::Done if !decided => (Whose::Done, None),
            TaskState::Failed if !decided && self.error.as_deref() != Some(STOPPED) => {
                (Whose::Done, Some("실패했습니다.".to_string()))
            }
            _ => return None,
        };
        Some(Item {
            id: format!("task:{}:{}", self.id, self.updated),
            turn,
            agent: "리드".into(),
            title: self.order.title.clone(),
            detail,
            since: Some(self.updated),
            open: Open {
                kind: "task",
                params: json!({ "task": self.id }),
            },
        })
    }

    fn underway(&self) -> Underway {
        let report = self.pass().report.as_ref();
        let state = match (self.state, report) {
            (TaskState::Waiting, _) if self.pass().hold.is_some() => {
                "인수 대기: 사용량이 회복되면 이어서 합니다"
            }
            (TaskState::Waiting, _) => "대기",
            (TaskState::Running, _) => "실행",
            (TaskState::Feedback, None) => "피드백 대기: 실행 중인 노드가 사용자에게 물었습니다",
            (TaskState::Feedback, _) => "피드백 대기",
            (TaskState::Done, _) => "완료",
            (TaskState::Failed, _) => "실패",
        };
        Underway {
            title: self.order.title.clone(),
            state: state.to_string(),
            conclusion: report.map(|report| report.conclusion.clone()),
            question: report
                .and_then(|report| report.feedback.as_ref())
                .map(|feedback| feedback.question.clone()),
            error: self.error.clone(),
            order: (!self.is_over()).then(|| self.order.text()),
        }
    }

    fn is_over(&self) -> bool {
        matches!(self.state, TaskState::Done | TaskState::Failed)
    }

    /// The passes that came to a result, for a lead that goes on from them.
    fn history(&self) -> Vec<Round> {
        self.passes
            .iter()
            .filter_map(|pass| {
                let report = pass.report.as_ref()?;
                let remark = pass.remark.as_ref()?;
                Some(Round {
                    conclusion: report.conclusion.clone(),
                    artifact: report.artifact.body.clone(),
                    next: report.next.clone(),
                    question: report.feedback.as_ref().map(|it| it.question.clone()),
                    feedback: match remark.action {
                        Action::Retry => "다시 해 주세요.".to_string(),
                        Action::Revise if remark.comment.is_empty() => {
                            "comments대로 고쳐 주세요.".to_string()
                        }
                        _ => remark.comment.clone(),
                    },
                    comments: review::comments(&pass.notes),
                    lost_changes: None,
                })
            })
            .collect()
    }

    /// The passes before `end` that build on each other's copies.
    fn chain(&self, end: usize) -> &[Pass] {
        let passes = &self.passes[..end];
        let start = passes.iter().rposition(|pass| pass.fresh);
        &passes[start.unwrap_or(0)..]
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
    fn work(&self, end: usize) -> Option<Work<'_>> {
        let chain = self.chain(end);
        let last = chain.iter().rev().find(|pass| pass.commit.is_some())?;
        Some(Work {
            copy: Path::new(last.workspace.as_deref()?),
            base: chain.iter().rev().find_map(|pass| pass.base.as_deref())?,
            commit: last.commit.as_deref()?,
        })
    }

    fn next_pass(&mut self) {
        let fresh = self.pass().conflict;
        self.passes.push(Pass {
            fresh,
            ..Pass::default()
        });
    }
}

/// What waits for the user among the messages to agents in channels.
fn send_news(send: &Send) -> Option<Item> {
    let what = match send.state {
        SendState::Feedback => "보낼 글",
        SendState::Failed => "보내지 못한 글",
        SendState::Unknown => "보냈는지 모르는 글",
        _ => return None,
    };
    Some(Item {
        id: format!("send:{}:{what}", send.id),
        turn: Whose::Answer,
        agent: match send.channel == kakao::CHANNEL {
            true => "카카오톡".into(),
            false => "Slack".into(),
        },
        title: format!("{}에게 {what}", send.agent_name),
        detail: Some(send.text.clone()),
        since: Some(send.at),
        open: Open {
            kind: "send",
            params: json!({ "send": send.id }),
        },
    })
}

struct Inner {
    home: PathBuf,
    space: Space,
    records: Arc<dyn Records>,
    /// What came in on KakaoTalk.
    rooms: Arc<kakao::Seen>,
    changed: Box<dyn Fn() + std::marker::Send + Sync>,
    /// Held while the secretary answers, so that it answers one thing after the other.
    talking: Mutex<()>,
    /// Held while the user's word on a result is carried out.
    deciding: Mutex<()>,
    /// Held while a task is read and written back.
    writing: Mutex<()>,
    /// The tasks that a thread works on, with the switch that stops each one.
    working: Mutex<HashMap<String, Arc<AtomicBool>>>,
    looked: Mutex<Looked>,
    /// What the accounts had left, and when that was read. Held while it is read, so that several
    /// threads ask once.
    left: Mutex<Option<(Instant, Arc<AccountStatus>)>>,
    /// Who answered last.
    talker: Mutex<Option<Agent>>,
    /// Counts what can end a hold early.
    nudges: AtomicUsize,
    /// Asked for every few seconds, so it is kept until something changes.
    news: Mutex<Option<News>>,
    /// Held while a conversation is summarised, so that digests follow each other.
    tidying: Mutex<()>,
    /// Why the last summary of a conversation failed.
    untidy: Mutex<HashMap<Option<String>, String>>,
}

/// What the user is told about the tasks outside the page.
#[derive(Clone, Default)]
pub struct News {
    pub items: Vec<Item>,
    /// The workflows of all passes. A task speaks for its runs once they have ended.
    pub workflows: HashSet<String>,
}

struct Looked {
    secretary: Secretary,
    at: Option<Instant>,
    looking: bool,
}

#[derive(Clone)]
pub struct Desk(Arc<Inner>);

impl Desk {
    /// Goes on with the runs that Evoroute kept working on while the app was closed. What the app
    /// itself was in the middle of is marked as failed, and the user decides whether to try again.
    pub fn open(
        home: &Path,
        space: Space,
        records: Arc<dyn Records>,
        changed: impl Fn() + std::marker::Send + Sync + 'static,
    ) -> Result<Self, String> {
        let desk = Self(Arc::new(Inner {
            home: home.to_path_buf(),
            space,
            records,
            rooms: Arc::default(),
            changed: Box::new(changed),
            talking: Mutex::default(),
            deciding: Mutex::default(),
            writing: Mutex::default(),
            working: Mutex::default(),
            looked: Mutex::new(Looked {
                secretary: Secretary {
                    ready: false,
                    model: None,
                    problem: Some("로그인되어 있는지 확인하고 있습니다.".into()),
                    hold: None,
                },
                at: None,
                looking: false,
            }),
            left: Mutex::default(),
            talker: Mutex::default(),
            nudges: AtomicUsize::new(0),
            news: Mutex::default(),
            tidying: Mutex::default(),
            untidy: Mutex::default(),
        }));
        for turn in desk.0.records.turns()? {
            if turn.state == TurnState::Waiting {
                let failed = TurnState::Failed;
                desk.0.records.set_turn(&turn.id, failed, Some(CLOSED))?;
            }
        }
        for task in desk.0.records.tasks()? {
            let pass = task.pass();
            let open = match task.state {
                TaskState::Waiting | TaskState::Running => true,
                TaskState::Feedback => pass.report.is_none(),
                TaskState::Done | TaskState::Failed => false,
            };
            if open && (pass.run.is_some() || pass.hold.is_some()) {
                desk.start(&task.id);
            } else if open {
                desk.fail(&task.id, CLOSED)?;
            }
        }
        Ok(desk)
    }

    pub fn chat(&self) -> Result<Chat, String> {
        self.look();
        Ok(Chat {
            turns: self.0.records.turns()?,
            tasks: self.0.records.tasks()?.iter().map(Task::view).collect(),
            sends: self.0.records.sends()?,
            sides: self.0.records.sides()?,
            topics: self.0.records.topics()?,
            secretary: lock(&self.0.looked).secretary.clone(),
        })
    }

    /// Keeps what the user said and lets the secretary answer. The same `request` counts once.
    pub fn say(&self, request: &str, text: &str) -> Result<Turn, String> {
        self.say_in(None, request, text)
    }

    /// As `say`, in a side chat.
    pub fn say_in(&self, side: Option<&str>, request: &str, text: &str) -> Result<Turn, String> {
        let turn = said_by_user(request, text)?;
        let turn = Turn {
            side: side.map(str::to_string),
            ..turn
        };
        if let Some(side) = side {
            self.0.records.close_side(side, false)?;
        }
        let (turn, new) = self.0.records.say(request, turn)?;
        if new {
            self.talk();
        }
        Ok(turn)
    }

    /// Begins a side chat with its first words. It knows the main conversation up to now.
    pub fn begin_side(&self, request: &str, text: &str) -> Result<Turn, String> {
        let turn = said_by_user(request, text)?;
        let turns = self.0.records.turns()?;
        let main = memory::of_side(&turns, None);
        let side = Side {
            id: new_id('s')?,
            title: text.split_whitespace().collect::<Vec<_>>().join(" "),
            after: main.last().map(|turn| turn.id.clone()),
            at: now(),
            closed: false,
        };
        let side = Side {
            title: side.title.chars().take(MOST_TITLE).collect(),
            ..side
        };
        let turn = Turn {
            side: Some(side.id.clone()),
            ..turn
        };
        let (turn, new) = self.0.records.begin_side(&side, request, turn)?;
        if new {
            self.talk();
        }
        Ok(turn)
    }

    /// Its words stay. Saying something in it opens it again.
    pub fn close_side(&self, side: &str) -> Result<(), String> {
        self.0.records.close_side(side, true)?;
        self.announce();
        Ok(())
    }

    /// Puts a conclusion of a side chat into the main conversation, in the user's name.
    pub fn adopt(&self, side: &str, request: &str, text: &str) -> Result<Turn, String> {
        let turn = Turn {
            state: TurnState::Done,
            adopted: Some(side.to_string()),
            ..said_by_user(request, text)?
        };
        let (turn, _) = self.0.records.say(request, turn)?;
        self.announce();
        Ok(turn)
    }

    /// The talk so far no longer goes along. Decisions, open questions and tasks still do.
    pub fn begin_topic(&self) -> Result<(), String> {
        let turns = self.0.records.turns()?;
        let main = memory::of_side(&turns, None);
        if main.iter().any(|turn| turn.state == TurnState::Waiting) {
            return Err("비서가 답을 쓰고 있습니다. 답이 온 뒤에 눌러 주세요.".into());
        }
        let last = main.last().ok_or("아직 나눈 대화가 없습니다.")?;
        let topics = self.0.records.topics()?;
        if topics.iter().any(|topic| topic.after == last.id) {
            return Err("이미 새 주제입니다.".into());
        }
        self.0.records.begin_topic(&Topic {
            after: last.id.clone(),
            at: now(),
        })?;
        self.announce();
        self.tidy_later(None);
        Ok(())
    }

    pub fn memory(&self, side: Option<&str>) -> Result<Memory, String> {
        let (turns, digests) = (self.0.records.turns()?, self.0.records.digests()?);
        let all = memory::of_side(&turns, side);
        let whole = all.len();
        let context = memory::context(all, &digests, side, None);
        let left_out = secretary::left_out(&said(&context, &self.0.records.sides()?));
        Ok(Memory {
            digest: context.digest.cloned(),
            summarised: whole - context.turns.len(),
            verbatim: context.turns.len() - left_out,
            verbatim_from: context.turns.get(left_out).map(|turn| turn.id.clone()),
            left_out,
            problem: lock(&self.0.untidy).get(&side.map(str::to_string)).cloned(),
        })
    }

    /// Takes one note out of what the secretary keeps in mind. What was said stays.
    pub fn forget(&self, side: Option<&str>, note: &str) -> Result<(), String> {
        let _tidying = lock(&self.0.tidying);
        let digests = self.0.records.digests()?;
        let of_side = |digest: &&Digest| digest.side.as_deref() == side;
        let latest = digests.iter().rev().find(of_side);
        let latest = latest.ok_or("정리한 기억이 없습니다.")?;
        let next = memory::without(latest, note, new_id('d')?)?;
        self.0.records.add_digest(&next)?;
        self.announce();
        Ok(())
    }

    fn tidy_later(&self, side: Option<String>) {
        let desk = self.clone();
        thread::spawn(move || desk.tidy(side.as_deref(), false));
    }

    /// Summarises what is due. If that fails, the turns go along as they are and the next call
    /// tries again.
    fn tidy(&self, side: Option<&str>, only_topics: bool) {
        let _tidying = lock(&self.0.tidying);
        let key = side.map(str::to_string);
        loop {
            match self.tidy_once(side, only_topics) {
                Ok(true) => self.announce(),
                Ok(false) => {
                    if !only_topics {
                        lock(&self.0.untidy).remove(&key);
                    }
                    return;
                }
                Err(problem) => {
                    lock(&self.0.untidy).insert(key, problem);
                    return;
                }
            }
        }
    }

    /// Returns whether there was something to do.
    fn tidy_once(&self, side: Option<&str>, only_topics: bool) -> Result<bool, String> {
        let records = &self.0.records;
        let (turns, digests) = (records.turns()?, records.digests()?);
        let topics = match side {
            None => records.topics()?,
            Some(_) => Vec::new(),
        };
        let context = memory::context(memory::of_side(&turns, side), &digests, side, None);
        if only_topics && !context.has_topic(&topics) {
            return Ok(false);
        }
        let Some(due) = memory::due(&context, &topics) else {
            return Ok(false);
        };
        let digest = memory::digest(
            &self.caller(),
            &self.secretary_now()?,
            &self.dirs().root,
            &context,
            &due,
            || new_id('d'),
        )?;
        records.add_digest(&digest)?;
        Ok(true)
    }

    pub fn say_again(&self, turn: &str) -> Result<(), String> {
        let turns = self.0.records.turns()?;
        let failed = turns
            .iter()
            .any(|known| known.id == turn && known.state == TurnState::Failed);
        if !failed {
            return Err("다시 시도할 수 없는 말입니다.".into());
        }
        self.0.records.set_turn(turn, TurnState::Waiting, None)?;
        self.talk();
        Ok(())
    }

    /// Tries a failed step again, or starts over if the run had ended.
    pub fn retry(&self, id: &str) -> Result<(), String> {
        self.update(id, |task| {
            if task.state != TaskState::Failed {
                return Err("실패한 작업만 다시 시도할 수 있습니다.".into());
            }
            let pass = task.pass_mut();
            if pass.report.is_some() || pass.cancelled {
                // A remark the user already made says more than the button.
                pass.remark.get_or_insert_with(|| Remark {
                    action: Action::Retry,
                    comment: String::new(),
                    at: now(),
                });
                task.next_pass();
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

    pub fn news(&self) -> Result<News, String> {
        let mut news = lock(&self.0.news);
        if let Some(news) = &*news {
            return Ok(news.clone());
        }
        let tasks = self.0.records.tasks()?;
        let passes = tasks.iter().flat_map(|task| &task.passes);
        let latest = News {
            items: tasks
                .iter()
                .filter_map(Task::news)
                .chain(self.0.records.sends()?.iter().filter_map(send_news))
                .collect(),
            workflows: passes.filter_map(|pass| pass.workflow.clone()).collect(),
        };
        *news = Some(latest.clone());
        Ok(latest)
    }

    /// Has to follow every change of the records.
    pub fn announce(&self) {
        *lock(&self.0.news) = None;
        (self.0.changed)();
    }

    pub fn assistants(&self) -> Result<Assistants, String> {
        self.workflows()?.assistants()
    }

    pub fn save_assistants(&self, assistants: &Assistants) -> Result<(), String> {
        self.workflows()?.save_assistants(assistants)?;
        self.look_again();
        self.announce();
        Ok(())
    }

    /// Reads anew what the accounts have left, also for whatever waits for that.
    pub fn look_again(&self) {
        *lock(&self.0.left) = None;
        lock(&self.0.looked).at = None;
        self.0.nudges.fetch_add(1, Ordering::Relaxed);
        self.look();
    }

    pub fn rooms(&self) -> Arc<kakao::Seen> {
        self.0.rooms.clone()
    }

    fn talk(&self) {
        self.announce();
        let desk = self.clone();
        thread::spawn(move || {
            let _talking = lock(&desk.0.talking);
            // The records fail only if the disk does, and the page then shows that by itself.
            while let Ok(true) = desk.answer_next() {
                desk.announce();
            }
        });
    }

    /// Returns whether something waited for an answer.
    fn answer_next(&self) -> Result<bool, String> {
        let records = &self.0.records;
        let mut turns = records.turns()?;
        let waiting = |turn: &Turn| turn.state == TurnState::Waiting;
        let Some(next) = turns.iter().position(waiting) else {
            return Ok(false);
        };
        // It comes last, also when other things were said since it first failed.
        let next = turns.remove(next);
        turns.retain(|turn| !waiting(turn));
        turns.push(next);
        let next = turns.last().expect("just added");
        // Fixed for the whole answer, so that it cannot name anybody who was not on its list.
        let contacts = Contacts::load(&self.dirs().settings);
        let heard = match contacts.asks_about_rooms(&next.text) {
            true => self.0.rooms.heard(),
            false => Vec::new(),
        };
        let heard_any = !heard.is_empty();
        // A new topic began, and the talk before it has not been put away yet.
        if next.side.is_none() {
            self.tidy(None, true);
        }
        match self.answer(&turns, &contacts, heard) {
            Ok((mut answer, by)) => {
                if heard_any {
                    answer.leave_it_to_the_user();
                }
                let task = match answer.task {
                    Some(handed) => Some(Task::new(new_id('t')?, handed.order(&next.text))),
                    None => None,
                };
                let reply = Turn {
                    id: new_id('c')?,
                    from: From::Secretary,
                    text: answer.reply,
                    at: now(),
                    state: TurnState::Done,
                    error: None,
                    task: task.as_ref().map(|task| task.id.clone()),
                    by: Some(by),
                    side: next.side.clone(),
                    adopted: None,
                };
                let sends: Vec<Send> = answer
                    .messages
                    .into_iter()
                    .filter_map(|message| message.send(&contacts, &reply, heard_any))
                    .collect::<Result<_, _>>()?;
                records.reply(&next.id, &reply, task.as_ref(), &sends)?;
                if let Some(task) = task {
                    self.start(&task.id);
                }
                self.tidy_later(next.side.clone());
            }
            Err(error) => {
                lock(&self.0.looked).at = None;
                records.set_turn(&next.id, TurnState::Failed, Some(&error))?;
            }
        }
        Ok(true)
    }

    /// Answers the last of `turns`, and says who did.
    fn answer(
        &self,
        turns: &[Turn],
        contacts: &Contacts,
        rooms: Vec<kakao::Heard>,
    ) -> Result<(secretary::Reply, Choice), String> {
        let next = turns.last().ok_or("답할 말이 없습니다.")?;
        let side = next.side.as_deref();
        let (digests, sides) = (self.0.records.digests()?, self.0.records.sides()?);
        let mut own = memory::context(memory::of_side(turns, side), &digests, side, None);
        // It may have failed before the digest that covers it, and is asked again now.
        if own.turns.last().is_none_or(|last| last.id != next.id) {
            own.turns.push(next);
        }
        let talk = |context: &Context| Talk {
            digest: context.digest.cloned(),
            said: said(context, &sides),
        };
        let begun = sides.iter().find(|known| Some(known.id.as_str()) == side);
        // A side chat without `after` began before anything was said in the main conversation.
        let main = begun.and_then(|side| side.after.as_deref()).map(|after| {
            let main = memory::of_side(turns, None);
            talk(&memory::context(main, &digests, None, Some(after)))
        });
        let tasks = self.0.records.tasks()?;
        let asked = Asked {
            talk: talk(&own),
            main,
            tasks: tasks.iter().map(Task::underway).collect(),
            projects: self.projects().list(),
            bots: self.workflows()?.bots()?.bots,
            agents: contacts.reachable(),
            rooms,
            sends: secretary::written(&self.0.records.sends()?),
        };
        self.as_secretary(|choice| {
            let never = AtomicBool::new(false);
            let answer = secretary::reply(&self.caller(), &self.dirs(), choice, &asked, &never)?;
            Ok((answer, choice.clone()))
        })
    }

    /// Calls the secretary with whoever has enough left, and waits if nobody has.
    fn as_secretary<T>(&self, call: impl Fn(&Choice) -> Result<T, String>) -> Result<T, String> {
        loop {
            let nudges = self.0.nudges.load(Ordering::Relaxed);
            let status = self.left(GOOD_FOR);
            let assistants = self.assistants()?;
            let last = *lock(&self.0.talker);
            let role = Role::Secretary;
            let choice = match balance::pick(self.0.space, &status, &assistants, role, last) {
                Pick::Use(choice) => choice,
                Pick::Wait(hold) => {
                    self.show_secretary(|secretary| secretary.hold = Some(hold.clone()));
                    self.wait(&hold, nudges, &AtomicBool::new(false))?;
                    continue;
                }
            };
            *lock(&self.0.talker) = Some(choice.agent);
            self.show_secretary(|secretary| {
                secretary.hold = None;
                secretary.model = Some(shown(&choice));
            });
            let answer = call(&choice);
            if answer.is_ok() || !self.ran_out(&choice) {
                return answer;
            }
        }
    }

    /// For what can be put off: who would answer now, without waiting for one.
    fn secretary_now(&self) -> Result<Choice, String> {
        let status = self.left(GOOD_FOR);
        let last = *lock(&self.0.talker);
        let role = Role::Secretary;
        match balance::pick(self.0.space, &status, &self.assistants()?, role, last) {
            Pick::Use(choice) => Ok(choice),
            Pick::Wait(hold) => Err(hold.reason),
        }
    }

    /// Calls the lead of a task with whoever has enough left. A change is written down first, and
    /// the new lead gets the same records as the one before it, so nothing that was done is lost.
    fn as_lead<T>(
        &self,
        id: &str,
        stage: Stage,
        stopped: &AtomicBool,
        call: impl Fn(&Choice) -> Result<T, String>,
    ) -> Result<T, String> {
        loop {
            let choice = self.lead(id, stopped)?;
            self.enter(id, stage)?;
            let answer = call(&choice);
            if answer.is_ok() || stopped.load(Ordering::Relaxed) || !self.ran_out(&choice) {
                return answer;
            }
        }
    }

    fn lead(&self, id: &str, stopped: &AtomicBool) -> Result<Choice, String> {
        loop {
            let nudges = self.0.nudges.load(Ordering::Relaxed);
            let status = self.left(GOOD_FOR);
            let assistants = self.assistants()?;
            let task = self.task(id)?;
            let last = task.lead().map(|lead| lead.agent);
            let role = Role::Lead;
            let choice = match balance::pick(self.0.space, &status, &assistants, role, last) {
                Pick::Use(choice) => choice,
                Pick::Wait(hold) => {
                    self.hold(id, hold.clone())?;
                    self.wait(&hold, nudges, stopped)?;
                    continue;
                }
            };
            let wanted = role.choice(&assistants);
            let before = task.lead().unwrap_or(wanted);
            if before.agent != choice.agent {
                let pass = task.pass();
                if pass.handovers.len() >= pass.confirmed + MOST_HANDOVERS {
                    return Err(format!(
                        "이 작업의 리드를 이미 {MOST_HANDOVERS}번 바꿨습니다. 다시 실행하면 이어서 합니다."
                    ));
                }
                let handover = Handover {
                    from: before.clone(),
                    to: choice.clone(),
                    reason: balance::reason(&status, before, &choice, wanted),
                    at: now(),
                };
                self.update(id, |task| {
                    task.pass_mut().handovers.push(handover);
                    Ok(())
                })?;
            }
            return Ok(choice);
        }
    }

    fn hold(&self, id: &str, hold: Hold) -> Result<(), String> {
        self.update(id, |task| {
            task.state = TaskState::Waiting;
            task.pass_mut().hold = Some(hold);
            Ok(())
        })
    }

    /// Until a plan should have started over, the user has changed something, or it is time to look
    /// whether that happened early.
    fn wait(&self, hold: &Hold, nudges: usize, stopped: &AtomicBool) -> Result<(), String> {
        let until = hold.until.map_or(LOOK_FOR_MORE, |until| {
            Duration::from_millis(until.saturating_sub(now())) + Duration::from_secs(5)
        });
        let deadline = Instant::now() + until.clamp(LOOK_AGAIN, LOOK_FOR_MORE);
        while Instant::now() < deadline && self.0.nudges.load(Ordering::Relaxed) == nudges {
            if stopped.load(Ordering::Relaxed) {
                return Err(STOPPED.into());
            }
            thread::sleep(WAIT_POLL);
        }
        // Whoever nudged may have read it already.
        self.left(WAIT_POLL);
        Ok(())
    }

    /// Whether a call failed because the agent has nothing left. Its own words for that change too
    /// often to be read.
    fn ran_out(&self, choice: &Choice) -> bool {
        balance::is_out(&self.left(Duration::ZERO), choice)
    }

    /// What the accounts have left, read again if it is older than `age`.
    fn left(&self, age: Duration) -> Arc<AccountStatus> {
        let mut left = lock(&self.0.left);
        if let Some((at, status)) = &*left {
            if at.elapsed() < age {
                return status.clone();
            }
        }
        let status = Arc::new(accounts::status(&self.dirs()));
        *left = Some((Instant::now(), status.clone()));
        status
    }

    fn show_secretary(&self, change: impl FnOnce(&mut Secretary)) {
        let mut looked = lock(&self.0.looked);
        let before = looked.secretary.clone();
        change(&mut looked.secretary);
        let changed = looked.secretary != before;
        drop(looked);
        if changed {
            self.announce();
        }
    }

    /// Works on a task in the background until it ends or needs the user.
    fn start(&self, id: &str) {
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
            let bots = flows.bots()?.bots;
            let plan = self.as_lead(id, Stage::Planning, stopped, |choice| {
                Lead {
                    caller: &self.caller(),
                    choice,
                    order: &task.order,
                    rounds: &rounds,
                    folder: &folder,
                    stopped,
                }
                .plan(self.0.space, &bots)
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
            self.reach_engine()?;
        }

        if self.task(id)?.pass().report.is_none() {
            let detail = self.follow(id, stopped)?;
            let task = self.task(id)?;
            let outcomes = self.outcomes(&task, &detail)?;
            let changed = detail["mission"]["workspace"].as_str();
            // Fixed now, so that what the user sees and approves cannot change afterwards.
            self.update(id, |task| {
                task.pass_mut().workspace = changed.map(str::to_string);
                Ok(())
            })?;
            let commit = self.commit(id)?;
            let folder = changed.map_or(folder, |changed| readable(changed, &dirs));
            let succeeded = detail["mission"]["status"] == "succeeded";
            let report = self.as_lead(id, Stage::Reporting, stopped, |choice| {
                Lead {
                    caller: &self.caller(),
                    choice,
                    order: &task.order,
                    rounds: &rounds,
                    folder: &folder,
                    stopped,
                }
                .report(&outcomes, succeeded)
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
        if let (true, Some(last)) = (task.pass().fresh, rounds.last_mut()) {
            last.lost_changes = task
                .work(task.passes.len() - 1)
                .and_then(|work| self.projects().work_text(work).ok());
        }
        rounds
    }

    /// Starts the plan's workflow, unless an earlier try did and its answer got lost.
    fn launch(
        &self,
        id: &str,
        flows: &Workflows,
        lead: &Choice,
        folder: &Path,
    ) -> Result<String, String> {
        self.reach_engine()?;
        let task = self.task(id)?;
        let plan = task.pass().plan.as_ref().ok_or("계획이 없습니다.")?;
        let flow_id = format!("{id}r{}", task.passes.len());
        let levels = flows.library()?.levels;
        let bots = flows.bots()?.bots;
        let mut flow = plan.workflow(&flow_id, &task.order.title, &levels, lead, &bots)?;
        let mut request = task.order.text();
        if request.len() > MOST_REQUEST_BYTES {
            for node in &mut flow.nodes {
                node.prompt += &format!("\n\n# 지시\n{request}");
            }
            request = "할 일 아래의 ‘지시’를 보세요.".to_string();
        }
        if let Some(run) = flows.runs(&flow_id)?["missions"][0]["id"].as_str() {
            return Ok(run.to_string());
        }
        if let Some(problem) = flows.save(&flow)? {
            return Err(format!("계획을 실행할 수 없습니다. {problem}"));
        }
        self.update(id, |task| {
            task.pass_mut().workflow = Some(flow_id.clone());
            Ok(())
        })?;
        let started = flows.run(&flow_id, &folder.display().to_string(), &request)?;
        let run = started["id"].as_str().ok_or("실행 ID를 받지 못했습니다.")?;
        Ok(run.to_string())
    }

    /// Waits until the run has ended and returns its details.
    fn follow(&self, id: &str, stopped: &AtomicBool) -> Result<Value, String> {
        let engine = self.engine()?;
        let run = self.task(id)?.pass().run.clone().unwrap_or_default();
        // The Evoroute run it stands at. Edits during a pause lead to a new one.
        let mut part = run.clone();
        self.enter(id, Stage::Running)?;
        let mut reached = Instant::now();
        let mut cancelled: Option<Instant> = None;
        loop {
            let detail = match self.workflows()?.run_detail(&run) {
                Ok(detail) => {
                    if let Some(last) = detail["mission"]["id"].as_str() {
                        part = last.to_string();
                    }
                    reached = Instant::now();
                    Some(detail)
                }
                Err(error) if reached.elapsed() > PATIENCE => return Err(error),
                Err(_) => None,
            };
            let status = detail
                .as_ref()
                .and_then(|detail| detail["mission"]["status"].as_str())
                .unwrap_or_default()
                .to_string();
            let status = status.as_str();
            let ended = [
                "succeeded",
                "failed",
                "canceled",
                "aborted_limit",
                "rejected",
            ];
            let ended = ended.contains(&status);
            let gave_up = cancelled.is_some_and(|at| at.elapsed() > CANCEL_TIMEOUT);
            if status == "canceled" || (cancelled.is_some() && (ended || gave_up)) {
                self.update(id, |task| {
                    task.pass_mut().cancelled = true;
                    Ok(())
                })?;
                return Err(if gave_up && !ended {
                    "중단을 요청했지만 끝났는지 확인하지 못했습니다.".into()
                } else {
                    STOPPED.into()
                });
            }
            if let Some(detail) = detail.filter(|_| ended) {
                return Ok(detail);
            }
            let state = match status {
                "waiting_input" | "waiting_review" => Some(TaskState::Feedback),
                "waiting_quota" => Some(TaskState::Waiting),
                "" => None,
                _ => Some(TaskState::Running),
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
            if stopped.load(Ordering::Relaxed)
                && cancelled.is_none()
                && engine.cancel(&part).is_ok()
            {
                cancelled = Some(Instant::now());
                continue;
            }
            thread::sleep(POLL);
        }
    }

    /// What each node said last.
    fn outcomes(&self, task: &Task, detail: &Value) -> Result<Vec<Outcome>, String> {
        let engine = self.engine()?;
        let plan = task.pass().plan.as_ref().ok_or("계획이 없습니다.")?;
        let steps = detail["steps"].as_array().cloned().unwrap_or_default();
        plan.nodes
            .iter()
            .map(|node| {
                let step = steps
                    .iter()
                    .find(|step| step["step_id"] == node.id.as_str());
                let step = step.cloned().unwrap_or_default();
                let last = step["attempts"].as_array().and_then(|all| all.last());
                let attempt = match last.and_then(|last| last["id"].as_str()) {
                    Some(attempt) => engine.attempt(attempt)?,
                    None => Value::Null,
                };
                Ok(Outcome {
                    name: node.name.clone(),
                    status: step["status"].as_str().unwrap_or("unknown").to_string(),
                    output: attempt["final_output"]["text"]
                        .as_str()
                        .unwrap_or_default()
                        .to_string(),
                    checks: json!({
                        "fail_class": attempt["attempt"]["fail_class"],
                        "verifications": attempt["verifications"],
                    }),
                })
            })
            .collect()
    }

    fn enter(&self, id: &str, stage: Stage) -> Result<(), String> {
        self.update(id, |task| {
            task.state = TaskState::Running;
            task.stage = Some(stage);
            task.pass_mut().hold = None;
            Ok(())
        })
    }

    fn fail(&self, id: &str, error: &str) -> Result<(), String> {
        self.update(id, |task| {
            task.state = TaskState::Failed;
            task.error = Some(error.to_string());
            task.pass_mut().hold = None;
            Ok(())
        })
    }

    pub(crate) fn task(&self, id: &str) -> Result<Task, String> {
        let tasks = self.0.records.tasks()?;
        tasks
            .into_iter()
            .find(|task| task.id == id)
            .ok_or_else(|| "없는 작업입니다.".to_string())
    }

    fn update(
        &self,
        id: &str,
        change: impl FnOnce(&mut Task) -> Result<(), String>,
    ) -> Result<(), String> {
        self.annotate(id, |task| {
            let before = task.clone();
            change(task)?;
            if *task != before {
                task.updated = now();
            }
            Ok(())
        })
    }

    /// For what is no news about the task. A later `updated` would tell the user of it again.
    pub(crate) fn annotate(
        &self,
        id: &str,
        change: impl FnOnce(&mut Task) -> Result<(), String>,
    ) -> Result<(), String> {
        {
            let _writing = lock(&self.0.writing);
            let before = self.task(id)?;
            let mut task = before.clone();
            change(&mut task)?;
            if task == before {
                return Ok(());
            }
            self.0.records.save_task(&task)?;
        }
        self.announce();
        Ok(())
    }

    /// Checks in the background whether the secretary is signed in, if that was not done lately.
    fn look(&self) {
        {
            let mut looked = lock(&self.0.looked);
            let fresh = looked.at.is_some_and(|at| at.elapsed() < LOOK_AGAIN);
            if fresh || looked.looking {
                return;
            }
            looked.looking = true;
        }
        let desk = self.clone();
        thread::spawn(move || {
            let secretary = desk.read_secretary();
            let mut looked = lock(&desk.0.looked);
            let secretary = Secretary {
                hold: looked.secretary.hold.clone(),
                ..secretary
            };
            let changed = looked.secretary != secretary;
            *looked = Looked {
                secretary,
                at: Some(Instant::now()),
                looking: false,
            };
            drop(looked);
            if changed {
                desk.announce();
            }
        });
    }

    fn read_secretary(&self) -> Secretary {
        let assistants = match self.assistants() {
            Ok(assistants) => assistants,
            Err(problem) => {
                return Secretary {
                    problem: Some(problem),
                    ..Secretary::default()
                }
            }
        };
        let status = self.left(LOOK_AGAIN);
        let last = *lock(&self.0.talker);
        let role = Role::Secretary;
        let choice = match balance::pick(self.0.space, &status, &assistants, role, last) {
            Pick::Use(choice) => choice,
            Pick::Wait(_) => assistants.secretary,
        };
        let problem = balance::problem(&status, choice.agent);
        Secretary {
            ready: problem.is_none(),
            model: Some(shown(&choice)),
            problem,
            hold: None,
        }
    }

    fn dirs(&self) -> SpaceDirs {
        SpaceDirs::new(&self.0.home, self.0.space)
    }

    fn projects(&self) -> Projects {
        Projects::new(&self.0.home, self.0.space)
    }

    fn caller(&self) -> Caller {
        Caller::new(&self.0.home, self.0.space)
    }

    fn engine(&self) -> Result<Evoroute, String> {
        Evoroute::new(&self.0.home, self.0.space)
    }

    fn reach_engine(&self) -> Result<(), String> {
        match self.engine()?.start()? {
            EngineStatus::Running { .. } => Ok(()),
            EngineStatus::Stopped { address, .. } => {
                Err(format!("Evoroute에 연결하지 못했습니다: {address}"))
            }
            EngineStatus::Outdated { version } => Err(format!(
                "실행 중인 Evoroute {version}이 오래됐습니다. 새 버전으로 다시 시작해 주세요."
            )),
        }
    }

    fn workflows(&self) -> Result<Workflows, String> {
        Ok(Workflows::new(self.engine()?))
    }
}

/// Both windows' desks. Opened once, when the app starts.
pub struct Desks(HashMap<Space, Result<(Desk, Arc<Store>), String>>);

impl Desks {
    /// Records that cannot be read keep one window's chat closed, and nothing else.
    pub fn open(app: &AppHandle) -> Result<Self, String> {
        let home = app.path().home_dir().map_err(|err| err.to_string())?;
        let open = |space: Space| {
            let dirs = SpaceDirs::new(&home, space);
            dirs.prepare(&SpaceDirs::new(&home, space.other()))
                .map_err(|err| format!("폴더 준비 실패: {err}"))?;
            let records = Arc::new(Store::open(&dirs)?);
            let app = app.clone();
            let desk = Desk::open(&home, space, records.clone(), move || {
                let window = EventTarget::webview_window(space.id());
                let _ = app.emit_to(window, "chat-changed", ());
                // The secretary may have written to somebody.
                if let Some(links) = app.try_state::<Links>() {
                    links.wake(space);
                }
            })?;
            Ok((desk, records))
        };
        let desks = Space::ALL.into_iter().map(|space| (space, open(space)));
        Ok(Self(desks.collect()))
    }

    /// Nothing if the space's records are closed. Its chat says so already.
    pub fn news(&self, space: Space) -> Result<News, String> {
        match self.0.get(&space) {
            Some(Ok((desk, _))) => desk.news(),
            _ => Ok(News::default()),
        }
    }

    /// Where a space's secretary looks for what came in on KakaoTalk.
    pub fn rooms(&self, space: Space) -> Result<Arc<kakao::Seen>, String> {
        let (desk, _) = self.0[&space].as_ref().map_err(Clone::clone)?;
        Ok(desk.rooms())
    }

    /// The records of a space, or why they are closed.
    pub fn store(&self, space: Space) -> Result<Arc<Store>, String> {
        let (_, store) = self.0[&space].as_ref().map_err(Clone::clone)?;
        Ok(store.clone())
    }

    /// Has to follow every change of a space's records that its desk did not make.
    pub fn announce(&self, space: Space) {
        if let Ok((desk, _)) = &self.0[&space] {
            desk.announce();
        }
    }

    pub(crate) fn of(&self, window: &WebviewWindow) -> Result<&Desk, String> {
        Space::from_label(window.label())
            .and_then(|space| self.0.get(&space))
            .ok_or("알 수 없는 창입니다.")?
            .as_ref()
            .map(|(desk, _)| desk)
            .map_err(Clone::clone)
    }
}

#[tauri::command(async)]
pub fn chat_open(window: WebviewWindow, desks: State<'_, Desks>) -> Result<Chat, String> {
    desks.of(&window)?.chat()
}

#[tauri::command(async)]
pub fn chat_send(
    window: WebviewWindow,
    desks: State<'_, Desks>,
    request_id: String,
    text: String,
    side: Option<String>,
) -> Result<Turn, String> {
    desks
        .of(&window)?
        .say_in(side.as_deref(), &request_id, &text)
}

#[tauri::command(async)]
pub fn chat_topic(window: WebviewWindow, desks: State<'_, Desks>) -> Result<(), String> {
    desks.of(&window)?.begin_topic()
}

#[tauri::command(async)]
pub fn chat_side(
    window: WebviewWindow,
    desks: State<'_, Desks>,
    request_id: String,
    text: String,
) -> Result<Turn, String> {
    desks.of(&window)?.begin_side(&request_id, &text)
}

#[tauri::command(async)]
pub fn chat_close_side(
    window: WebviewWindow,
    desks: State<'_, Desks>,
    side: String,
) -> Result<(), String> {
    desks.of(&window)?.close_side(&side)
}

#[tauri::command(async)]
pub fn chat_adopt(
    window: WebviewWindow,
    desks: State<'_, Desks>,
    side: String,
    request_id: String,
    text: String,
) -> Result<Turn, String> {
    desks.of(&window)?.adopt(&side, &request_id, &text)
}

#[tauri::command(async)]
pub fn chat_memory(
    window: WebviewWindow,
    desks: State<'_, Desks>,
    side: Option<String>,
) -> Result<Memory, String> {
    desks.of(&window)?.memory(side.as_deref())
}

#[tauri::command(async)]
pub fn chat_forget(
    window: WebviewWindow,
    desks: State<'_, Desks>,
    side: Option<String>,
    note: String,
) -> Result<(), String> {
    desks.of(&window)?.forget(side.as_deref(), &note)
}

#[tauri::command(async)]
pub fn chat_retry(
    window: WebviewWindow,
    desks: State<'_, Desks>,
    turn: String,
) -> Result<(), String> {
    desks.of(&window)?.say_again(&turn)
}

#[tauri::command(async)]
pub fn chat_assistants(
    window: WebviewWindow,
    desks: State<'_, Desks>,
) -> Result<Assistants, String> {
    desks.of(&window)?.assistants()
}

#[tauri::command(async)]
pub fn chat_save_assistants(
    window: WebviewWindow,
    desks: State<'_, Desks>,
    assistants: Assistants,
) -> Result<(), String> {
    desks.of(&window)?.save_assistants(&assistants)
}

/// Looks right now whether something that waits can go on.
#[tauri::command(async)]
pub fn chat_look_again(window: WebviewWindow, desks: State<'_, Desks>) -> Result<(), String> {
    desks.of(&window)?.look_again();
    Ok(())
}

#[tauri::command(async)]
pub fn task_retry(
    window: WebviewWindow,
    desks: State<'_, Desks>,
    task: String,
) -> Result<(), String> {
    desks.of(&window)?.retry(&task)
}

#[tauri::command(async)]
pub fn task_cancel(
    window: WebviewWindow,
    desks: State<'_, Desks>,
    task: String,
) -> Result<(), String> {
    desks.of(&window)?.cancel(&task)
}

#[tauri::command(async)]
pub fn task_changes(
    window: WebviewWindow,
    desks: State<'_, Desks>,
    task: String,
) -> Result<Changed, String> {
    desks.of(&window)?.changes(&task)
}

#[tauri::command(async)]
pub fn task_patch(
    window: WebviewWindow,
    desks: State<'_, Desks>,
    task: String,
    path: String,
    old_path: Option<String>,
) -> Result<Patch, String> {
    desks.of(&window)?.patch(&task, &path, old_path.as_deref())
}

#[tauri::command(async)]
pub fn task_feedback(
    window: WebviewWindow,
    desks: State<'_, Desks>,
    task: String,
    action: Action,
    comment: String,
) -> Result<(), String> {
    desks.of(&window)?.remark(&task, action, &comment)
}

fn said_by_user(request: &str, text: &str) -> Result<Turn, String> {
    if text.trim().is_empty() {
        return Err("보낼 내용이 없습니다.".into());
    }
    if request.is_empty() {
        return Err("요청 ID가 없습니다.".into());
    }
    Ok(Turn {
        id: new_id('c')?,
        from: From::User,
        text: text.to_string(),
        at: now(),
        state: TurnState::Waiting,
        error: None,
        task: None,
        side: None,
        adopted: None,
        by: None,
    })
}

fn said(context: &Context, sides: &[Side]) -> Vec<Said> {
    let title = |id: &String| sides.iter().find(|side| side.id == *id);
    let turns = context.turns.iter();
    turns
        .map(|turn| Said {
            from: match turn.from {
                From::User => "user",
                From::Secretary => "secretary",
            },
            text: turn.text.clone(),
            adopted_from: turn
                .adopted
                .as_ref()
                .and_then(title)
                .map(|side| side.title.clone()),
        })
        .collect()
}

/// Another thread that panicked leaves nothing half-done in these.
fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|err| err.into_inner())
}

/// The model if one was chosen, or else whose default it is.
fn shown(choice: &Choice) -> String {
    match choice.model.trim() {
        "" => agent_name(choice.agent.id()).to_string(),
        model => model.to_string(),
    }
}

pub(crate) fn now() -> u64 {
    let since = SystemTime::now().duration_since(UNIX_EPOCH);
    since.map_or(0, |since| since.as_millis() as u64)
}

/// Letters and digits only, because the ID also names files, workflows and parts of addresses.
pub(crate) fn new_id(kind: char) -> Result<String, String> {
    let mut bytes = [0; 8];
    fs::File::open("/dev/urandom")
        .and_then(|mut source| std::io::Read::read_exact(&mut source, &mut bytes))
        .map_err(|err| format!("ID를 만들지 못했습니다: {err}"))?;
    let digits: String = bytes.iter().map(|byte| format!("{byte:02x}")).collect();
    Ok(format!("{kind}{digits}"))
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
