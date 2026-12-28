//! One window's conversation with its secretary, and the tasks that came out of it. Everything is
//! written to the records before and after each step, so that a crash loses at most the step under
//! way, and nothing the user said.

mod chat;
pub mod commands;
mod pick;
pub mod publish;
mod work;

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use serde_json::json;

use crate::agents::{Caller, Plans};
use crate::attention::{Item, Open, Turn as Whose};
use crate::balance::Accounts;
use crate::changes::Projects;
pub use crate::core::ports::Records;
use crate::core::ports::{Allowances, Assistant, Runs};
use crate::core::talk::ChannelAnswer;
pub use crate::core::talk::{From, Turn, TurnState};
use crate::core::task::STOPPED;
pub use crate::core::task::{Action, Pass, Remark, Stage, Task, TaskState};
use crate::evoroute::runs::Engine;
use crate::evoroute::{Agent, Evoroute};
use crate::kakao;
use crate::language;
use crate::records::{Send, SendState};
use crate::space::{Space, SpaceDirs};
use crate::workflows::{Assistants, Workflows};

pub use chat::{Chat, Memory};
pub use commands::Desks;
use pick::Looked;
pub use pick::Secretary;
pub use work::{ArtifactView, ResultView, TaskView};

const CLOSED: &str = "앱이 꺼져 멈췄습니다. 다시 시도해 주세요.";

impl Task {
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
            agent: language::say("리드", &[]),
            title: self.order.title.clone(),
            detail,
            since: Some(self.updated),
            open: Open {
                kind: "task",
                params: json!({ "task": self.id }),
            },
        })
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
            true => language::say("카카오톡", &[]),
            false => "Slack".into(),
        },
        title: language::say(
            "{0}에게 {1}",
            &[&send.agent_name, &language::say(what, &[])],
        ),
        detail: Some(send.text.clone()),
        since: Some(send.at),
        open: Open {
            kind: "send",
            params: json!({ "send": send.id }),
        },
    })
}

/// Tells for a day that an agent in a channel answered, once the secretary has read it.
fn answer_news(answer: &ChannelAnswer, sends: &[Send]) -> Option<Item> {
    let send = sends.iter().find(|send| send.id == answer.send)?;
    let old = now().saturating_sub(answer.at) > 24 * 60 * 60 * 1000;
    if old || answer.state == TurnState::Waiting {
        return None;
    }
    Some(Item {
        id: format!("answer:{}", answer.id),
        turn: Whose::Done,
        agent: "Slack".into(),
        title: language::say("{0}의 답", &[&send.agent_name]),
        detail: None,
        since: Some(answer.at),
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
    assistant: Box<dyn Assistant>,
    allowances: Box<dyn Allowances>,
    runs: Box<dyn Runs>,
    changed: Box<dyn Fn() + std::marker::Send + Sync>,
    /// Held while the secretary answers, so that it answers one thing after the other.
    talking: Mutex<()>,
    /// Held while the user's word on a result is carried out.
    deciding: Mutex<()>,
    /// Held while a commit is made and pushed.
    publishing: Mutex<()>,
    /// Held while a task is read and written back.
    writing: Mutex<()>,
    /// The tasks that a thread works on, with the switch that stops each one.
    working: Mutex<HashMap<String, Arc<AtomicBool>>>,
    looked: Mutex<Looked>,
    /// What the accounts had left, and when that was read. Held while it is read, so that several
    /// threads ask once.
    left: Mutex<Option<(Instant, Arc<Accounts>)>>,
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
    /// Whether a lead plans or reports, which no run shows.
    pub leads: bool,
}

/// The tools that a desk works with, besides its records.
pub struct Ports {
    pub assistant: Box<dyn Assistant>,
    pub allowances: Box<dyn Allowances>,
    pub runs: Box<dyn Runs>,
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
        let ports = Ports {
            assistant: Box::new(Caller::new(home, space)),
            allowances: Box::new(Plans(SpaceDirs::new(home, space))),
            runs: Box::new(Engine {
                home: home.to_path_buf(),
                space,
            }),
        };
        Self::open_with(home, space, records, ports, changed)
    }

    /// As `open`, with other tools behind it.
    pub fn open_with(
        home: &Path,
        space: Space,
        records: Arc<dyn Records>,
        ports: Ports,
        changed: impl Fn() + std::marker::Send + Sync + 'static,
    ) -> Result<Self, String> {
        let desk = Self(Arc::new(Inner {
            home: home.to_path_buf(),
            space,
            records,
            assistant: ports.assistant,
            allowances: ports.allowances,
            runs: ports.runs,
            changed: Box::new(changed),
            talking: Mutex::default(),
            deciding: Mutex::default(),
            publishing: Mutex::default(),
            writing: Mutex::default(),
            working: Mutex::default(),
            looked: Mutex::default(),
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
        for answer in desk.0.records.answers()? {
            if answer.state == TurnState::Waiting {
                let failed = TurnState::Failed;
                desk.0
                    .records
                    .set_answer(&answer.id, failed, Some(CLOSED))?;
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

    pub fn news(&self) -> Result<News, String> {
        let mut news = lock(&self.0.news);
        if let Some(news) = &*news {
            return Ok(news.clone());
        }
        let tasks = self.0.records.tasks()?;
        let (sends, answers) = (self.0.records.sends()?, self.0.records.answers()?);
        let answered = answers.iter().filter_map(|it| answer_news(it, &sends));
        let passes = tasks.iter().flat_map(|task| &task.passes);
        let latest = News {
            items: tasks
                .iter()
                .filter_map(Task::news)
                .chain(sends.iter().filter_map(send_news))
                .chain(answered)
                .collect(),
            workflows: passes.filter_map(|pass| pass.workflow.clone()).collect(),
            leads: tasks.iter().any(|task| {
                let alone = matches!(task.stage, Some(Stage::Planning | Stage::Reporting));
                task.state == TaskState::Running && alone
            }),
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

    fn dirs(&self) -> SpaceDirs {
        SpaceDirs::new(&self.0.home, self.0.space)
    }

    fn projects(&self) -> Projects {
        Projects::new(&self.0.home, self.0.space)
    }

    fn workflows(&self) -> Result<Workflows, String> {
        Ok(Workflows::new(Evoroute::new(&self.0.home, self.0.space)?))
    }
}

/// Another thread that panicked leaves nothing half-done in these.
fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|err| err.into_inner())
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
