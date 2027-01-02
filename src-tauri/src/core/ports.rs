//! What the rules need from outside. Whoever provides it is chosen where the app is put together.

use std::path::Path;
use std::sync::atomic::AtomicBool;
use std::time::Duration;

use serde::de::DeserializeOwned;
use serde_json::{json, Value};

use super::agent::Choice;
use super::balance::Accounts;
use super::talk::{Attached, ChannelAnswer, Digest, Heard, Send, Side, Topic, Turn, TurnState};
use super::task::Task;
use super::workflow::Workflow;

/// An answer that breaks the app's rules goes back this many times in total, with the reason.
const TRIES: usize = 2;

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
    /// All that agents in channels answered to the secretary, in the order it came.
    /// What was read in these KakaoTalk rooms: the newest, and older messages that `words` ask for.
    fn heard(&self, rooms: &[String], words: &str) -> Result<Vec<Heard>, String>;

    fn answers(&self) -> Result<Vec<ChannelAnswer>, String>;
    fn add_answer(&self, answer: &ChannelAnswer) -> Result<(), String>;
    fn set_answer(&self, id: &str, state: TurnState, error: Option<&str>) -> Result<(), String>;
    /// In one step: the secretary told the user of an answer, and `sends` wait.
    fn report(&self, id: &str, report: &str, by: &Choice, sends: &[Send]) -> Result<(), String>;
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

/// Tells what the space's accounts have left. Asking takes some seconds.
pub trait Allowances: std::marker::Send + Sync {
    fn read(&self) -> Accounts;
}

/// Where a lead's workflow runs. It goes on there while the app is closed, so a run is only known by
/// its ID. The desk finds, saves, writes down and starts in that order, so that a crash in between
/// never starts the same work twice.
pub trait Runs: std::marker::Send + Sync {
    /// Has to succeed before a run is started or gone on with.
    fn reach(&self) -> Result<(), String>;
    /// The newest run of a workflow.
    fn find(&self, workflow: &str) -> Result<Option<String>, String>;
    /// Returns why the saved workflow cannot run, if so.
    fn save(&self, workflow: &Workflow) -> Result<Option<String>, String>;
    /// Starts a saved workflow and returns the run's ID.
    fn start(&self, workflow: &str, folder: &Path, request: &str) -> Result<String, String>;
    /// Fails only if looking again would not help either. See `RunState::OutOfReach`.
    fn look(&self, run: &str) -> Result<Run, String>;
    /// What a step's attempt came to.
    fn answer(&self, attempt: &str) -> Result<Answer, String>;
    /// Lets a run that is `Spent` or has failed go on from the steps that are not finished, with the
    /// workflow as it is given here. False if the run does something else by now.
    fn restart(&self, run: &str, workflow: &Workflow) -> Result<bool, String>;
    fn cancel(&self, part: &str) -> Result<(), String>;
}

#[derive(Clone, Debug, PartialEq)]
pub struct Run {
    /// What has to be cancelled to stop it now. Edits during a pause lead to a new one.
    pub part: Option<String>,
    pub state: RunState,
}

#[derive(Clone, Debug, PartialEq)]
pub enum RunState {
    /// With the reason. It may answer again soon.
    OutOfReach(String),
    /// It answered, but not what the run is doing.
    Unknown,
    Working,
    /// A step waits for the user.
    Asking,
    /// A step waits until its agent's plan starts over. With the IDs of all steps not finished yet.
    Spent(Vec<String>),
    Cancelled,
    Ended(Ended),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Ended {
    pub succeeded: bool,
    /// The copy that holds the changes, if there is one.
    pub workspace: Option<String>,
    pub steps: Vec<Step>,
}

impl Ended {
    /// The steps that are not finished, if the run failed because an agent's plan was used up.
    pub fn spent(&self) -> Vec<String> {
        if self.succeeded || !self.steps.iter().any(|step| step.spent) {
            return Vec::new();
        }
        let open = self.steps.iter().filter(|step| step.status != "succeeded");
        open.map(|step| step.id.clone()).collect()
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Step {
    pub id: String,
    pub status: String,
    /// The last one. None if it never began.
    pub attempt: Option<String>,
    /// Whether that one ended because its agent's plan was used up.
    pub spent: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Answer {
    pub text: String,
    /// What was checked besides, such as the step's command.
    pub checks: Value,
}

impl Default for Answer {
    fn default() -> Self {
        Self {
            text: String::new(),
            checks: json!({ "fail_class": null, "verifications": null }),
        }
    }
}

/// One question to an agent. It gets everything it needs with it and keeps nothing.
pub struct Request<'a> {
    pub choice: &'a Choice,
    /// What the agent is, and the rules it follows.
    pub role: &'a str,
    pub prompt: String,
    /// JSON Schema of the answer.
    pub schema: Value,
    /// The only folder the agent can read, besides `files`.
    pub folder: &'a Path,
    /// What the user attached, the oldest first. An agent that cannot open pictures by itself is
    /// shown the last ones.
    pub files: &'a [Attached],
    pub timeout: Duration,
    /// Set from outside to end the call early.
    pub stopped: &'a AtomicBool,
}

/// Whoever answers for the secretary and the lead. It can read `Request::folder`, change nothing,
/// and end early once `Request::stopped` is set.
pub trait Assistant: std::marker::Send + Sync {
    /// `prompt` is what it is asked, in place of `Request::prompt`.
    fn answer(&self, request: &Request, prompt: &str) -> Result<Value, String>;
}

impl dyn Assistant + '_ {
    /// Returns the answer once `check` accepts it.
    pub fn ask<T: DeserializeOwned>(
        &self,
        request: &Request,
        check: impl Fn(&T) -> Result<(), String>,
    ) -> Result<T, String> {
        let mut prompt = request.prompt.clone();
        let mut problem = String::new();
        for _ in 0..TRIES {
            let answer = self.answer(request, &prompt)?;
            let checked = serde_json::from_value::<T>(answer.clone())
                .map_err(|err| err.to_string())
                .and_then(|value| check(&value).map(|()| value));
            match checked {
                Ok(value) => return Ok(value),
                Err(reason) => problem = reason,
            }
            prompt = format!(
                "{}\n\n# 돌려받은 답\n앱이 아래 답을 받지 않았습니다. 이유: {problem}\n이유를 고친 전체 답을 다시 내세요.\n{answer}",
                request.prompt
            );
        }
        Err(format!(
            "정해진 형식에 맞는 답을 받지 못했습니다. {problem}"
        ))
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use super::*;
    use crate::core::agent::Agent;

    /// Gives these answers one after another, and keeps what it was asked.
    struct Scripted {
        answers: Mutex<Vec<Value>>,
        asked: Mutex<Vec<String>>,
    }

    impl Assistant for Scripted {
        fn answer(&self, _: &Request, prompt: &str) -> Result<Value, String> {
            self.asked.lock().unwrap().push(prompt.to_string());
            Ok(self.answers.lock().unwrap().remove(0))
        }
    }

    fn ask(answers: &[Value]) -> (Result<u32, String>, Vec<String>) {
        let scripted = Scripted {
            answers: Mutex::new(answers.to_vec()),
            asked: Mutex::default(),
        };
        let request = Request {
            choice: &Choice::default_of(Agent::Claude),
            role: "",
            prompt: "몇 개?".into(),
            schema: json!({}),
            folder: Path::new("/"),
            files: &[],
            timeout: Duration::ZERO,
            stopped: &AtomicBool::new(false),
        };
        let assistant: &dyn Assistant = &scripted;
        let answer = assistant.ask(&request, |count: &u32| match count {
            0 => Err("0은 안 됩니다.".into()),
            _ => Ok(()),
        });
        (answer, scripted.asked.into_inner().unwrap())
    }

    #[test]
    fn a_refused_answer_goes_back_once_with_the_reason() {
        let (answer, asked) = ask(&[json!(3)]);
        assert_eq!((answer, asked.len()), (Ok(3), 1));

        for refused in [json!(0), json!("셋")] {
            let (answer, asked) = ask(&[refused.clone(), json!(3)]);
            assert_eq!((answer, asked.len()), (Ok(3), 2));
            assert!(asked[1].starts_with("몇 개?\n"), "{}", asked[1]);
            assert!(asked[1].ends_with(&refused.to_string()), "{}", asked[1]);
        }

        let (answer, asked) = ask(&[json!(0), json!(0), json!(3)]);
        assert!(answer.unwrap_err().contains("0은 안 됩니다."));
        assert_eq!(asked.len(), 2);
    }
}
