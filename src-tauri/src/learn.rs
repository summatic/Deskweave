//! Reads from the window's records how its nodes went, and carries out the changes of the models per
//! difficulty that the user takes. The rules are in `core/learn.rs`.

use std::collections::HashMap;
use std::fs;
use std::io;
use std::path::PathBuf;

use tauri::{State, WebviewWindow};

use crate::core::learn::{propose, Proposal, Taken, Went};
use crate::desk::{Action, Records};
use crate::evoroute::Agent;
use crate::history::Histories;
use crate::records::{all, now, Store};
use crate::space::{replace_file, SpaceDirs};
use crate::workflows::{workflows_for, Choice, Level, Workflows};

/// Ends that say nothing about the model.
pub(crate) const NOT_ITS_FAULT: &[&str] = &[
    "limited",
    "lost",
    "launch",
    "blocked",
    "auth_expired",
    "canceled",
];

struct Attempt {
    run: String,
    node: String,
    choice: Choice,
    failed: bool,
    at: u64,
}

/// The nodes that leads gave a difficulty. How hard a node of the user's own workflow was is known
/// too, if a lead ran it.
pub fn went(store: &Store) -> Result<Vec<Went>, String> {
    let mut levels: HashMap<(String, String), (Level, bool)> = HashMap::new();
    for pass in store.tasks()?.into_iter().flat_map(|task| task.passes) {
        let (Some(run), Some(plan)) = (pass.run, pass.plan) else {
            continue;
        };
        let sent_back = [Action::Revise, Action::Reject];
        let sent_back = pass.remark.is_some_and(|it| sent_back.contains(&it.action));
        for (node, level) in plan.levels() {
            levels.insert((run.clone(), node.to_string()), (level, sent_back));
        }
    }
    let mut went: Vec<Went> = Vec::new();
    let mut places: HashMap<(String, String), usize> = HashMap::new();
    for attempt in attempts(store)? {
        let key = (attempt.run, attempt.node);
        let Some(&(level, sent_back)) = levels.get(&key) else {
            continue;
        };
        let known = places.entry(key).or_insert_with(|| {
            went.push(Went {
                level,
                choice: attempt.choice,
                well: !sent_back,
                at: attempt.at,
            });
            went.len() - 1
        });
        went[*known].well &= !attempt.failed;
    }
    Ok(went)
}

fn attempts(store: &Store) -> Result<Vec<Attempt>, String> {
    let rows = store.read(|db| {
        all(
            db,
            "SELECT run, node, agent, model, effort, status, failure, coalesce(ended, begun, 0)
             FROM attempts WHERE status IN ('succeeded', 'failed') ORDER BY seq",
            [],
            |row| {
                let failure: Option<String> = row.get(6)?;
                let counts = failure.is_none_or(|it| !NOT_ITS_FAULT.contains(&it.as_str()));
                let agent: String = row.get(2)?;
                let agents = [Agent::Claude, Agent::Codex, Agent::Agy];
                let agent = agents.into_iter().find(|it| it.id() == agent);
                let Some(agent) = agent.filter(|_| counts) else {
                    return Ok(None);
                };
                Ok(Some(Attempt {
                    run: row.get(0)?,
                    node: row.get(1)?,
                    choice: Choice {
                        agent,
                        model: row.get::<_, Option<String>>(3)?.unwrap_or_default(),
                        effort: row.get::<_, Option<String>>(4)?.unwrap_or_default(),
                    },
                    failed: row.get::<_, String>(5)? == "failed",
                    at: row.get::<_, i64>(7)? as u64,
                }))
            },
        )
    })?;
    Ok(rows.into_iter().flatten().collect())
}

/// Where the user's changes are kept, out of the agents' reach.
fn taken_file(dirs: &SpaceDirs) -> PathBuf {
    dirs.settings.join("learned.json")
}

fn taken(dirs: &SpaceDirs) -> Result<Vec<Taken>, String> {
    let fail = |reason: String| format!("바꾼 기록을 읽지 못했습니다: {reason}");
    match fs::read(taken_file(dirs)) {
        Ok(bytes) => serde_json::from_slice(&bytes).map_err(|err| fail(err.to_string())),
        Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(err) => Err(fail(err.to_string())),
    }
}

pub fn proposals(workflows: &Workflows, store: &Store) -> Result<Vec<Proposal>, String> {
    let dirs = workflows.dirs();
    let (levels, taken) = (workflows.levels()?, taken(dirs)?);
    Ok(propose(dirs.space, &went(store)?, &levels, &taken))
}

/// Uses the proposed model for this level from the next run on.
pub fn take(workflows: &Workflows, store: &Store, level: Level) -> Result<(), String> {
    let proposals = proposals(workflows, store)?;
    let proposal = proposals.into_iter().find(|it| it.level == level);
    let proposal = proposal.ok_or("이 제안은 더 이상 맞지 않습니다. 화면을 다시 열어 주세요.")?;
    let dirs = workflows.dirs();
    let mut taken = taken(dirs)?;
    taken.push(Taken {
        level,
        from: proposal.now,
        to: proposal.other.choice.clone(),
        at: now() as u64,
    });
    let bytes = serde_json::to_vec_pretty(&taken).map_err(|err| err.to_string())?;
    fs::create_dir_all(&dirs.settings)
        .and_then(|()| replace_file(&taken_file(dirs), &bytes))
        .map_err(|err| format!("바꾼 기록을 저장하지 못했습니다: {err}"))?;
    let mut levels = workflows.levels()?;
    levels.set(level, proposal.other.choice);
    workflows.save_levels(&levels)
}

#[tauri::command(async)]
pub fn workflow_proposals(
    window: WebviewWindow,
    histories: State<'_, Histories>,
) -> Result<Vec<Proposal>, String> {
    proposals(&workflows_for(&window)?, histories.of_window(&window)?)
}

#[tauri::command(async)]
pub fn workflow_take_proposal(
    window: WebviewWindow,
    histories: State<'_, Histories>,
    level: Level,
) -> Result<(), String> {
    take(
        &workflows_for(&window)?,
        histories.of_window(&window)?,
        level,
    )
}
