//! What was worked on in a window: finds past work in the records by workflow, node, time and
//! words, and keeps how the user wants the work list to look. Evoroute's runs are copied into the
//! records when they end, so that they can be read while it is stopped.

use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::thread;
use std::time::Duration;

use rusqlite::{params, Transaction};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tauri::{AppHandle, Manager, State, WebviewWindow};

use crate::chain::origin;
use crate::desk::{Pass, Records, Remark, Task, TaskState};
use crate::evoroute::{Evoroute, Status};
use crate::lead::{Order, Report, Status as Outcome};
use crate::records::{all, from_json, now, refuse, Failure, Store};
use crate::runs::without_schedule_tag;
use crate::space::{Space, SpaceDirs};
use crate::workflows::Workflows;

const INTERVAL: Duration = Duration::from_secs(5);
const MOST_ENTRIES: usize = 500;
const MOST_NAME_CHARS: usize = 200;
/// The `work` of every job that was given to one agent, for the filter.
const JOBS: &str = "mission:";
/// The kinds of items in the work list, as src/work/items.ts names them.
const ITEMS: &[&str] = &[
    "task:",
    "workflow:",
    JOBS,
    "terminal:",
    "document:",
    "golden:",
];

/// A run that has ended, with everything its nodes said.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Run {
    pub run: String,
    pub part: String,
    /// In Evoroute's words. Only `succeeded` went well.
    pub status: String,
    pub workflow: Option<String>,
    pub name: String,
    pub title: String,
    pub request: String,
    pub folder: Option<String>,
    pub begun: i64,
    pub ended: i64,
    pub nodes: Vec<RunNode>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct RunNode {
    pub id: String,
    pub name: String,
    pub prompt: String,
    /// The names of the nodes whose results it was given.
    pub after: Vec<String>,
    pub status: String,
    /// The id of the bot in charge.
    pub bot: Option<String>,
    pub review: Option<Value>,
    pub begun: Option<i64>,
    pub ended: Option<i64>,
    /// Oldest first.
    pub attempts: Vec<Attempt>,
    pub questions: Vec<Question>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Attempt {
    pub id: String,
    pub agent: String,
    pub model: Option<String>,
    pub effort: Option<String>,
    pub status: String,
    pub failure: Option<String>,
    pub begun: Option<i64>,
    pub ended: Option<i64>,
    pub output: String,
    /// What Evoroute checked by itself, such as the node's command.
    pub checks: Value,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Question {
    pub id: String,
    pub asked: i64,
    pub question: String,
    pub answered: Option<i64>,
    pub answer: Option<String>,
}

/// How an item of the work list is to be shown.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Listed {
    pub item: String,
    pub name: Option<String>,
    /// When the user took it off the list, in Unix milliseconds.
    pub hidden: Option<i64>,
    /// What it was called in the list.
    pub title: String,
}

/// What a bot's nodes came to, in the newest end of each run.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct BotRecord {
    pub bot: String,
    pub done: i64,
    pub failed: i64,
    /// How long the nodes that went well took.
    pub average_ms: Option<i64>,
    /// When it last ended one.
    pub last: Option<i64>,
}

/// Which past work to find. The default is all of it.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Query {
    /// The key of a task or a workflow in the work list, or `mission:` for all jobs given to one agent.
    pub work: String,
    pub node: String,
    /// When it began, in Unix milliseconds. Both included.
    pub since: Option<i64>,
    pub until: Option<i64>,
    pub words: String,
}

#[derive(Debug, Serialize)]
pub struct Found {
    /// Newest first.
    pub entries: Vec<Entry>,
    /// Whether there are more than are listed.
    pub more: bool,
    /// Everything that `Query::work` can be, whatever the rest of the query says.
    pub works: Vec<Named>,
    /// The nodes of `Query::work`.
    pub nodes: Vec<Named>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Named {
    pub id: String,
    pub name: String,
}

/// One pass of a lead over a task, or one run.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Entry {
    pub id: String,
    /// Its key in the work list.
    pub work: String,
    pub title: String,
    /// Which pass, if the task has several.
    pub pass: Option<usize>,
    pub state: TaskState,
    /// What came of it, in a line.
    pub detail: String,
    pub begun: i64,
    pub ended: Option<i64>,
}

/// Everything about one entry.
#[derive(Debug, Serialize)]
pub struct Past {
    pub entry: Entry,
    /// Only for a task.
    pub order: Option<Order>,
    pub run: Option<Run>,
    pub report: Option<Report>,
    /// The file with the report, relative to the window's artifacts folder.
    pub artifact: Option<String>,
    pub remark: Option<Remark>,
    /// When the changes went into the original project.
    pub applied: Option<u64>,
}

impl Store {
    /// Whether this end of the run is already kept.
    pub fn has_run(&self, run: &str, part: &str, status: &str) -> Result<bool, String> {
        self.read(|db| {
            Ok(db.query_row(
                "SELECT EXISTS (SELECT 1 FROM runs WHERE run = ?1 AND part = ?2 AND status = ?3)",
                [run, part, status],
                |row| row.get(0),
            )?)
        })
    }

    /// Keeps a run that has ended. The same end twice is kept once. Returns the attempts that were
    /// not known from an earlier end.
    pub fn keep_run(&self, run: &Run) -> Result<HashSet<String>, String> {
        self.write(|db| {
            let added = db.execute(
                "INSERT OR IGNORE INTO runs
                 (run, part, status, workflow, name, title, request, folder, begun, ended)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
                params![
                    run.run, run.part, run.status, run.workflow, run.name, run.title, run.request,
                    run.folder, run.begun, run.ended
                ],
            )?;
            let mut new = HashSet::new();
            if added == 0 {
                return Ok(new);
            }
            let entry = db.last_insert_rowid();
            for (place, node) in run.nodes.iter().enumerate() {
                db.execute(
                    "INSERT INTO run_nodes
                     (entry, place, node, name, prompt, after, status, review, begun, ended, bot)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
                    params![
                        entry, place as i64, node.id, node.name, node.prompt,
                        json!(node.after).to_string(), node.status,
                        node.review.as_ref().map(Value::to_string), node.begun, node.ended,
                        node.bot
                    ],
                )?;
                // A later end of the run has the earlier attempts and questions as well.
                for attempt in &node.attempts {
                    let added = db.execute(
                        "INSERT OR IGNORE INTO attempts
                         (id, run, node, agent, model, effort, status, failure, begun, ended, output, checks)
                         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
                        params![
                            attempt.id, run.run, node.id, attempt.agent, attempt.model,
                            attempt.effort, attempt.status, attempt.failure, attempt.begun,
                            attempt.ended, attempt.output, attempt.checks.to_string()
                        ],
                    )?;
                    if added > 0 {
                        new.insert(attempt.id.clone());
                    }
                }
                for question in &node.questions {
                    db.execute(
                        "INSERT OR IGNORE INTO questions
                         (id, run, node, asked, question, answered, answer)
                         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                        params![
                            question.id, run.run, node.id, question.asked, question.question,
                            question.answered, question.answer
                        ],
                    )?;
                }
            }
            Ok(new)
        })
    }

    /// Nodes that the user stopped count as neither done nor failed.
    pub fn bot_records(&self) -> Result<Vec<BotRecord>, String> {
        self.read(|db| {
            all(
                db,
                "SELECT bot, sum(status = 'succeeded'), sum(status = 'failed'),
                   CAST(avg(CASE WHEN status = 'succeeded' THEN ended - begun END) AS INTEGER),
                   max(ended)
                 FROM run_nodes
                 WHERE bot IS NOT NULL AND begun IS NOT NULL
                   AND entry IN (SELECT max(seq) FROM runs GROUP BY run)
                 GROUP BY bot",
                [],
                |row| {
                    Ok(BotRecord {
                        bot: row.get(0)?,
                        done: row.get(1)?,
                        failed: row.get(2)?,
                        average_ms: row.get(3)?,
                        last: row.get(4)?,
                    })
                },
            )
        })
    }

    /// The items whose look the user has changed.
    pub fn listing(&self) -> Result<Vec<Listed>, String> {
        self.read(listing)
    }

    /// Shows an item under the user's own name, or under its first one again if `name` is empty.
    pub fn rename(&self, item: &str, name: &str) -> Result<(), String> {
        let name: String = name.trim().chars().take(MOST_NAME_CHARS).collect();
        self.list(item, |listed| {
            listed.name = Some(name).filter(|name| !name.is_empty());
        })
    }

    /// Takes an item off the work list. Nothing else is deleted. `title` is what it is called there.
    pub fn hide(&self, item: &str, title: &str) -> Result<(), String> {
        self.list(item, |listed| {
            listed.hidden = Some(now());
            listed.title = title.to_string();
        })
    }

    pub fn show(&self, item: &str) -> Result<(), String> {
        self.list(item, |listed| listed.hidden = None)
    }

    fn list(&self, item: &str, change: impl FnOnce(&mut Listed)) -> Result<(), String> {
        if !ITEMS.iter().any(|kind| item.starts_with(kind)) {
            return Err("없는 항목입니다.".into());
        }
        self.write(|db| {
            let known = listing(db)?.into_iter().find(|listed| listed.item == item);
            let before = known.unwrap_or(Listed {
                item: item.to_string(),
                name: None,
                hidden: None,
                title: String::new(),
            });
            let mut listed = before.clone();
            change(&mut listed);
            if listed != before {
                db.execute(
                    "INSERT INTO listing (at, item, name, hidden, title) VALUES (?1, ?2, ?3, ?4, ?5)",
                    params![now(), listed.item, listed.name, listed.hidden, listed.title],
                )?;
            }
            Ok(())
        })
    }

    pub fn find(&self, query: &Query) -> Result<Found, String> {
        let tasks = self.tasks()?;
        self.read(|db| {
            let past = Everything::read(db, &tasks)?;
            let words = query.words.trim().to_lowercase();
            let said = match words.is_empty() {
                true => HashSet::new(),
                false => runs_that_say(db, &words)?,
            };
            let mut entries: Vec<Entry> = past
                .items
                .iter()
                .filter(|item| query.work.is_empty() || item.is_of(&query.work))
                .filter(|item| query.since.is_none_or(|since| item.entry.begun >= since))
                .filter(|item| query.until.is_none_or(|until| item.entry.begun <= until))
                .filter(|item| words.is_empty() || item.says(&words, &said))
                .filter_map(|item| match query.node.as_str() {
                    "" => Some(item.entry.clone()),
                    node => item.of_node(node),
                })
                .collect();
            entries.sort_by_key(|entry| std::cmp::Reverse(entry.begun));
            let more = entries.len() > MOST_ENTRIES;
            entries.truncate(MOST_ENTRIES);
            Ok(Found {
                entries,
                more,
                works: past.works(),
                nodes: past.nodes(&query.work),
            })
        })
    }

    pub fn past(&self, id: &str) -> Result<Past, String> {
        let tasks = self.tasks()?;
        self.read(|db| {
            let past = Everything::read(db, &tasks)?;
            let item = past.items.into_iter().find(|item| item.entry.id == id);
            let Some(mut item) = item else {
                return refuse("없는 기록입니다.");
            };
            if let Some(run) = &mut item.run {
                fill(db, run)?;
            }
            let pass = item.pass.cloned().unwrap_or_default();
            Ok(Past {
                entry: item.entry,
                order: item.task.map(|task| task.order.clone()),
                run: item.run,
                report: pass.report,
                artifact: pass.artifact,
                remark: pass.remark,
                applied: pass.applied,
            })
        })
    }
}

/// One entry with what it is made from. The run comes without attempts and questions.
struct Item<'a> {
    entry: Entry,
    task: Option<&'a Task>,
    pass: Option<&'a Pass>,
    run: Option<Run>,
}

struct Everything<'a> {
    items: Vec<Item<'a>>,
}

impl<'a> Everything<'a> {
    fn read(db: &Transaction, tasks: &'a [Task]) -> Result<Self, Failure> {
        let names: HashMap<String, String> = listing(db)?
            .into_iter()
            .filter_map(|listed| Some((listed.item, listed.name?)))
            .collect();
        let named = |work: &str, own: &str| names.get(work).map_or(own, String::as_str).to_string();
        let mut runs = runs(db)?;
        let times = pass_times(db)?;
        let mut items = Vec::new();
        for task in tasks {
            for (index, pass) in task.passes.iter().enumerate() {
                let number = index + 1;
                let is_last = number == task.passes.len();
                // A pass that went on with the run of the one before has the same workflow.
                let shared = task.passes[number..]
                    .iter()
                    .any(|later| later.workflow.is_some() && later.workflow == pass.workflow);
                let run = pass.workflow.as_ref().and_then(|workflow| {
                    let place = runs
                        .iter()
                        .position(|run| run.workflow.as_ref() == Some(workflow))?;
                    Some(if shared {
                        runs[place].clone()
                    } else {
                        runs.remove(place)
                    })
                });
                let time = |kind: &str| times.get(&(kind.into(), task.id.clone(), number)).copied();
                let work = format!("task:{}", task.id);
                items.push(Item {
                    entry: Entry {
                        id: format!("pass:{}:{number}", task.id),
                        title: named(&work, &task.order.title),
                        work,
                        pass: (task.passes.len() > 1).then_some(number),
                        state: if is_last { task.state } else { ended_as(pass) },
                        detail: outcome(pass, task.error.as_deref().filter(|_| is_last)),
                        begun: time("pass.begun").unwrap_or(task.created as i64),
                        ended: time("pass.report").or(run.as_ref().map(|run| run.ended)),
                    },
                    task: Some(task),
                    pass: Some(pass),
                    run,
                });
            }
        }
        items.extend(runs.into_iter().map(|run| {
            let work = match &run.workflow {
                Some(id) => format!("workflow:{id}"),
                None => format!("{JOBS}{}", run.run),
            };
            let title = named(&work, &run.title);
            Item {
                entry: Entry {
                    id: format!("run:{}", run.run),
                    work,
                    title,
                    pass: None,
                    state: state_of(&run.status),
                    detail: String::new(),
                    begun: run.begun,
                    ended: Some(run.ended),
                },
                task: None,
                pass: None,
                run: Some(run),
            }
        }));
        Ok(Self { items })
    }

    /// The ones worked on last come first. Jobs given to one agent are one choice.
    fn works(&self) -> Vec<Named> {
        let mut newest: Vec<&Item> = self.items.iter().collect();
        newest.sort_by_key(|item| std::cmp::Reverse(item.entry.begun));
        let mut known = HashSet::new();
        newest
            .into_iter()
            .map(|item| match (&item.task, &item.run) {
                (None, Some(run)) if run.workflow.is_none() => Named {
                    id: JOBS.into(),
                    name: String::new(),
                },
                (None, Some(run)) => Named {
                    id: item.entry.work.clone(),
                    name: run.name.clone(),
                },
                _ => Named {
                    id: item.entry.work.clone(),
                    name: item.entry.title.clone(),
                },
            })
            .filter(|work| known.insert(work.id.clone()))
            .collect()
    }

    fn nodes(&self, work: &str) -> Vec<Named> {
        if work.is_empty() || work == JOBS {
            return Vec::new();
        }
        let mut of_work: Vec<&Item> = self.items.iter().filter(|item| item.is_of(work)).collect();
        // A node that was renamed goes by its newest name.
        of_work.sort_by_key(|item| std::cmp::Reverse(item.entry.begun));
        let mut known = HashSet::new();
        of_work
            .into_iter()
            .flat_map(|item| item.node_names())
            .filter(|node| known.insert(node.id.clone()))
            .collect()
    }
}

impl Item<'_> {
    fn is_of(&self, work: &str) -> bool {
        self.entry.work == work || (work == JOBS && self.entry.work.starts_with(JOBS))
    }

    /// Planned nodes count before their run has ended as well.
    fn node_names(&self) -> Vec<Named> {
        let named = |id: &str, name: &str| Named {
            id: id.to_string(),
            name: name.to_string(),
        };
        if let Some(run) = &self.run {
            return run.nodes.iter().map(|it| named(&it.id, &it.name)).collect();
        }
        let plan = self.pass.and_then(|pass| pass.plan.as_ref());
        plan.map(|plan| {
            plan.steps()
                .iter()
                .map(|it| named(it.id, it.name))
                .collect()
        })
        .unwrap_or_default()
    }

    /// The entry as the history of one of its nodes. None if that node never ended in it.
    fn of_node(&self, id: &str) -> Option<Entry> {
        let nodes = &self.run.as_ref()?.nodes;
        let node = nodes.iter().find(|node| node.id == id)?;
        Some(Entry {
            state: state_of(&node.status),
            detail: String::new(),
            begun: node.begun.unwrap_or(self.entry.begun),
            ended: node.ended,
            ..self.entry.clone()
        })
    }

    /// `said` are the runs whose nodes say `words`.
    fn says(&self, words: &str, said: &HashSet<String>) -> bool {
        let has = |text: &str| text.to_lowercase().contains(words);
        let in_run = |run: &Run| {
            said.contains(&run.run) || has(&run.title) || has(&run.name) || has(&run.request)
        };
        let in_order = |order: &Order| {
            let lists = order.constraints.iter().chain(&order.exclusions);
            has(&order.title)
                || has(&order.instruction)
                || has(&order.brief)
                || lists.into_iter().any(|line| has(line))
        };
        let in_pass = |pass: &&Pass| {
            pass.report.as_ref().is_some_and(|report| {
                has(&report.conclusion) || has(&report.artifact.title) || has(&report.artifact.body)
            }) || pass.remark.as_ref().is_some_and(|it| has(&it.comment))
                || pass.plan.as_ref().is_some_and(|plan| {
                    let mut steps = plan.steps().into_iter();
                    steps.any(|step| has(step.name) || has(step.prompt))
                })
        };
        has(&self.entry.title)
            || has(&self.entry.detail)
            || self.run.as_ref().is_some_and(in_run)
            || self.task.is_some_and(|task| in_order(&task.order))
            || self.pass.as_ref().is_some_and(in_pass)
    }
}

/// How a pass ended that another one followed.
fn ended_as(pass: &Pass) -> TaskState {
    match &pass.report {
        Some(report) if report.status != Outcome::Failed => TaskState::Done,
        _ => TaskState::Failed,
    }
}

fn outcome(pass: &Pass, error: Option<&str>) -> String {
    match (&pass.report, error) {
        (Some(report), _) => report.conclusion.clone(),
        (None, Some(error)) => error.to_string(),
        (None, None) => String::new(),
    }
}

fn state_of(status: &str) -> TaskState {
    match status {
        "succeeded" | "skipped_by_condition" => TaskState::Done,
        _ => TaskState::Failed,
    }
}

fn listing(db: &Transaction) -> Result<Vec<Listed>, Failure> {
    all(
        db,
        "SELECT item, name, hidden, title FROM listing
         WHERE seq IN (SELECT max(seq) FROM listing GROUP BY item)
           AND (name IS NOT NULL OR hidden IS NOT NULL)
         ORDER BY hidden DESC, seq DESC",
        [],
        |row| {
            Ok(Listed {
                item: row.get(0)?,
                name: row.get(1)?,
                hidden: row.get(2)?,
                title: row.get(3)?,
            })
        },
    )
}

/// The newest end of each run, with its nodes but without what they said.
fn runs(db: &Transaction) -> Result<Vec<Run>, Failure> {
    let runs = all(
        db,
        "SELECT run, part, status, workflow, name, title, request, folder, begun, ended, seq
         FROM runs WHERE seq IN (SELECT max(seq) FROM runs GROUP BY run)",
        [],
        |row| {
            let run = Run {
                run: row.get(0)?,
                part: row.get(1)?,
                status: row.get(2)?,
                workflow: row.get(3)?,
                name: row.get(4)?,
                title: row.get(5)?,
                request: row.get(6)?,
                folder: row.get(7)?,
                begun: row.get(8)?,
                ended: row.get(9)?,
                nodes: Vec::new(),
            };
            Ok((row.get::<_, i64>(10)?, run))
        },
    )?;
    let nodes = all(
        db,
        "SELECT entry, node, name, prompt, after, status, review, begun, ended, bot
         FROM run_nodes ORDER BY entry, place",
        [],
        |row| {
            let node = RunNode {
                id: row.get(1)?,
                name: row.get(2)?,
                prompt: row.get(3)?,
                after: from_json(row, 4)?,
                status: row.get(5)?,
                review: match row.get_ref(6)?.data_type() {
                    rusqlite::types::Type::Null => None,
                    _ => Some(from_json(row, 6)?),
                },
                begun: row.get(7)?,
                ended: row.get(8)?,
                bot: row.get(9)?,
                attempts: Vec::new(),
                questions: Vec::new(),
            };
            Ok((row.get::<_, i64>(0)?, node))
        },
    )?;
    let mut of_run: HashMap<i64, Vec<RunNode>> = HashMap::new();
    for (entry, node) in nodes {
        of_run.entry(entry).or_default().push(node);
    }
    Ok(runs
        .into_iter()
        .map(|(entry, run)| Run {
            nodes: of_run.remove(&entry).unwrap_or_default(),
            ..run
        })
        .collect())
}

fn fill(db: &Transaction, run: &mut Run) -> Result<(), Failure> {
    for node in &mut run.nodes {
        node.attempts = all(
            db,
            "SELECT id, agent, model, effort, status, failure, begun, ended, output, checks
             FROM attempts WHERE run = ?1 AND node = ?2 ORDER BY seq",
            [&run.run, &node.id],
            |row| {
                Ok(Attempt {
                    id: row.get(0)?,
                    agent: row.get(1)?,
                    model: row.get(2)?,
                    effort: row.get(3)?,
                    status: row.get(4)?,
                    failure: row.get(5)?,
                    begun: row.get(6)?,
                    ended: row.get(7)?,
                    output: row.get(8)?,
                    checks: from_json(row, 9)?,
                })
            },
        )?;
        node.questions = all(
            db,
            "SELECT id, asked, question, answered, answer
             FROM questions WHERE run = ?1 AND node = ?2 ORDER BY asked, seq",
            [&run.run, &node.id],
            |row| {
                Ok(Question {
                    id: row.get(0)?,
                    asked: row.get(1)?,
                    question: row.get(2)?,
                    answered: row.get(3)?,
                    answer: row.get(4)?,
                })
            },
        )?;
    }
    Ok(())
}

/// When each step of each pass was written, by the kind of its event, the task and the pass.
fn pass_times(db: &Transaction) -> Result<HashMap<(String, String, usize), i64>, Failure> {
    let times = all(
        db,
        "SELECT kind, task, json_extract(body, '$.pass'), at FROM events
         WHERE kind IN ('pass.begun', 'pass.report') AND corrects IS NULL",
        [],
        |row| {
            let pass = row.get::<_, i64>(2)? as usize;
            Ok(((row.get(0)?, row.get(1)?, pass), row.get(3)?))
        },
    )?;
    Ok(times.into_iter().collect())
}

/// SQLite ignores the case of Latin letters only, which is enough beside Korean.
fn runs_that_say(db: &Transaction, words: &str) -> Result<HashSet<String>, Failure> {
    let escaped = words
        .replace('\\', "\\\\")
        .replace('%', "\\%")
        .replace('_', "\\_");
    let runs = all(
        db,
        r"SELECT run FROM attempts WHERE output LIKE ?1 ESCAPE '\'
          UNION SELECT run FROM questions
            WHERE question LIKE ?1 ESCAPE '\' OR answer LIKE ?1 ESCAPE '\'
          UNION SELECT runs.run FROM run_nodes JOIN runs ON runs.seq = run_nodes.entry
            WHERE run_nodes.name LIKE ?1 ESCAPE '\' OR run_nodes.prompt LIKE ?1 ESCAPE '\'",
        [format!("%{escaped}%")],
        |row| row.get(0),
    )?;
    Ok(runs.into_iter().collect())
}

/// Copies the runs that have ended into the records.
pub struct Recorder {
    engine: Evoroute,
    flows: Workflows,
    /// Whether the runs from before the app started have been looked at.
    caught_up: bool,
    /// The ends that are in the records.
    kept: HashSet<(String, String, String)>,
}

impl Recorder {
    pub fn new(home: &Path, space: Space) -> Result<Self, String> {
        Ok(Self {
            engine: Evoroute::new(home, space)?,
            flows: Workflows::new(Evoroute::new(home, space)?),
            caught_up: false,
            kept: HashSet::new(),
        })
    }

    /// Does nothing while Evoroute is stopped. What ended meanwhile is found the next time.
    pub fn look(&mut self, store: &Store) -> Result<(), String> {
        if !matches!(self.engine.status(), Status::Running { .. }) {
            return Ok(());
        }
        let mut problem = None;
        if self.caught_up {
            let rows = self.flows.all_runs()?;
            self.keep(store, &rows, &mut problem);
        } else {
            let mut cursor = String::new();
            loop {
                let page = format!("/api/missions?limit=200{cursor}");
                let page = self.engine.call("GET", &page, None)?;
                self.keep(store, &self.flows.as_runs(&page), &mut problem);
                match page["next_cursor"].as_str() {
                    Some(next) => cursor = format!("&cursor={next}"),
                    None => break,
                }
            }
            self.caught_up = true;
        }
        problem.map_or(Ok(()), Err)
    }

    /// One run that cannot be read does not hold back the others.
    fn keep(&mut self, store: &Store, rows: &Value, problem: &mut Option<String>) {
        for row in rows["missions"].as_array().into_iter().flatten() {
            if row["finished_at"].is_null() {
                continue;
            }
            let end = (text(&row["id"]), text(&row["part"]), text(&row["status"]));
            if self.kept.contains(&end) {
                continue;
            }
            let kept = match store.has_run(&end.0, &end.1, &end.2) {
                Ok(false) => self.gather(&end.0).and_then(|run| match run {
                    Some(run) => self.remember(&run, &store.keep_run(&run)?),
                    None => Ok(()),
                }),
                known => known.map(|_| ()),
            };
            match kept {
                Ok(()) => {
                    self.kept.insert(end);
                }
                Err(error) => *problem = Some(error),
            }
        }
    }

    /// Hands the bots what they wanted to keep of the work that went well.
    fn remember(&self, run: &Run, new: &HashSet<String>) -> Result<(), String> {
        for node in run.nodes.iter().filter(|node| node.status == "succeeded") {
            if let (Some(bot), Some(last)) = (&node.bot, node.attempts.last()) {
                if new.contains(&last.id) {
                    self.flows.remember(bot, &last.output)?;
                }
            }
        }
        Ok(())
    }

    /// None if it was carried on in the meantime.
    fn gather(&self, id: &str) -> Result<Option<Run>, String> {
        let first = self.engine.mission(id)?;
        let workflow = origin(&first["mission"]).map(|(workflow, _)| workflow);
        let detail = match workflow {
            Some(_) => self.flows.run_detail(id)?,
            None => first,
        };
        let mission = &detail["mission"];
        let Some(ended) = mission["finished_at"].as_i64() else {
            return Ok(None);
        };
        let part = text(&mission["id"]);
        let parts = match detail["parts"].as_array() {
            Some(parts) => parts.iter().map(text).collect(),
            None => vec![part.clone()],
        };
        let mut asked = Vec::new();
        for part in &parts {
            let path =
                format!("/api/interactions?target_kind=mission_input&target_id={part}&limit=50");
            let answer = self.engine.call("GET", &path, None)?;
            asked.extend(
                answer["interactions"]
                    .as_array()
                    .cloned()
                    .unwrap_or_default(),
            );
        }

        let title = without_schedule_tag(mission["title"].as_str().unwrap_or(id)).to_string();
        let request = text(&mission["inputs"]["prompt"]);
        let steps = detail["steps"].as_array().cloned().unwrap_or_default();
        let graph = detail["graph"]["nodes"].as_array();
        let mut nodes = Vec::new();
        for step in &steps {
            let id = text(&step["step_id"]);
            let drawn = graph.and_then(|nodes| nodes.iter().find(|node| node["id"] == id.as_str()));
            let name_of = |id: &Value| {
                let node = graph.and_then(|nodes| nodes.iter().find(|node| node["id"] == *id));
                text(node.map_or(id, |node| &node["name"]))
            };
            let after = match drawn {
                Some(node) => &node["after"],
                None => &step["depends_on"],
            };
            nodes.push(RunNode {
                name: match drawn {
                    Some(node) => text(&node["name"]),
                    // The only step of a job says no more than its title.
                    None if steps.len() == 1 => title.clone(),
                    None => id.clone(),
                },
                prompt: drawn.map_or(String::new(), |node| text(&node["prompt"])),
                after: after
                    .as_array()
                    .into_iter()
                    .flatten()
                    .map(name_of)
                    .collect(),
                status: text(&step["status"]),
                bot: drawn.and_then(|node| node["bot"]["id"].as_str().map(str::to_string)),
                review: Some(step["review"].clone()).filter(|review| !review.is_null()),
                begun: step["started_at"].as_i64(),
                ended: step["finished_at"].as_i64(),
                attempts: step["attempts"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .map(|attempt| self.attempt(attempt))
                    .collect::<Result<_, _>>()?,
                questions: asked
                    .iter()
                    .filter(|it| it["payload"]["meta"]["stepId"] == id.as_str())
                    .map(question)
                    .collect(),
                id,
            });
        }
        Ok(Some(Run {
            run: id.to_string(),
            part,
            status: text(&mission["status"]),
            name: match &workflow {
                Some(_) => text(&detail["graph"]["name"]),
                None => title.clone(),
            },
            workflow,
            title,
            request,
            folder: mission["inputs"]["folder"].as_str().map(str::to_string),
            begun: mission["started_at"]
                .as_i64()
                .or(mission["created_at"].as_i64())
                .unwrap_or(ended),
            ended,
            nodes,
        }))
    }

    fn attempt(&self, attempt: &Value) -> Result<Attempt, String> {
        let id = text(&attempt["id"]);
        let said = self.engine.attempt(&id)?;
        let model = attempt["model_resolved"].as_str();
        Ok(Attempt {
            agent: text(&attempt["agent"]),
            model: model
                .or(attempt["model"].as_str())
                .map(str::to_string),
            effort: attempt["effort"].as_str().map(str::to_string),
            status: text(&attempt["status"]),
            failure: attempt["fail_class"].as_str().map(str::to_string),
            begun: attempt["started_at"].as_i64(),
            ended: attempt["finished_at"].as_i64(),
            output: text(&said["final_output"]["text"]),
            checks: json!(attempt["verifications"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|check| json!({
                    "type": check["type"], "verdict": check["verdict"], "evidence": check["evidence"],
                }))
                .collect::<Vec<_>>()),
            id,
        })
    }
}

fn question(asked: &Value) -> Question {
    let payload = &asked["payload"];
    let action = &asked["answer"]["action"];
    let label = payload["options"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|option| !action.is_null() && option["id"] == *action)
        .map_or_else(|| text(action), |option| text(&option["label"]));
    let own = text(&asked["answer"]["value"]);
    let answer = [label, own]
        .into_iter()
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(": ");
    Question {
        id: text(&asked["id"]),
        asked: asked["created_at"].as_i64().unwrap_or_default(),
        question: text(&payload["text"]),
        answered: asked["decided_at"].as_i64(),
        answer: Some(answer).filter(|answer| !answer.is_empty()),
    }
}

fn text(value: &Value) -> String {
    value.as_str().unwrap_or_default().to_string()
}

/// Both windows' records, opened a second time beside the desks' own.
pub struct Histories(HashMap<Space, Result<Store, String>>);

impl Histories {
    /// Has to come after the desks, which prepare the folders.
    pub fn open(app: &AppHandle) -> Result<Self, String> {
        let home = app.path().home_dir().map_err(|err| err.to_string())?;
        let open = |space| (space, Store::open(&SpaceDirs::new(&home, space)));
        Ok(Self(Space::ALL.into_iter().map(open).collect()))
    }

    pub fn of(&self, space: Space) -> Result<&Store, String> {
        let store = self.0.get(&space).ok_or("알 수 없는 창입니다.")?;
        store.as_ref().map_err(Clone::clone)
    }

    pub(crate) fn of_window(&self, window: &WebviewWindow) -> Result<&Store, String> {
        self.of(Space::from_label(window.label()).ok_or("알 수 없는 창입니다.")?)
    }
}

/// Watches the runs of both windows.
pub fn start(app: &AppHandle) -> Result<(), String> {
    let home = app.path().home_dir().map_err(|err| err.to_string())?;
    for space in Space::ALL {
        let mut recorder = Recorder::new(&home, space)?;
        let app = app.clone();
        thread::spawn(move || {
            let mut last = String::new();
            loop {
                let looked = app
                    .state::<Histories>()
                    .of(space)
                    .and_then(|store| recorder.look(store));
                let problem = looked.err().unwrap_or_default();
                if !problem.is_empty() && problem != last {
                    eprintln!(
                        "{} 창의 실행 기록을 남기지 못했습니다: {problem}",
                        space.title()
                    );
                }
                last = problem;
                thread::sleep(INTERVAL);
            }
        });
    }
    Ok(())
}

#[tauri::command(async)]
pub fn past_works(
    window: WebviewWindow,
    histories: State<'_, Histories>,
    query: Query,
) -> Result<Found, String> {
    histories.of_window(&window)?.find(&query)
}

#[tauri::command(async)]
pub fn bot_records(
    window: WebviewWindow,
    histories: State<'_, Histories>,
) -> Result<Vec<BotRecord>, String> {
    histories.of_window(&window)?.bot_records()
}

#[tauri::command(async)]
pub fn past_work(
    window: WebviewWindow,
    histories: State<'_, Histories>,
    id: String,
) -> Result<Past, String> {
    histories.of_window(&window)?.past(&id)
}

#[tauri::command(async)]
pub fn work_listing(
    window: WebviewWindow,
    histories: State<'_, Histories>,
) -> Result<Vec<Listed>, String> {
    histories.of_window(&window)?.listing()
}

#[tauri::command(async)]
pub fn work_rename(
    window: WebviewWindow,
    histories: State<'_, Histories>,
    item: String,
    name: String,
) -> Result<(), String> {
    histories.of_window(&window)?.rename(&item, &name)
}

#[tauri::command(async)]
pub fn work_hide(
    window: WebviewWindow,
    histories: State<'_, Histories>,
    item: String,
    title: String,
) -> Result<(), String> {
    histories.of_window(&window)?.hide(&item, &title)
}

#[tauri::command(async)]
pub fn work_show(
    window: WebviewWindow,
    histories: State<'_, Histories>,
    item: String,
) -> Result<(), String> {
    histories.of_window(&window)?.show(&item)
}
