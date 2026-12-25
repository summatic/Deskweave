//! Workflows that start at a set time. Each space's Evoroute keeps its schedules and starts them,
//! also while the app is closed. The app only has to start Evoroute again after a restart of the Mac.

use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tauri::WebviewWindow;

use crate::evoroute::{agents_for, evoroute_for, Agent, Evoroute, Mode, ASK, CHANGE};
use crate::space::Space;
use crate::workflows::{Workflows, OWN_PREFIX};

#[derive(Debug, Deserialize)]
pub struct Schedule {
    /// None for a new one.
    pub id: Option<String>,
    pub name: String,
    pub workflow: String,
    /// Only for the two built-in workflows. The others name an agent in each step.
    pub agent: Agent,
    pub folder: String,
    pub prompt: String,
    pub timing: Timing,
    pub enabled: bool,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Timing {
    /// Minute, hour, day, month and weekday, in the time zone of Evoroute's machine.
    Cron(String),
    /// Once, in milliseconds since 1970.
    RunAt(i64),
}

impl Evoroute {
    /// The space's schedules, and the workflows that can be scheduled.
    pub fn schedules(&self) -> Result<Value, String> {
        let schedules = self.call("GET", "/api/schedules", None)?["schedules"].take();
        let mut workflows = self.call("GET", "/api/workflows", None)?["workflows"].take();
        // Evoroute still knows the workflows that were deleted in the editor.
        let own: Vec<String> = Workflows::new(Self::new(self.home(), self.dirs().space)?)
            .library()?
            .workflows
            .iter()
            .map(|workflow| workflow.registered_id())
            .collect();
        if let Some(list) = workflows.as_array_mut() {
            list.retain(|workflow| {
                let id = workflow["id"].as_str().unwrap_or_default();
                id == ASK || id == CHANGE || own.iter().any(|own| own == id)
            });
        }
        self.mark(&schedules)?;
        Ok(json!({ "schedules": schedules, "workflows": workflows }))
    }

    /// Remembers whether a schedule still has to run, see `waits`.
    pub(crate) fn mark(&self, schedules: &Value) -> Result<(), String> {
        let waiting = schedules
            .as_array()
            .is_some_and(|list| list.iter().any(|one| !one["next_run_at"].is_null()));
        let marker = marker(self.home(), self.dirs().space);
        if !waiting {
            let _ = fs::remove_file(&marker);
        } else if !marker.exists() {
            fs::write(&marker, "").map_err(|err| format!("{}: {err}", marker.display()))?;
        }
        Ok(())
    }

    pub fn save_schedule(&self, schedule: &Schedule) -> Result<Value, String> {
        let mut body = json!({
            "name": schedule.name,
            "workflow": schedule.workflow,
            "inputs": { "folder": self.folder(&schedule.folder), "prompt": schedule.prompt },
            "agents": agents(self.dirs().space, &schedule.workflow, schedule.agent)?,
            "enabled": schedule.enabled,
        });
        match &schedule.timing {
            Timing::Cron(cron) => body["cron"] = json!(cron),
            Timing::RunAt(time) => body["run_at"] = json!(time),
        }
        match &schedule.id {
            Some(id) => self.call("PUT", &path(id)?, Some(body))?,
            None => self.call("POST", "/api/schedules", Some(body))?,
        };
        self.schedules()
    }

    pub fn delete_schedule(&self, id: &str) -> Result<Value, String> {
        self.call("DELETE", &path(id)?, None)?;
        self.schedules()
    }
}

/// Starts the space's Evoroute if a schedule is waiting there, so that it does not depend on a pane
/// being opened first.
pub fn resume(home: &Path, space: Space) -> Result<(), String> {
    if waits(home, space) {
        Evoroute::new(home, space)?.start()?;
    }
    Ok(())
}

/// Whether the space has a schedule that still has to run, as far as Evoroute last said.
pub fn waits(home: &Path, space: Space) -> bool {
    marker(home, space).exists()
}

/// Exists while the space has a schedule that still has to run. The spaces' programs cannot write here.
fn marker(home: &Path, space: Space) -> PathBuf {
    home.join("Deskweave")
        .join(format!("{}-schedules", space.id()))
}

fn can_be_scheduled(workflow: &str) -> bool {
    workflow == ASK || workflow == CHANGE || workflow.starts_with(OWN_PREFIX)
}

fn agents(space: Space, workflow: &str, agent: Agent) -> Result<Vec<&'static str>, String> {
    match workflow {
        ASK => agents_for(space, Mode::Ask, agent),
        CHANGE => agents_for(space, Mode::Change, agent),
        // The steps name their agents. This is the list they may come from.
        own if can_be_scheduled(own) => Ok(match space {
            Space::Personal => vec!["claude", "codex", "agy"],
            Space::Work => vec!["claude"],
        }),
        _ => Err("예약할 수 없는 워크플로우입니다.".to_string()),
    }
}

fn path(id: &str) -> Result<String, String> {
    let valid = !id.is_empty()
        && id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"_-".contains(&byte));
    valid
        .then(|| format!("/api/schedules/{id}"))
        .ok_or("잘못된 ID입니다.".to_string())
}

#[tauri::command(async)]
pub fn schedules(window: WebviewWindow) -> Result<Value, String> {
    evoroute_for(&window)?.schedules()
}

#[tauri::command(async)]
pub fn save_schedule(window: WebviewWindow, schedule: Schedule) -> Result<Value, String> {
    evoroute_for(&window)?.save_schedule(&schedule)
}

#[tauri::command(async)]
pub fn delete_schedule(window: WebviewWindow, id: String) -> Result<Value, String> {
    evoroute_for(&window)?.delete_schedule(&id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_schedule_gets_only_agents_that_its_window_allows() {
        assert_eq!(
            agents(Space::Work, "dw-report", Agent::Auto).unwrap(),
            ["claude"]
        );
        assert!(agents(Space::Work, ASK, Agent::Agy).is_err());
        assert!(agents(Space::Personal, ASK, Agent::Codex).is_err());
        assert!(agents(Space::Personal, "other", Agent::Auto).is_err());
    }

    #[test]
    fn ids_cannot_change_the_path() {
        assert_eq!(path("user_1a-2b").unwrap(), "/api/schedules/user_1a-2b");
        for id in ["", "..", "a/b", "a?b"] {
            assert!(path(id).is_err(), "{id}");
        }
    }
}
