//! Messages to agents in channels outside. See `sends.sql`.

use rusqlite::{params, OptionalExtension, Row, Transaction};
use serde::{Deserialize, Serialize};
use serde_json::json;

use super::{all, event, from_word, refuse, word, Failure, Store};
use crate::desk::From as Author;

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
    pub author: Author,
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

const SENDS: &str = "SELECT id, author, turn, replaces, channel, channel_name, agent, agent_name,
    text, at, state, automatic, reason, link FROM sends";

fn send(row: &Row) -> rusqlite::Result<Send> {
    Ok(Send {
        id: row.get(0)?,
        author: from_word(row, 1)?,
        turn: row.get(2)?,
        replaces: row.get(3)?,
        channel: row.get(4)?,
        channel_name: row.get(5)?,
        agent: row.get(6)?,
        agent_name: row.get(7)?,
        text: row.get(8)?,
        at: row.get::<_, i64>(9)? as u64,
        state: from_word(row, 10)?,
        automatic: row.get(11)?,
        reason: row.get(12)?,
        link: row.get(13)?,
    })
}

fn one(db: &Transaction, id: &str) -> Result<Send, Failure> {
    db.query_row(&format!("{SENDS} WHERE id = ?1"), [id], send)
        .optional()?
        .ok_or_else(|| Failure::Refused("없는 글입니다.".into()))
}

pub(super) fn sends(db: &Transaction) -> Result<Vec<Send>, Failure> {
    all(db, &format!("{SENDS} ORDER BY seq"), [], send)
}

pub(super) fn add(db: &Transaction, new: &Send, request: Option<&str>) -> Result<(), Failure> {
    db.execute(
        "INSERT INTO sends (id, request, author, turn, replaces, channel, channel_name, agent,
             agent_name, text, at, state, automatic, reason, link)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15)",
        params![
            new.id,
            request,
            word(&new.author),
            new.turn,
            new.replaces,
            new.channel,
            new.channel_name,
            new.agent,
            new.agent_name,
            new.text,
            new.at as i64,
            word(&new.state),
            new.automatic,
            new.reason,
            new.link
        ],
    )?;
    let body = json!({
        "send": new.id, "author": new.author, "replaces": new.replaces, "state": new.state,
        "channel": new.channel, "agent": new.agent,
    });
    event(db, "send.written", new.turn.as_deref(), None, &body)
}

/// What becomes of a message, and how it got there.
#[derive(Clone, Debug)]
pub struct Step<'a> {
    pub state: SendState,
    pub automatic: bool,
    pub reason: Option<&'a str>,
    pub link: Option<&'a str>,
}

impl Step<'_> {
    pub fn to(state: SendState) -> Self {
        Self {
            state,
            automatic: false,
            reason: None,
            link: None,
        }
    }
}

fn step(db: &Transaction, id: &str, from: &[SendState], to: &Step) -> Result<Send, Failure> {
    let known = one(db, id)?;
    if !from.contains(&known.state) {
        return refuse("이미 처리한 글입니다.");
    }
    db.execute(
        "UPDATE sends SET state = ?2, automatic = automatic OR ?3, reason = ?4, link = ?5 WHERE id = ?1",
        params![id, word(&to.state), to.automatic, to.reason, to.link],
    )?;
    let body = json!({
        "send": id, "state": to.state, "automatic": to.automatic, "reason": to.reason,
        "link": to.link,
    });
    event(db, "send.state", known.turn.as_deref(), None, &body)?;
    one(db, id)
}

impl Store {
    pub fn sends(&self) -> Result<Vec<Send>, String> {
        self.read(sends)
    }

    pub fn send(&self, id: &str) -> Result<Send, String> {
        self.read(|db| one(db, id))
    }

    /// Adds what the user wrote, unless `request` was added before. Returns whether it is new.
    pub fn add_send(&self, request: &str, new: &Send) -> Result<(Send, bool), String> {
        self.write(|db| {
            let known = db
                .query_row(&format!("{SENDS} WHERE request = ?1"), [request], send)
                .optional()?;
            if let Some(known) = known {
                let same =
                    |send: &Send| (send.channel.clone(), send.agent.clone(), send.text.clone());
                if same(&known) != same(new) {
                    return refuse("같은 요청 ID로 다른 글이 왔습니다.");
                }
                return Ok((known, false));
            }
            add(db, new, Some(request))?;
            Ok((new.clone(), true))
        })
    }

    /// Refused if the message is no longer in one of the states `from`, so nothing is decided twice.
    pub fn step_send(&self, id: &str, from: &[SendState], to: &Step) -> Result<Send, String> {
        self.write(|db| step(db, id, from, to))
    }

    /// Drops a message that is in one of the states `from` for `new`, which names it.
    pub fn replace_send(&self, id: &str, from: &[SendState], new: &Send) -> Result<(), String> {
        self.write(|db| {
            let dropped = Step {
                reason: Some("고치거나 다시 보낸 글이 대신합니다."),
                ..Step::to(SendState::Dropped)
            };
            step(db, id, from, &dropped)?;
            add(db, new, None)
        })
    }

    /// How many messages in a row went to an agent without the user deciding on one.
    pub fn automatic_in_a_row(&self, channel: &str, agent: &str) -> Result<u32, String> {
        self.read(|db| {
            Ok(db.query_row(
                "SELECT count(*) FROM sends
                 WHERE channel = ?1 AND agent = ?2 AND automatic AND seq > (
                   SELECT coalesce(max(seq), 0) FROM sends
                   WHERE channel = ?1 AND agent = ?2 AND state = 'sent' AND NOT automatic)",
                [channel, agent],
                |row| row.get(0),
            )?)
        })
    }

    /// Keeps that the user changed whether an agent gets messages without approval.
    pub fn note_rule(&self, channel: &str, agent: &str, automatic: bool) -> Result<(), String> {
        let body = json!({"channel": channel, "agent": agent, "automatic": automatic});
        self.write(|db| event(db, "send.rule", None, None, &body))
    }
}
