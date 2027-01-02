//! What was said between the user and the secretary, and what the secretary writes to others.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use super::agent::Choice;

/// What messages to rooms of KakaoTalk have as their channel. The room is the agent there.
pub const KAKAO: &str = "kakaotalk";
pub const MOST_CHARS_IN_KAKAO: usize = 1_000;
pub const MOST_CHARS_IN_SLACK: usize = 4_000;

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

/// A file that the user put into the conversation.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct Attached {
    /// As the user knows it.
    pub name: String,
    /// The app's own copy, as a full path.
    pub path: PathBuf,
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
    /// What the user sent along with it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub files: Vec<Attached>,
}

/// A chat beside the main conversation. It knows the main one up to `after`; the main one learns
/// only what the user takes over.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct Side {
    pub id: String,
    pub title: String,
    pub after: Option<String>,
    pub at: u64,
    pub closed: bool,
}

/// The user began something new in the main conversation after the turn `after`.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct Topic {
    pub after: String,
    pub at: u64,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Decision,
    Exclusion,
    Open,
    Promise,
    Style,
}

impl Kind {
    /// Whether only the user's own words can make or end it.
    pub fn is_the_users(self) -> bool {
        matches!(self, Kind::Decision | Kind::Exclusion | Kind::Style)
    }
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct Note {
    pub id: String,
    pub kind: Kind,
    pub text: String,
    /// The words in `turn` that it comes from.
    pub quote: String,
    pub turn: String,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct Closed {
    pub note: Note,
    /// The turn that ended it. None if the user removed it.
    pub turn: Option<String>,
    pub reason: String,
}

/// The state of one conversation after the turn `through`. Never changed; the next one follows it.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct Digest {
    pub id: String,
    /// The side chat, or None for the main conversation.
    pub side: Option<String>,
    pub through: String,
    /// Empty when a topic ended here. The notes stay.
    pub gist: String,
    /// All that still hold.
    pub notes: Vec<Note>,
    /// Those that this digest ended.
    pub closed: Vec<Closed>,
    /// Empty for the agent's own default, or if the user made this digest.
    pub model: String,
    pub at: u64,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SendState {
    /// Written by the secretary. Nobody has checked yet whether it may go out by itself.
    New,
    Feedback,
    Sending,
    Sent,
    /// Certainly not sent.
    Failed,
    /// It may have been sent.
    Unknown,
    /// The user decided against it, or closed it, or it was replaced.
    Dropped,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Send {
    pub id: String,
    pub author: From,
    pub turn: Option<String>,
    pub replaces: Option<String>,
    pub channel: String,
    pub channel_name: String,
    pub agent: String,
    pub agent_name: String,
    pub text: String,
    /// Unix milliseconds.
    pub at: u64,
    pub state: SendState,
    pub automatic: bool,
    pub reason: Option<String>,
    pub link: Option<String>,
}

/// The secretary's turn that a message goes back to, also after the user changed its words. None for
/// what the user wrote to an agent without the secretary.
pub fn origin<'a>(sends: &'a [Send], send: &'a Send) -> Option<&'a str> {
    if send.turn.is_some() {
        return send.turn.as_deref();
    }
    let before = send.replaces.as_ref()?;
    origin(sends, sends.iter().find(|send| &send.id == before)?)
}

/// What an agent in a channel wrote below a message of the secretary, and what the secretary told
/// the user about it.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ChannelAnswer {
    pub id: String,
    pub send: String,
    /// Slack's time of the last message in it.
    pub ts: String,
    /// In Slack's own markup.
    pub text: String,
    /// Unix milliseconds.
    pub at: u64,
    /// As for a user's turn: whether the secretary has read it.
    pub state: TurnState,
    pub error: Option<String>,
    pub report: Option<String>,
    /// Who wrote the report.
    pub by: Option<Choice>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Message {
    pub text: String,
    /// As KakaoTalk writes it. Empty if it is not known.
    pub time: String,
    /// When the app saw it, in the Mac's own time.
    pub seen: String,
    /// Known only of what a notification told. Agents get the name in `text`, if the room is a group.
    #[serde(skip)]
    pub by: Option<String>,
}

/// What a room of KakaoTalk that the user picked said, the newest last.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Heard {
    pub room: String,
    pub messages: Vec<Message>,
}

/// Cuts a long text and says so, because an agent must not take a part for the whole.
pub fn shortened(text: &str, most: usize) -> String {
    let length = text.chars().count();
    if length <= most {
        return text.to_string();
    }
    let kept: String = text.chars().take(most).collect();
    format!("{kept}\n[앱이 뒤의 {}자를 뺐습니다]", length - most)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cut_text_says_so() {
        assert_eq!(shortened("가나다", 3), "가나다");
        assert_eq!(
            shortened("가나다라", 3),
            "가나다\n[앱이 뒤의 1자를 뺐습니다]"
        );
    }
}
