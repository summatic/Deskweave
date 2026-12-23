//! Keeps a window's conversation and tasks in a SQLite database of its own, in
//! `~/Deskweave/records/<space>`. The guard closes that folder to the agents of both spaces.
//!
//! Every change is saved in one transaction with the event that tells of it. The database itself
//! refuses to change or delete what was written, so it also holds if this code has a mistake.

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
use serde_json::{json, Value};

use crate::desk::{From as Speaker, Pass, Records, Task, Turn, TurnState};
use crate::space::SpaceDirs;

/// Each entry takes the database one version up. Entries are only added, at the end.
const MIGRATIONS: &[&str] = &[include_str!("records.sql")];
const MAX_EVENTS: usize = 500;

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
    fn read<T>(
        &self,
        action: impl FnOnce(&Transaction) -> Result<T, Failure>,
    ) -> Result<T, String> {
        let mut db = self.lock();
        let transaction = db.transaction().map_err(Failure::from)?;
        Ok(action(&transaction)?)
    }

    fn write<T>(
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
            let known = db
                .query_row(&format!("{TURNS} WHERE request = ?1"), [request], turn)
                .optional()?;
            if let Some(known) = known {
                if known.text != turn_.text {
                    return refuse("같은 요청 ID로 다른 말이 왔습니다.");
                }
                return Ok((known, false));
            }
            add_turn(db, &turn_, Some(request), None)?;
            Ok((turn_, true))
        })
    }

    fn set_turn(&self, id: &str, state: TurnState, error: Option<&str>) -> Result<(), String> {
        self.write(|db| set_turn(db, id, state, error))
    }

    fn reply(&self, to: &str, reply: &Turn, task: Option<&Task>) -> Result<(), String> {
        if reply.task.as_ref() != task.map(|task| &task.id) {
            return Err("답과 작업이 서로 맞지 않습니다.".into());
        }
        self.write(|db| {
            set_turn(db, to, TurnState::Done, None)?;
            if let Some(task) = task {
                add_task(db, task)?;
            }
            add_turn(db, reply, None, Some(to))
        })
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
                match known.passes.get(index) {
                    Some(known) => fill_pass(db, id, index, known, pass)?,
                    None => add_pass(db, id, index, pass)?,
                }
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

enum Failure {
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

fn refuse<T>(reason: &str) -> Result<T, Failure> {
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

const TURNS: &str = "SELECT id, speaker, text, at, state, error, task FROM turns";

fn turn(row: &Row) -> rusqlite::Result<Turn> {
    Ok(Turn {
        id: row.get(0)?,
        from: from_word(row, 1)?,
        text: row.get(2)?,
        at: row.get::<_, i64>(3)? as u64,
        state: from_word(row, 4)?,
        error: row.get(5)?,
        task: row.get(6)?,
    })
}

fn add_turn(
    db: &Transaction,
    turn: &Turn,
    request: Option<&str>,
    answers: Option<&str>,
) -> Result<(), Failure> {
    db.execute(
        "INSERT INTO turns (id, request, speaker, text, at, answers, task, state, error)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
        params![
            turn.id,
            request,
            word(&turn.from),
            turn.text,
            turn.at as i64,
            answers,
            turn.task,
            word(&turn.state),
            turn.error
        ],
    )?;
    let kind = match turn.from {
        Speaker::User => "turn.said",
        Speaker::Secretary => "turn.answered",
    };
    let body = json!({"answers": answers});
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
        add_pass(db, &task.id, index, pass)?;
    }
    Ok(())
}

fn passes(db: &Transaction, task: &str) -> Result<Vec<Pass>, Failure> {
    all(
        db,
        "SELECT plan, workflow, run, workspace, report, artifact, remark, cancelled FROM passes
         WHERE task = ?1 ORDER BY number",
        [task],
        |row| {
            Ok(Pass {
                plan: from_json_if_any(row, 0)?,
                workflow: row.get(1)?,
                run: row.get(2)?,
                workspace: row.get(3)?,
                report: from_json_if_any(row, 4)?,
                artifact: row.get(5)?,
                remark: from_json_if_any(row, 6)?,
                cancelled: row.get(7)?,
            })
        },
    )
}

fn add_pass(db: &Transaction, task: &str, index: usize, pass: &Pass) -> Result<(), Failure> {
    let number = index as i64 + 1;
    db.execute(
        "INSERT INTO passes (task, number) VALUES (?1, ?2)",
        params![task, number],
    )?;
    let body = json!({"pass": number});
    event(db, "pass.begun", None, Some(task), &body)?;
    fill_pass(db, task, index, &Pass::default(), pass)
}

/// Saves what is new in `pass`, each with an event. The long texts are in the row and not in the
/// event as well.
fn fill_pass(
    db: &Transaction,
    task: &str,
    index: usize,
    known: &Pass,
    pass: &Pass,
) -> Result<(), Failure> {
    let number = index as i64 + 1;
    let fill = |column: &str, value: &str, body: Value| {
        db.execute(
            &format!("UPDATE passes SET {column} = ?3 WHERE task = ?1 AND number = ?2"),
            params![task, number, value],
        )?;
        let mut body = body;
        body["pass"] = json!(number);
        event(db, &format!("pass.{column}"), None, Some(task), &body)
    };
    if let Some(plan) = new(&known.plan, &pass.plan)? {
        let nodes: Vec<_> = plan.nodes.iter().map(|node| &node.name).collect();
        fill("plan", &to_json(plan), json!({"nodes": nodes}))?;
    }
    if let Some(workflow) = new(&known.workflow, &pass.workflow)? {
        fill("workflow", workflow, json!({"workflow": workflow}))?;
    }
    if let Some(run) = new(&known.run, &pass.run)? {
        fill("run", run, json!({"run": run}))?;
    }
    if let Some(workspace) = new(&known.workspace, &pass.workspace)? {
        fill("workspace", workspace, json!({"workspace": workspace}))?;
    }
    if let Some(report) = new(&known.report, &pass.report)? {
        let body = json!({"status": report.status, "conclusion": report.conclusion});
        fill("report", &to_json(report), body)?;
    }
    if let Some(artifact) = new(&known.artifact, &pass.artifact)? {
        fill("artifact", artifact, json!({"artifact": artifact}))?;
    }
    if let Some(remark) = new(&known.remark, &pass.remark)? {
        fill("remark", &to_json(remark), json!(remark))?;
    }
    if known.cancelled && !pass.cancelled {
        return refuse(CHANGED);
    }
    if pass.cancelled && !known.cancelled {
        db.execute(
            "UPDATE passes SET cancelled = 1 WHERE task = ?1 AND number = ?2",
            params![task, number],
        )?;
        let body = json!({"pass": number});
        event(db, "pass.cancelled", None, Some(task), &body)?;
    }
    Ok(())
}

/// The value to save, if there is one. It is an error if another one is there already.
fn new<'a, T: PartialEq>(
    known: &Option<T>,
    given: &'a Option<T>,
) -> Result<Option<&'a T>, Failure> {
    match (known, given) {
        (None, given) => Ok(given.as_ref()),
        (Some(known), Some(given)) if known == given => Ok(None),
        _ => refuse(CHANGED),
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

fn all<T>(
    db: &Transaction,
    sql: &str,
    params: impl Params,
    read: impl FnMut(&Row) -> rusqlite::Result<T>,
) -> Result<Vec<T>, Failure> {
    let mut statement = db.prepare_cached(sql)?;
    let rows = statement.query_map(params, read)?;
    Ok(rows.collect::<Result<_, _>>()?)
}

fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |age| age.as_millis() as i64)
}

fn to_json(value: &impl Serialize) -> String {
    serde_json::to_string(value).expect("records have only text keys")
}

fn from_json<T: DeserializeOwned>(row: &Row, index: usize) -> rusqlite::Result<T> {
    let text: String = row.get(index)?;
    serde_json::from_str(&text)
        .map_err(|err| rusqlite::Error::FromSqlConversionFailure(index, Type::Text, err.into()))
}

fn from_json_if_any<T: DeserializeOwned>(row: &Row, index: usize) -> rusqlite::Result<Option<T>> {
    match row.get_ref(index)?.data_type() {
        Type::Null => Ok(None),
        _ => from_json(row, index).map(Some),
    }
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
