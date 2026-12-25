//! What agents in channels answered. See `answers.sql`.

use rusqlite::{params, OptionalExtension, Row, Transaction};
use serde_json::json;

use super::{all, event, from_word, refuse, sends, to_json, word, Failure};
use crate::core::agent::Choice;
use crate::core::talk::{ChannelAnswer, Send, TurnState};

const ANSWERS: &str = "SELECT id, send, ts, text, at, state, error, report, model FROM answers";

fn answer(row: &Row) -> rusqlite::Result<ChannelAnswer> {
    let model: Option<String> = row.get(8)?;
    Ok(ChannelAnswer {
        id: row.get(0)?,
        send: row.get(1)?,
        ts: row.get(2)?,
        text: row.get(3)?,
        at: row.get::<_, i64>(4)? as u64,
        state: from_word(row, 5)?,
        error: row.get(6)?,
        report: row.get(7)?,
        by: model.map(|_| super::from_json(row, 8)).transpose()?,
    })
}

pub(super) fn answers(db: &Transaction) -> Result<Vec<ChannelAnswer>, Failure> {
    all(db, &format!("{ANSWERS} ORDER BY seq"), [], answer)
}

pub(super) fn add(db: &Transaction, new: &ChannelAnswer) -> Result<(), Failure> {
    db.execute(
        "INSERT INTO answers (id, send, ts, text, at, state) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        params![
            new.id,
            new.send,
            new.ts,
            new.text,
            new.at as i64,
            word(&new.state)
        ],
    )?;
    let body = json!({"answer": new.id, "send": new.send});
    event(db, "answer.came", None, None, &body)
}

pub(super) fn set(
    db: &Transaction,
    id: &str,
    state: TurnState,
    error: Option<&str>,
) -> Result<(), Failure> {
    let changed = db.execute(
        "UPDATE answers SET state = ?2, error = ?3 WHERE id = ?1",
        params![id, word(&state), error],
    )?;
    if changed == 0 {
        return refuse("없는 답입니다.");
    }
    let body = json!({"answer": id, "state": state, "error": error});
    event(db, "answer.state", None, None, &body)
}

pub(super) fn report(
    db: &Transaction,
    id: &str,
    report: &str,
    by: &Choice,
    next: &[Send],
) -> Result<(), Failure> {
    let send: Option<String> = db
        .query_row(
            "UPDATE answers SET state = 'done', error = NULL, report = ?2, model = ?3
             WHERE id = ?1 RETURNING send",
            params![id, report, to_json(by)],
            |row| row.get(0),
        )
        .optional()?;
    let Some(send) = send else {
        return refuse("없는 답입니다.");
    };
    let body = json!({"answer": id, "send": send, "sends": next.len()});
    event(db, "answer.told", None, None, &body)?;
    next.iter().try_for_each(|send| sends::add(db, send, None))
}
