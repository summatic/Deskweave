//! The versions that a task's result went through, and what the user says about single parts of one.
//! Each pass that came to a report is a version. Comments go to the lead with the user's decision,
//! and the next report has to say what became of each one.

use serde::{Deserialize, Serialize};
use tauri::{State, WebviewWindow};

pub use crate::core::task::{comments, Note, Place, Side};
use crate::desk::{new_id, now, Desk, Desks, Pass, Remark, Task, TaskState};
use crate::lead::{Addressed, Report, Status};

const MOST_COMMENTS: usize = 50;
const MOST_PASSAGE_CHARS: usize = 2_000;
const MOST_COMMENT_CHARS: usize = 10_000;

/// What the page sends to add a comment. Either lines of the result or a place in the changed code.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct NewNote {
    pub start: usize,
    pub end: usize,
    pub passage: String,
    pub code: Option<Place>,
    pub text: String,
}

#[derive(Debug, Serialize)]
pub struct Version {
    /// The number of its pass, as in the name of its file. A pass without a result leaves a gap.
    pub number: usize,
    pub title: String,
    /// From the records, because agents can change the file.
    pub text: String,
    /// Its file, relative to the window's artifacts folder.
    pub path: String,
    pub status: Status,
    pub conclusion: String,
    pub notes: Vec<Note>,
    pub remark: Option<Remark>,
    /// What became of the comments on the version before.
    pub addressed: Vec<Addressed>,
    /// Whether the user can still comment on it.
    pub open: bool,
}

/// The whole result as it is written and shown.
pub fn document(report: &Report) -> String {
    format!("# {}\n\n{}\n", report.artifact.title, report.artifact.body)
}

/// The user can speak about the current result until they have decided on it.
fn is_open(task: &Task, number: usize) -> bool {
    let current = number == task.passes.len();
    let at_work = matches!(task.state, TaskState::Waiting | TaskState::Running);
    let pass = &task.passes[number - 1];
    current && !at_work && pass.report.is_some() && pass.remark.is_none()
}

fn versions(task: &Task) -> Vec<Version> {
    let numbered = task.passes.iter().enumerate();
    numbered
        .filter_map(|(index, pass)| {
            let report = pass.report.as_ref()?;
            Some(Version {
                number: index + 1,
                title: report.artifact.title.clone(),
                text: document(report),
                path: pass.artifact.clone().unwrap_or_default(),
                status: report.status,
                conclusion: report.conclusion.clone(),
                notes: pass.notes.clone(),
                remark: pass.remark.clone(),
                addressed: report.addressed.clone(),
                open: is_open(task, index + 1),
            })
        })
        .collect()
}

/// The current pass, if it is the version that the user looked at and still open.
fn open_pass(task: &mut Task, version: usize) -> Result<&mut Pass, String> {
    if version == 0 || version > task.passes.len() || !is_open(task, version) {
        return Err("이미 답했거나 지난 버전이라 코멘트를 바꿀 수 없습니다.".into());
    }
    Ok(&mut task.passes[version - 1])
}

impl Desk {
    /// Oldest first.
    pub fn versions(&self, task: &str) -> Result<Vec<Version>, String> {
        Ok(versions(&self.task(task)?))
    }

    pub fn add_note(&self, task: &str, version: usize, new: NewNote) -> Result<(), String> {
        // A line of code may be empty, and its beginning tells what happened to it.
        let passage = match new.code {
            Some(_) => new.passage.trim_end(),
            None => new.passage.trim(),
        };
        let text = new.text.trim();
        if (passage.is_empty() && new.code.is_none()) || text.is_empty() {
            return Err("글에서 부분을 고르고 코멘트를 적어 주세요.".into());
        }
        if text.chars().count() > MOST_COMMENT_CHARS {
            return Err(format!(
                "코멘트는 {MOST_COMMENT_CHARS}자까지 적을 수 있습니다."
            ));
        }
        if let Some(place) = &new.code {
            let changed = self.changes(task)?.files;
            if !changed.iter().any(|file| file.path == place.path) {
                return Err("이 작업이 바꾸지 않은 파일입니다.".into());
            }
            if place.from == 0 || place.from > place.to {
                return Err("코드에 없는 줄입니다.".into());
            }
        }
        let note = Note {
            id: new_id('n')?,
            start: new.start,
            end: new.end,
            passage: crate::core::talk::shortened(passage, MOST_PASSAGE_CHARS),
            code: new.code,
            text: text.to_string(),
            at: now(),
        };
        self.annotate(task, |task| {
            let pass = open_pass(task, version)?;
            let lines = pass
                .report
                .as_ref()
                .map_or(0, |it| document(it).lines().count());
            if note.code.is_none() && (note.start >= note.end || note.end > lines) {
                return Err("결과에 없는 부분입니다.".into());
            }
            if pass.notes.len() == MOST_COMMENTS {
                return Err(format!(
                    "코멘트는 한 버전에 {MOST_COMMENTS}개까지 달 수 있습니다."
                ));
            }
            pass.notes.push(note);
            Ok(())
        })
    }

    /// The history keeps what it said.
    pub fn remove_note(&self, task: &str, version: usize, note: &str) -> Result<(), String> {
        self.annotate(task, |task| {
            open_pass(task, version)?.notes.retain(|it| it.id != note);
            Ok(())
        })
    }
}

#[tauri::command(async)]
pub fn task_versions(
    window: WebviewWindow,
    desks: State<'_, Desks>,
    task: String,
) -> Result<Vec<Version>, String> {
    desks.of(&window)?.versions(&task)
}

#[tauri::command(async)]
pub fn task_note_add(
    window: WebviewWindow,
    desks: State<'_, Desks>,
    task: String,
    version: usize,
    note: NewNote,
) -> Result<(), String> {
    desks.of(&window)?.add_note(&task, version, note)
}

#[tauri::command(async)]
pub fn task_note_remove(
    window: WebviewWindow,
    desks: State<'_, Desks>,
    task: String,
    version: usize,
    note: String,
) -> Result<(), String> {
    desks.of(&window)?.remove_note(&task, version, &note)
}
