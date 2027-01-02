//! Keeps a window's conversation and tasks in a SQLite database of its own, in
//! `~/Deskweave/records/<space>`. The guard closes that folder to the agents of both spaces.
//!
//! Every change is saved in one transaction with the event that tells of it. The database itself
//! refuses to change or delete what was written, so it also holds if this code has a mistake.

mod answers;
mod rooms;
mod sends;

use std::fs::{self, DirBuilder, OpenOptions, Permissions};
use std::io;
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt};
use std::path::Path;
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use rusqlite::types::Type;
use rusqlite::{params, Connection, OptionalExtension, Params, Row, Transaction};
use serde::de::DeserializeOwned;
use serde::Serialize;
use serde_json::{json, Map, Value};

use crate::core::agent::Choice;
use crate::core::talk::{ChannelAnswer, Heard};
use crate::desk::{From as Speaker, Pass, Records, Task, Turn, TurnState};
use crate::memory::{Digest, Side, Topic};
use crate::space::SpaceDirs;
pub use sends::{Send, SendState, Step};

/// Each entry takes the database one version up. Entries are only added, at the end.
const MIGRATIONS: &[&str] = &[
    include_str!("records.sql"),
    include_str!("records-2.sql"),
    include_str!("records-3.sql"),
    include_str!("records/sends.sql"),
    include_str!("history.sql"),
    include_str!("records/answers.sql"),
    include_str!("records/rooms.sql"),
    include_str!("records/notices.sql"),
    include_str!("history-2.sql"),
    include_str!("records/files.sql"),
];
const MAX_EVENTS: usize = 500;
/// The fields of a `Pass` that are written once. The others can change, and each change is an event.
const OUTCOMES: &[&str] = &[
    "plan", "workflow", "run", "commit", "report", "remark", "applied",
];

pub struct Store(Mutex<Connection>);

/// One step in the history of a window.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Event {
    pub seq: i64,
    /// Unix milliseconds.
    pub at: i64,
    pub kind: String,
    pub turn: Option<String>,
    pub task: Option<String>,
    pub body: Value,
    /// The event that this one sets right.
    pub corrects: Option<i64>,
}

/// Which part of the history to read. The default is its beginning.
#[derive(Clone, Debug, Default)]
pub struct Span<'a> {
    pub task: Option<&'a str>,
    /// Unix milliseconds, both included.
    pub since: Option<i64>,
    pub until: Option<i64>,
    /// The `seq` of the last event of the page before.
    pub after: i64,
}

impl Store {
    pub fn open(dirs: &SpaceDirs) -> Result<Self, String> {
        connect(&dirs.records)
            .map(|db| Self(Mutex::new(db)))
            .map_err(|err| format!("기록을 열지 못했습니다: {}", String::from(err)))
    }

    /// Up to 500 events, oldest first.
    pub fn events(&self, span: &Span) -> Result<Vec<Event>, String> {
        self.read(|db| {
            all(
                db,
                "SELECT seq, at, kind, turn, task, body, corrects FROM events
                 WHERE seq > ?1 AND (?2 IS NULL OR task = ?2)
                   AND at BETWEEN ?3 AND ?4 ORDER BY seq LIMIT ?5",
                params![
                    span.after,
                    span.task,
                    span.since.unwrap_or(0),
                    span.until.unwrap_or(i64::MAX),
                    MAX_EVENTS as i64
                ],
                |row| {
                    Ok(Event {
                        seq: row.get(0)?,
                        at: row.get(1)?,
                        kind: row.get(2)?,
                        turn: row.get(3)?,
                        task: row.get(4)?,
                        body: from_json(row, 5)?,
                        corrects: row.get(6)?,
                    })
                },
            )
        })
    }

    /// Says that an event was wrong. It stays, and the new one names it. To set a correction right,
    /// correct the correction.
    pub fn correct(&self, seq: i64, body: &Value) -> Result<i64, String> {
        self.write(|db| {
            let added = db.execute(
                "INSERT INTO events (at, kind, turn, task, body, corrects)
                 SELECT ?2, kind, turn, task, ?3, seq FROM events
                 WHERE seq = ?1 AND seq NOT IN (SELECT corrects FROM events WHERE corrects IS NOT NULL)",
                params![seq, now(), body.to_string()],
            )?;
            if added == 0 {
                return refuse("없는 기록이거나 이미 바로잡은 기록입니다.");
            }
            Ok(db.last_insert_rowid())
        })
    }

    fn lock(&self) -> MutexGuard<'_, Connection> {
        // A panic leaves nothing half done, because its transaction was rolled back.
        self.0.lock().unwrap_or_else(|err| err.into_inner())
    }

    /// In one transaction, so that several reads see the same moment.
    pub(crate) fn read<T>(
        &self,
        action: impl FnOnce(&Transaction) -> Result<T, Failure>,
    ) -> Result<T, String> {
        let mut db = self.lock();
        let transaction = db.transaction().map_err(Failure::from)?;
        Ok(action(&transaction)?)
    }

    pub(crate) fn write<T>(
        &self,
        action: impl FnOnce(&Transaction) -> Result<T, Failure>,
    ) -> Result<T, String> {
        let mut db = self.lock();
        let transaction = db
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
            .map_err(Failure::from)?;
        let done = action(&transaction)?;
        transaction.commit().map_err(Failure::from)?;
        Ok(done)
    }
}

impl Records for Store {
    fn turns(&self) -> Result<Vec<Turn>, String> {
        self.read(|db| all(db, &format!("{TURNS} ORDER BY seq"), [], turn))
    }

    fn say(&self, request: &str, turn_: Turn) -> Result<(Turn, bool), String> {
        self.write(|db| {
            if let Some(known) = known(db, request, &turn_)? {
                return Ok((known, false));
            }
            add_turn(db, &turn_, Some(request), None)?;
            Ok((turn_, true))
        })
    }

    fn begin_side(&self, side: &Side, request: &str, turn_: Turn) -> Result<(Turn, bool), String> {
        if turn_.side.as_ref() != Some(&side.id) {
            return Err("사이드 대화와 첫 말이 서로 맞지 않습니다.".into());
        }
        self.write(|db| {
            if let Some(known) = known(db, request, &turn_)? {
                return Ok((known, false));
            }
            db.execute(
                "INSERT INTO sides (id, title, after, at, closed) VALUES (?1, ?2, ?3, ?4, ?5)",
                params![side.id, side.title, side.after, side.at as i64, side.closed],
            )?;
            add_turn(db, &turn_, Some(request), None)?;
            let body = json!({"side": side.id, "title": side.title, "after": side.after});
            event(db, "side.begun", Some(&turn_.id), None, &body)?;
            Ok((turn_, true))
        })
    }

    fn close_side(&self, id: &str, closed: bool) -> Result<(), String> {
        self.write(|db| {
            let changed = db.execute(
                "UPDATE sides SET closed = ?2 WHERE id = ?1 AND closed != ?2",
                params![id, closed],
            )?;
            if changed == 0 {
                return Ok(());
            }
            let kind = if closed { "side.closed" } else { "side.opened" };
            event(db, kind, None, None, &json!({"side": id}))
        })
    }

    fn sides(&self) -> Result<Vec<Side>, String> {
        self.read(|db| {
            let sql = "SELECT id, title, after, at, closed FROM sides ORDER BY seq";
            all(db, sql, [], |row| {
                Ok(Side {
                    id: row.get(0)?,
                    title: row.get(1)?,
                    after: row.get(2)?,
                    at: row.get::<_, i64>(3)? as u64,
                    closed: row.get(4)?,
                })
            })
        })
    }

    fn begin_topic(&self, topic: &Topic) -> Result<(), String> {
        self.write(|db| {
            db.execute(
                "INSERT INTO topics (after, at) VALUES (?1, ?2)",
                params![topic.after, topic.at as i64],
            )?;
            event(db, "topic.begun", Some(&topic.after), None, &json!({}))
        })
    }

    fn topics(&self) -> Result<Vec<Topic>, String> {
        self.read(|db| {
            all(db, "SELECT after, at FROM topics ORDER BY seq", [], |row| {
                Ok(Topic {
                    after: row.get(0)?,
                    at: row.get::<_, i64>(1)? as u64,
                })
            })
        })
    }

    fn add_digest(&self, digest: &Digest) -> Result<(), String> {
        self.write(|db| {
            db.execute(
                "INSERT INTO digests (id, side, through, body) VALUES (?1, ?2, ?3, ?4)",
                params![digest.id, digest.side, digest.through, to_json(digest)],
            )?;
            let body = json!({
                "digest": digest.id,
                "side": digest.side,
                "notes": digest.notes.len(),
                "closed": digest.closed.len(),
                "model": digest.model,
            });
            event(db, "memory.saved", Some(&digest.through), None, &body)
        })
    }

    fn digests(&self) -> Result<Vec<Digest>, String> {
        self.read(|db| {
            all(db, "SELECT body FROM digests ORDER BY seq", [], |row| {
                from_json(row, 0)
            })
        })
    }

    fn set_turn(&self, id: &str, state: TurnState, error: Option<&str>) -> Result<(), String> {
        self.write(|db| set_turn(db, id, state, error))
    }

    fn reply(
        &self,
        to: &str,
        reply: &Turn,
        task: Option<&Task>,
        sends: &[Send],
    ) -> Result<(), String> {
        if reply.task.as_ref() != task.map(|task| &task.id) {
            return Err("답과 작업이 서로 맞지 않습니다.".into());
        }
        self.write(|db| {
            set_turn(db, to, TurnState::Done, None)?;
            if let Some(task) = task {
                add_task(db, task)?;
            }
            add_turn(db, reply, None, Some(to))?;
            sends.iter().try_for_each(|send| sends::add(db, send, None))
        })
    }

    fn sends(&self) -> Result<Vec<Send>, String> {
        Store::sends(self)
    }

    fn heard(&self, rooms: &[String], words: &str) -> Result<Vec<Heard>, String> {
        self.read(|db| rooms::heard(db, rooms, words))
    }

    fn answers(&self) -> Result<Vec<ChannelAnswer>, String> {
        self.read(answers::answers)
    }

    fn add_answer(&self, answer: &ChannelAnswer) -> Result<(), String> {
        self.write(|db| answers::add(db, answer))
    }

    fn set_answer(&self, id: &str, state: TurnState, error: Option<&str>) -> Result<(), String> {
        self.write(|db| answers::set(db, id, state, error))
    }

    fn report(&self, id: &str, report: &str, by: &Choice, sends: &[Send]) -> Result<(), String> {
        self.write(|db| answers::report(db, id, report, by, sends))
    }

    fn tasks(&self) -> Result<Vec<Task>, String> {
        self.read(|db| {
            let mut tasks = all(db, &format!("{TASKS} ORDER BY seq"), [], task)?;
            for task in &mut tasks {
                task.passes = passes(db, &task.id)?;
            }
            Ok(tasks)
        })
    }

    /// What was filled in before has to be the same in `task`. The rest is saved.
    fn save_task(&self, task_: &Task) -> Result<(), String> {
        self.write(|db| {
            let id = task_.id.as_str();
            let mut known = db
                .query_row(&format!("{TASKS} WHERE id = ?1"), [id], task)
                .optional()?
                .ok_or_else(|| Failure::Refused("없는 작업입니다.".into()))?;
            known.passes = passes(db, id)?;
            if known.order != task_.order
                || known.created != task_.created
                || known.passes.len() > task_.passes.len()
            {
                return refuse(CHANGED);
            }
            for (index, pass) in task_.passes.iter().enumerate() {
                save_pass(db, id, index, known.passes.get(index), pass)?;
            }
            db.execute(
                "UPDATE tasks SET updated = ?2, state = ?3, stage = ?4, error = ?5 WHERE id = ?1",
                params![
                    id,
                    task_.updated as i64,
                    word(&task_.state),
                    task_.stage.as_ref().map(word),
                    task_.error
                ],
            )?;
            if (known.state, known.stage, &known.error) != (task_.state, task_.stage, &task_.error)
            {
                let body =
                    json!({"state": task_.state, "stage": task_.stage, "error": task_.error});
                event(db, "task.state", None, Some(id), &body)?;
            }
            Ok(())
        })
    }
}

const CHANGED: &str = "이미 기록한 내용은 바꿀 수 없습니다.";

pub(crate) enum Failure {
    Refused(String),
    Database(rusqlite::Error),
}

impl From<rusqlite::Error> for Failure {
    fn from(err: rusqlite::Error) -> Self {
        Self::Database(err)
    }
}

impl From<io::Error> for Failure {
    fn from(err: io::Error) -> Self {
        Self::Refused(err.to_string())
    }
}

impl From<Failure> for String {
    fn from(failure: Failure) -> Self {
        match failure {
            Failure::Refused(reason) => reason,
            Failure::Database(err) => format!("기록 오류: {err}"),
        }
    }
}

pub(crate) fn refuse<T>(reason: &str) -> Result<T, Failure> {
    Err(Failure::Refused(reason.to_string()))
}

fn connect(folder: &Path) -> Result<Connection, Failure> {
    DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(folder)?;
    fs::set_permissions(folder, Permissions::from_mode(0o700))?;
    let file = folder.join("records.db");
    // SQLite gives its side files the permissions of the database, so that has to come first.
    OpenOptions::new()
        .create(true)
        .append(true)
        .mode(0o600)
        .open(&file)?;
    let mut db = Connection::open(file)?;
    db.busy_timeout(Duration::from_secs(5))?;
    db.pragma_update(None, "journal_mode", "WAL")?;
    db.pragma_update(None, "synchronous", "FULL")?;
    // Without it, macOS can still lose the last changes in a power cut.
    db.pragma_update(None, "fullfsync", true)?;
    db.pragma_update(None, "foreign_keys", true)?;

    let transaction = db.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
    let version: i64 = transaction.pragma_query_value(None, "user_version", |row| row.get(0))?;
    let Some(missing) = MIGRATIONS.get(version as usize..) else {
        return refuse("더 새로운 Deskweave가 만든 기록입니다. 앱을 새 버전으로 바꿔 주세요.");
    };
    for step in missing {
        transaction.execute_batch(step)?;
    }
    transaction.pragma_update(None, "user_version", MIGRATIONS.len() as i64)?;
    transaction.commit()?;
    Ok(db)
}

const TURNS: &str =
    "SELECT id, speaker, text, at, state, error, task, side, adopted, model, files FROM turns";

/// What came with this request before, if anything did.
fn known(db: &Transaction, request: &str, new: &Turn) -> Result<Option<Turn>, Failure> {
    let known = db
        .query_row(&format!("{TURNS} WHERE request = ?1"), [request], turn)
        .optional()?;
    match known {
        Some(known) if known.text != new.text || known.files != new.files => {
            refuse("같은 요청 ID로 다른 말이 왔습니다.")
        }
        known => Ok(known),
    }
}

fn turn(row: &Row) -> rusqlite::Result<Turn> {
    Ok(Turn {
        id: row.get(0)?,
        from: from_word(row, 1)?,
        text: row.get(2)?,
        at: row.get::<_, i64>(3)? as u64,
        state: from_word(row, 4)?,
        error: row.get(5)?,
        task: row.get(6)?,
        side: row.get(7)?,
        adopted: row.get(8)?,
        by: match row.get_ref(9)?.data_type() {
            Type::Null => None,
            _ => Some(from_json(row, 9)?),
        },
        files: from_json(row, 10)?,
    })
}

fn add_turn(
    db: &Transaction,
    turn: &Turn,
    request: Option<&str>,
    answers: Option<&str>,
) -> Result<(), Failure> {
    db.execute(
        "INSERT INTO turns (id, request, speaker, text, at, answers, task, state, error, side, adopted, model, files)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)",
        params![
            turn.id,
            request,
            word(&turn.from),
            turn.text,
            turn.at as i64,
            answers,
            turn.task,
            word(&turn.state),
            turn.error,
            turn.side,
            turn.adopted,
            turn.by.as_ref().map(to_json),
            to_json(&turn.files)
        ],
    )?;
    let kind = match turn.from {
        Speaker::User => "turn.said",
        Speaker::Secretary => "turn.answered",
    };
    let body =
        json!({"answers": answers, "side": turn.side, "adopted": turn.adopted, "model": turn.by});
    event(db, kind, Some(&turn.id), turn.task.as_deref(), &body)
}

fn set_turn(
    db: &Transaction,
    id: &str,
    state: TurnState,
    error: Option<&str>,
) -> Result<(), Failure> {
    // An answered turn stays answered, so an instruction cannot start a second task.
    let changed = db.execute(
        "UPDATE turns SET state = ?2, error = ?3 WHERE id = ?1 AND state != 'done'",
        params![id, word(&state), error],
    )?;
    if changed == 0 {
        return refuse("없는 말이거나 이미 답한 말입니다.");
    }
    let body = json!({"state": state, "error": error});
    event(db, "turn.state", Some(id), None, &body)
}

const TASKS: &str = r#"SELECT id, "order", state, stage, error, created, updated FROM tasks"#;

/// Without its passes.
fn task(row: &Row) -> rusqlite::Result<Task> {
    Ok(Task {
        id: row.get(0)?,
        order: from_json(row, 1)?,
        state: from_word(row, 2)?,
        stage: match row.get_ref(3)?.data_type() {
            Type::Null => None,
            _ => Some(from_word(row, 3)?),
        },
        error: row.get(4)?,
        created: row.get::<_, i64>(5)? as u64,
        updated: row.get::<_, i64>(6)? as u64,
        passes: Vec::new(),
    })
}

fn add_task(db: &Transaction, task: &Task) -> Result<(), Failure> {
    db.execute(
        r#"INSERT INTO tasks (id, "order", created, updated, state, stage, error)
           VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)"#,
        params![
            task.id,
            to_json(&task.order),
            task.created as i64,
            task.updated as i64,
            word(&task.state),
            task.stage.as_ref().map(word),
            task.error
        ],
    )?;
    let body = json!({"title": task.order.title});
    event(db, "task.begun", None, Some(&task.id), &body)?;
    for (index, pass) in task.passes.iter().enumerate() {
        save_pass(db, &task.id, index, None, pass)?;
    }
    Ok(())
}

fn passes(db: &Transaction, task: &str) -> Result<Vec<Pass>, Failure> {
    let mut passes: Vec<Map<String, Value>> = all(
        db,
        "SELECT progress FROM passes WHERE task = ?1 ORDER BY number",
        [task],
        |row| from_json(row, 0),
    )?;
    let outcomes = all(
        db,
        "SELECT number, name, value FROM outcomes WHERE task = ?1",
        [task],
        |row| {
            let value: Value = from_json(row, 2)?;
            Ok((row.get::<_, i64>(0)?, row.get::<_, String>(1)?, value))
        },
    )?;
    for (number, name, value) in outcomes {
        passes[number as usize - 1].insert(name, value);
    }
    passes
        .into_iter()
        .map(|fields| serde_json::from_value(Value::Object(fields)))
        .collect::<Result<_, _>>()
        .map_err(|err| Failure::Refused(format!("기록을 읽지 못했습니다: {err}")))
}

/// Saves what is new in a pass, with an event for each field.
fn save_pass(
    db: &Transaction,
    task: &str,
    index: usize,
    known: Option<&Pass>,
    pass: &Pass,
) -> Result<(), Failure> {
    let number = index as i64 + 1;
    if known.is_none() {
        db.execute(
            "INSERT INTO passes (task, number, progress) VALUES (?1, ?2, '{}')",
            params![task, number],
        )?;
        let body = json!({"pass": number});
        event(db, "pass.begun", None, Some(task), &body)?;
    }
    let before = fields(known.unwrap_or(&Pass::default()));
    let mut progress = Map::new();
    for (name, value) in fields(pass) {
        let same = before.get(&name) == Some(&value);
        let is_outcome = OUTCOMES.contains(&name.as_str());
        if !same {
            if is_outcome {
                if !before[&name].is_null() {
                    return refuse(CHANGED);
                }
                db.execute(
                    "INSERT INTO outcomes (task, number, name, value) VALUES (?1, ?2, ?3, ?4)",
                    params![task, number, name, value.to_string()],
                )?;
            }
            // The long texts are in `outcomes` and not here as well.
            let value = match name.as_str() {
                "plan" => json!({"nodes": value["nodes"].as_array().map(Vec::len)}),
                "report" => json!({"status": value["status"], "conclusion": value["conclusion"]}),
                _ => value.clone(),
            };
            let body = json!({"pass": number, "value": value});
            event(db, &format!("pass.{name}"), None, Some(task), &body)?;
        }
        if !is_outcome {
            progress.insert(name, value);
        }
    }
    db.execute(
        "UPDATE passes SET progress = ?3 WHERE task = ?1 AND number = ?2",
        params![task, number, Value::Object(progress).to_string()],
    )?;
    Ok(())
}

fn fields(pass: &Pass) -> Map<String, Value> {
    match json!(pass) {
        Value::Object(fields) => fields,
        other => unreachable!("a pass is an object: {other}"),
    }
}

fn event(
    db: &Transaction,
    kind: &str,
    turn: Option<&str>,
    task: Option<&str>,
    body: &Value,
) -> Result<(), Failure> {
    db.execute(
        "INSERT INTO events (at, kind, turn, task, body) VALUES (?1, ?2, ?3, ?4, ?5)",
        params![now(), kind, turn, task, body.to_string()],
    )?;
    Ok(())
}

pub(crate) fn all<T>(
    db: &Transaction,
    sql: &str,
    params: impl Params,
    read: impl FnMut(&Row) -> rusqlite::Result<T>,
) -> Result<Vec<T>, Failure> {
    let mut statement = db.prepare_cached(sql)?;
    let rows = statement.query_map(params, read)?;
    Ok(rows.collect::<Result<_, _>>()?)
}

pub(crate) fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |age| age.as_millis() as i64)
}

fn to_json(value: &impl Serialize) -> String {
    serde_json::to_string(value).expect("records have only text keys")
}

pub(crate) fn from_json<T: DeserializeOwned>(row: &Row, index: usize) -> rusqlite::Result<T> {
    let text: String = row.get(index)?;
    serde_json::from_str(&text)
        .map_err(|err| rusqlite::Error::FromSqlConversionFailure(index, Type::Text, err.into()))
}

/// The name of an enum's value, as in the JSON that the page gets.
fn word(value: &impl Serialize) -> String {
    match json!(value) {
        Value::String(word) => word,
        other => unreachable!("not a plain name: {other}"),
    }
}

fn from_word<T: DeserializeOwned>(row: &Row, index: usize) -> rusqlite::Result<T> {
    serde_json::from_value(Value::String(row.get(index)?))
        .map_err(|err| rusqlite::Error::FromSqlConversionFailure(index, Type::Text, err.into()))
}
