//! Decides which messages go out, and sends them. One goes out only if the user wrote it, approved
//! it, or switched off the approval for exactly this recipient in this channel.

use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard};

use serde::Deserialize;

use super::sender::{Failed, Sender, MOST_CHARS};
use super::{ChannelAgent, Settings};
use crate::desk::{new_id, now, From as Author};
use crate::records::{Send, SendState, Step, Store};

/// So many in a row go out without approval. Then the user has to decide on one.
const MOST_AUTOMATIC: u32 = 5;
pub(crate) const OPEN: &[SendState] = &[SendState::Feedback, SendState::Failed, SendState::Unknown];

#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum Decision {
    /// Sends it with the words given along, also again after a failure.
    Send,
    Drop,
}

type Connect = dyn Fn() -> Result<Sender, String> + std::marker::Send + Sync;
type Problem = dyn Fn(&str) -> Option<String> + std::marker::Send + Sync;

pub struct Post {
    store: Arc<Store>,
    folder: PathBuf,
    /// Held while something is sent and while the rules change, so that nothing goes out by a rule
    /// that was already taken back.
    sender: Mutex<Option<Sender>>,
    connect: Box<Connect>,
    /// Why a channel cannot be reached now.
    problem: Box<Problem>,
}

impl Post {
    pub fn new(
        store: Arc<Store>,
        folder: PathBuf,
        connect: impl Fn() -> Result<Sender, String> + std::marker::Send + Sync + 'static,
        problem: impl Fn(&str) -> Option<String> + std::marker::Send + Sync + 'static,
    ) -> Result<Self, String> {
        for send in store.sends()? {
            if send.state == SendState::Sending {
                let unknown = Step {
                    reason: Some("보내는 도중에 앱이 꺼졌습니다."),
                    ..Step::to(SendState::Unknown)
                };
                store.step_send(&send.id, &[SendState::Sending], &unknown)?;
            }
        }
        Ok(Self {
            store,
            folder,
            sender: Mutex::default(),
            connect: Box::new(connect),
            problem: Box::new(problem),
        })
    }

    /// Changes the settings while nothing is being sent.
    pub fn while_quiet<T>(&self, change: impl FnOnce(&mut Option<Sender>) -> T) -> T {
        change(&mut self.lock())
    }

    /// Looks at what the secretary wrote since the last time. Returns whether there was anything.
    pub fn look_at_new(&self) -> Result<bool, String> {
        let mut any = false;
        for send in self.store.sends()? {
            if send.state != SendState::New {
                continue;
            }
            any = true;
            let mut sender = self.lock();
            match self.needs_user(&send)? {
                Some(reason) => {
                    let wait = Step {
                        reason: Some(&reason).filter(|it| !it.is_empty()).map(|it| &**it),
                        ..Step::to(SendState::Feedback)
                    };
                    self.store.step_send(&send.id, &[SendState::New], &wait)?;
                }
                None => {
                    let go = Step {
                        automatic: true,
                        ..Step::to(SendState::Sending)
                    };
                    let send = self.store.step_send(&send.id, &[SendState::New], &go)?;
                    self.deliver(&mut sender, &send)?;
                }
            }
        }
        Ok(any)
    }

    /// Why a message cannot go out by itself. Empty if nothing but the approval is missing.
    fn needs_user(&self, send: &Send) -> Result<Option<String>, String> {
        let settings = Settings::load(&self.folder)?;
        let agent = settings.agent(&send.channel, &send.agent);
        if !agent.is_some_and(|agent| agent.automatic) {
            return Ok(Some(String::new()));
        }
        if let Err(problem) = self.reachable(&settings, &send.channel, &send.agent) {
            return Ok(Some(problem));
        }
        if looks_secret(&send.text) {
            return Ok(Some(
                "토큰이나 암호로 보이는 글자가 있어 자동으로 보내지 않았습니다.".into(),
            ));
        }
        let row = self.store.automatic_in_a_row(&send.channel, &send.agent)?;
        Ok((row >= MOST_AUTOMATIC).then(|| {
            format!("승인 없이 {MOST_AUTOMATIC}번 이어서 보냈습니다. 이번 글은 확인해 주세요.")
        }))
    }

    fn reachable(
        &self,
        settings: &Settings,
        channel: &str,
        agent: &str,
    ) -> Result<ChannelAgent, String> {
        if !settings.enabled {
            return Err("Slack이 꺼져 있어 보내지 않았습니다.".into());
        }
        if settings.sender.is_none() {
            return Err("Slack 보내기가 연결되지 않았습니다. Slack 창에서 연결해 주세요.".into());
        }
        settings.require_channel(channel)?;
        let agent = settings
            .agent(channel, agent)
            .ok_or("이 채널의 에이전트로 추가하지 않은 상대입니다.")?;
        if let Some(problem) = (self.problem)(channel) {
            return Err(format!(
                "채널 연결이 끊겨 있어 보내지 않았습니다. {problem}"
            ));
        }
        Ok(agent.clone())
    }

    /// Sends what the user wrote. The same `request` counts once.
    pub fn send(
        &self,
        request: &str,
        channel: &str,
        agent: &str,
        text: &str,
    ) -> Result<Send, String> {
        if request.is_empty() {
            return Err("요청 ID가 없습니다.".into());
        }
        let text = checked(text, MOST_CHARS)?;
        let mut sender = self.lock();
        let settings = Settings::load(&self.folder)?;
        let agent = self.reachable(&settings, channel, agent)?;
        let channel_name = settings.channels.iter().find(|it| it.id == channel);
        let new = Send {
            id: new_id('s')?,
            author: Author::User,
            turn: None,
            replaces: None,
            channel: channel.to_string(),
            channel_name: channel_name.map_or(channel, |it| &it.name).to_string(),
            agent: agent.id,
            agent_name: agent.name,
            text: text.to_string(),
            at: now(),
            state: SendState::Sending,
            automatic: false,
            reason: None,
            link: None,
        };
        let (send, new) = self.store.add_send(request, &new)?;
        if !new {
            return Ok(send);
        }
        self.deliver(&mut sender, &send)
    }

    pub fn decide(&self, id: &str, decision: Decision, text: &str) -> Result<Send, String> {
        if decision == Decision::Drop {
            return self
                .store
                .step_send(id, OPEN, &Step::to(SendState::Dropped));
        }
        let mut sender = self.lock();
        let send = self.store.send(id)?;
        self.reachable(&Settings::load(&self.folder)?, &send.channel, &send.agent)?;
        let send = approve(&self.store, send, text, MOST_CHARS)?;
        self.deliver(&mut sender, &send)
    }

    /// The message is recorded as being sent. Tries once and records how it ended.
    fn deliver(&self, sender: &mut Option<Sender>, send: &Send) -> Result<Send, String> {
        let sent = match sender {
            Some(sender) => Ok(sender),
            None => (self.connect)().map(|connected| sender.insert(connected)),
        };
        let sent = sent.map_err(Failed::NotSent).and_then(|sender| {
            sender.send(&send.channel, &send.agent, &send.agent_name, &send.text)
        });
        record_end(
            &self.store,
            send,
            sent.as_ref().map(|link| Some(link.as_str())),
        )
    }

    fn lock(&self) -> MutexGuard<'_, Option<Sender>> {
        self.sender.lock().unwrap_or_else(|err| err.into_inner())
    }
}

/// Records that the user wants a waiting message to go out with these words. Returns the one to
/// send, which is a new one if the words changed or it failed before.
pub(crate) fn approve(store: &Store, send: Send, text: &str, most: usize) -> Result<Send, String> {
    let text = checked(text, most)?;
    if send.state == SendState::Feedback && send.text == text {
        let go = Step::to(SendState::Sending);
        return store.step_send(&send.id, &[SendState::Feedback], &go);
    }
    let id = send.id.clone();
    let next = Send {
        id: new_id('s')?,
        // Decided on by the user, whoever wrote the first version. `replaces` leads to it.
        author: Author::User,
        turn: None,
        replaces: Some(send.id),
        text: text.to_string(),
        at: now(),
        state: SendState::Sending,
        automatic: false,
        reason: None,
        link: None,
        ..send
    };
    store.replace_send(&id, OPEN, &next)?;
    Ok(next)
}

/// Records how the one try to send a message ended, with the link to it if there is one.
pub(crate) fn record_end(
    store: &Store,
    send: &Send,
    sent: Result<Option<&str>, &Failed>,
) -> Result<Send, String> {
    let (state, reason, link) = match sent {
        Ok(link) => (SendState::Sent, None, link),
        Err(Failed::NotSent(reason)) => (SendState::Failed, Some(reason.as_str()), None),
        Err(Failed::Unknown(reason)) => (SendState::Unknown, Some(reason.as_str()), None),
    };
    let end = Step {
        state,
        automatic: send.automatic,
        reason,
        link,
    };
    store.step_send(&send.id, &[SendState::Sending], &end)
}

fn checked(text: &str, most: usize) -> Result<&str, String> {
    let text = text.trim();
    if text.is_empty() {
        return Err("보낼 내용이 없습니다.".into());
    }
    if text.chars().count() > most {
        return Err(format!("한 번에 {most}자까지 보낼 수 있습니다."));
    }
    Ok(text)
}

/// The usual shapes of tokens and keys. It only stops a message from going out by itself.
fn looks_secret(text: &str) -> bool {
    const STARTS: &[&str] = &[
        "xox",
        "xapp-",
        "ghp_",
        "gho_",
        "ghs_",
        "ghu_",
        "github_pat_",
        "sk-",
        "AKIA",
        "AIza",
        "eyJ",
        "glpat-",
        "npm_",
    ];
    text.contains("PRIVATE KEY-----")
        || text
            .split(|c: char| !(c.is_ascii_alphanumeric() || "-_.".contains(c)))
            .any(|word| word.len() >= 20 && STARTS.iter().any(|start| word.starts_with(start)))
}

#[cfg(test)]
mod tests {
    use super::looks_secret;

    #[test]
    fn tokens_are_noticed_and_words_are_not() {
        for text in [
            "키는 sk-aaaabbbbccccddddeeee 야",
            "TOKEN=ghp_abcdefghijklmnopqrst",
            "-----BEGIN RSA PRIVATE KEY-----",
        ] {
            assert!(looks_secret(text), "{text}");
        }
        for text in ["sk-learn 버전을 알려 줘", "안녕하세요", "eyJ"] {
            assert!(!looks_secret(text), "{text}");
        }
    }
}
