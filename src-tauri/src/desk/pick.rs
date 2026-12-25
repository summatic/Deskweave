//! Who is the secretary or a lead right now, and waiting while nobody can be.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use serde::Serialize;

use super::{lock, now, Desk};
use crate::attention::agent_name;
use crate::balance::{self, Accounts, Handover, Hold, Pick, Role, MOST_HANDOVERS};
use crate::core::task::STOPPED;
use crate::core::task::{Stage, TaskState};
use crate::workflows::Choice;

/// How long the answer to "is the secretary signed in" is good for.
const LOOK_AGAIN: Duration = Duration::from_secs(60);
/// How old the accounts' numbers may be when somebody is picked. One call uses up little.
pub(super) const GOOD_FOR: Duration = Duration::from_secs(5 * 60);
/// How often to look whether something that waits can go on.
const LOOK_FOR_MORE: Duration = Duration::from_secs(5 * 60);
const WAIT_POLL: Duration = Duration::from_millis(200);

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Secretary {
    pub ready: bool,
    pub model: Option<String>,
    /// Why it is not ready.
    pub problem: Option<String>,
    /// Set while what the user said waits because no agent can answer.
    pub hold: Option<Hold>,
}

pub(super) struct Looked {
    pub(super) secretary: Secretary,
    /// None to look again at the next chance.
    pub(super) at: Option<Instant>,
    looking: bool,
}

impl Default for Looked {
    fn default() -> Self {
        Self {
            secretary: Secretary {
                ready: false,
                model: None,
                problem: Some("로그인되어 있는지 확인하고 있습니다.".into()),
                hold: None,
            },
            at: None,
            looking: false,
        }
    }
}

impl Desk {
    /// Reads anew what the accounts have left, also for whatever waits for that.
    pub fn look_again(&self) {
        *lock(&self.0.left) = None;
        lock(&self.0.looked).at = None;
        self.0.nudges.fetch_add(1, Ordering::Relaxed);
        self.look();
    }

    /// Calls the secretary with whoever has enough left, and waits if nobody has.
    pub(super) fn as_secretary<T>(
        &self,
        call: impl Fn(&Choice) -> Result<T, String>,
    ) -> Result<T, String> {
        loop {
            let nudges = self.0.nudges.load(Ordering::Relaxed);
            let accounts = self.left(GOOD_FOR);
            let assistants = self.assistants()?;
            let last = *lock(&self.0.talker);
            let role = Role::Secretary;
            let choice = match balance::pick(self.0.space, &accounts, &assistants, role, last) {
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
    pub(super) fn secretary_now(&self) -> Result<Choice, String> {
        let accounts = self.left(GOOD_FOR);
        let last = *lock(&self.0.talker);
        let role = Role::Secretary;
        match balance::pick(self.0.space, &accounts, &self.assistants()?, role, last) {
            Pick::Use(choice) => Ok(choice),
            Pick::Wait(hold) => Err(hold.reason),
        }
    }

    /// Calls the lead of a task with whoever has enough left. A change is written down first, and
    /// the new lead gets the same records as the one before it, so nothing that was done is lost.
    pub(super) fn as_lead<T>(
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

    pub(super) fn lead(&self, id: &str, stopped: &AtomicBool) -> Result<Choice, String> {
        loop {
            let nudges = self.0.nudges.load(Ordering::Relaxed);
            let accounts = self.left(GOOD_FOR);
            let assistants = self.assistants()?;
            let task = self.task(id)?;
            let last = task.lead().map(|lead| lead.agent);
            let role = Role::Lead;
            let choice = match balance::pick(self.0.space, &accounts, &assistants, role, last) {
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
                    reason: balance::reason(&accounts, assistants.line, before, &choice, wanted),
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

    pub(super) fn hold(&self, id: &str, hold: Hold) -> Result<(), String> {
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
    pub(super) fn left(&self, age: Duration) -> Arc<Accounts> {
        let mut left = lock(&self.0.left);
        if let Some((at, accounts)) = &*left {
            if at.elapsed() < age {
                return accounts.clone();
            }
        }
        let accounts = Arc::new(self.0.allowances.read());
        *left = Some((Instant::now(), accounts.clone()));
        accounts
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

    /// Checks in the background whether the secretary is signed in, if that was not done lately.
    pub(super) fn look(&self) {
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
        let accounts = self.left(LOOK_AGAIN);
        let last = *lock(&self.0.talker);
        let role = Role::Secretary;
        let choice = match balance::pick(self.0.space, &accounts, &assistants, role, last) {
            Pick::Use(choice) => choice,
            Pick::Wait(_) => assistants.secretary,
        };
        let problem = balance::problem(&accounts, choice.agent);
        Secretary {
            ready: problem.is_none(),
            model: Some(shown(&choice)),
            problem,
            hold: None,
        }
    }
}

/// The model if one was chosen, or else whose default it is.
fn shown(choice: &Choice) -> String {
    match choice.model.trim() {
        "" => agent_name(choice.agent.id()).to_string(),
        model => model.to_string(),
    }
}
