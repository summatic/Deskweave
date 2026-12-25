//! How the desk sees Evoroute: a place where a lead's workflow runs.

use std::path::{Path, PathBuf};

use serde_json::{json, Value};

use super::{Evoroute, Status};
use crate::core::ports::{Answer, Ended, Run, RunState, Runs, Step};
use crate::core::workflow::Workflow;
use crate::space::Space;
use crate::workflows::Workflows;

/// The settings that say where the space's Evoroute is are read again at every use, because the
/// user can change them while a run goes on.
pub struct Engine {
    pub home: PathBuf,
    pub space: Space,
}

impl Engine {
    fn evoroute(&self) -> Result<Evoroute, String> {
        Evoroute::new(&self.home, self.space)
    }

    fn workflows(&self) -> Result<Workflows, String> {
        Ok(Workflows::new(self.evoroute()?))
    }

    /// The result of a run on another machine, with its copy brought here.
    fn brought(&self, mut run: Run) -> Run {
        if let (Some(id), RunState::Ended(ended)) = (&run.part, &mut run.state) {
            if let Some(copy) = ended.workspace.take() {
                match self.evoroute().and_then(|engine| engine.near(id, copy)) {
                    Ok(copy) => ended.workspace = Some(copy),
                    Err(reason) => run.state = RunState::OutOfReach(reason),
                }
            }
        }
        run
    }
}

impl Runs for Engine {
    fn reach(&self) -> Result<(), String> {
        match self.evoroute()?.start()? {
            Status::Running { .. } => Ok(()),
            Status::Stopped { address, .. } => {
                Err(format!("Evoroute에 연결하지 못했습니다: {address}"))
            }
            Status::Outdated { version } => Err(format!(
                "실행 중인 Evoroute {version}이 오래됐습니다. 새 버전으로 다시 시작해 주세요."
            )),
        }
    }

    fn find(&self, workflow: &str) -> Result<Option<String>, String> {
        let runs = self.workflows()?.runs(workflow)?;
        Ok(runs["missions"][0]["id"].as_str().map(str::to_string))
    }

    fn save(&self, workflow: &Workflow) -> Result<Option<String>, String> {
        self.workflows()?.save(workflow)
    }

    fn start(&self, workflow: &str, folder: &Path, request: &str) -> Result<String, String> {
        let folder = folder.display().to_string();
        let started = self.workflows()?.run(workflow, &folder, request)?;
        let run = started["id"].as_str().ok_or("실행 ID를 받지 못했습니다.")?;
        Ok(run.to_string())
    }

    fn look(&self, run: &str) -> Result<Run, String> {
        let workflows = self.workflows()?;
        Ok(match workflows.run_detail(run) {
            Ok(detail) => self.brought(read(&detail)),
            Err(reason) => Run {
                part: None,
                state: RunState::OutOfReach(reason),
            },
        })
    }

    fn answer(&self, attempt: &str) -> Result<Answer, String> {
        let attempt = self.evoroute()?.attempt(attempt)?;
        let text = attempt["final_output"]["text"].as_str();
        Ok(Answer {
            text: text.unwrap_or_default().to_string(),
            checks: json!({
                "fail_class": attempt["attempt"]["fail_class"],
                "verifications": attempt["verifications"],
            }),
        })
    }

    fn restart(&self, run: &str, workflow: &Workflow) -> Result<bool, String> {
        self.workflows()?.restart_spent(run, workflow)
    }

    fn cancel(&self, part: &str) -> Result<(), String> {
        self.evoroute()?.cancel(part).map(|_| ())
    }
}

fn read(detail: &Value) -> Run {
    let mission = &detail["mission"];
    let text = |value: &Value| value.as_str().map(str::to_string);
    let ended = |succeeded| {
        let steps = detail["steps"].as_array().into_iter().flatten();
        let steps = steps.map(|step| {
            let last = step["attempts"].as_array().and_then(|all| all.last());
            Step {
                id: text(&step["step_id"]).unwrap_or_default(),
                status: text(&step["status"]).unwrap_or_else(|| "unknown".into()),
                attempt: last.and_then(|last| text(&last["id"])),
                spent: last.is_some_and(|last| last["fail_class"] == "limited"),
            }
        });
        RunState::Ended(Ended {
            succeeded,
            workspace: text(&mission["workspace"]),
            steps: steps.collect(),
        })
    };
    let state = match mission["status"].as_str().unwrap_or_default() {
        "succeeded" => ended(true),
        "failed" | "aborted_limit" | "rejected" => ended(false),
        "canceled" => RunState::Cancelled,
        "waiting_input" | "waiting_review" => RunState::Asking,
        "waiting_quota" => {
            let steps = detail["steps"].as_array().into_iter().flatten();
            let open = steps.filter(|step| step["status"] != "succeeded");
            RunState::Spent(open.filter_map(|step| text(&step["step_id"])).collect())
        }
        "" => RunState::Unknown,
        _ => RunState::Working,
    };
    Run {
        part: text(&mission["id"]),
        state,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_run_is_read_by_its_status() {
        let state = |status: &str| read(&json!({ "mission": { "status": status } })).state;
        assert_eq!(state("running"), RunState::Working);
        assert_eq!(state("something new"), RunState::Working);
        assert_eq!(state("waiting_input"), RunState::Asking);
        assert_eq!(state("waiting_review"), RunState::Asking);
        assert_eq!(state("waiting_quota"), RunState::Spent(vec![]));
        assert_eq!(state("canceled"), RunState::Cancelled);
        assert_eq!(read(&json!({})).state, RunState::Unknown);
        for status in ["failed", "aborted_limit", "rejected"] {
            let RunState::Ended(ended) = state(status) else {
                panic!("{status} is not the end");
            };
            assert!(!ended.succeeded);
        }

        // It goes on in another part after the user has changed something in it.
        let detail = json!({
            "mission": { "id": "m2", "status": "succeeded", "workspace": "/copy" },
            "steps": [
                { "step_id": "a", "status": "succeeded", "attempts": [{ "id": "a1" }, { "id": "a2" }] },
                { "step_id": "b" },
            ],
        });
        let step = |id: &str, status: &str, attempt: Option<&str>| Step {
            id: id.into(),
            status: status.into(),
            attempt: attempt.map(str::to_string),
            spent: false,
        };
        let run = Run {
            part: Some("m2".into()),
            state: RunState::Ended(Ended {
                succeeded: true,
                workspace: Some("/copy".into()),
                steps: vec![
                    step("a", "succeeded", Some("a2")),
                    step("b", "unknown", None),
                ],
            }),
        };
        assert_eq!(read(&detail), run);
    }
}
