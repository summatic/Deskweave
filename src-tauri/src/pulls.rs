//! Opens pull requests and reads what became of their checks, with a token of its own that can write.
//! Only the user's buttons lead here.

use serde::{Deserialize, Serialize};
use serde_json::json;
use tauri::WebviewWindow;

use crate::core::task::{Ending, Pull};
use crate::github::{keep_token, space_of, ApiError, Client, API};
use crate::secrets;
use crate::space::Space;

const SECRET: &str = "github-publish";
const WEB: &str = "https://github.com";
const MOST_LOGS: usize = 5;
const MOST_CHARS_PER_LOG: usize = 6_000;

/// How the app reaches GitHub when it publishes. Tests put local things in its place.
pub struct Account {
    pub client: Client,
    pub token: String,
    /// What the repositories' addresses begin with.
    pub web: String,
}

impl Account {
    pub fn of(space: Space) -> Result<Option<Self>, String> {
        Ok(secrets::get(space, SECRET)?.map(|token| Self {
            client: Client::new(API, &token),
            token,
            web: WEB.into(),
        }))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum CheckState {
    Running,
    Done,
    Failed,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Check {
    pub name: String,
    pub state: CheckState,
    pub url: Option<String>,
}

#[derive(Debug, PartialEq, Serialize)]
pub struct PullState {
    pub ended: Option<Ending>,
    /// The commit that the checks are about.
    #[serde(skip)]
    pub head: String,
    pub checks: Vec<Check>,
}

#[derive(Deserialize)]
struct Found {
    number: u64,
    html_url: String,
}

#[derive(Deserialize)]
struct Detail {
    state: String,
    #[serde(default)]
    merged: bool,
    head: Head,
}

#[derive(Deserialize)]
struct Head {
    sha: String,
}

#[derive(Deserialize)]
struct Runs {
    workflow_runs: Vec<Run>,
}

#[derive(Deserialize)]
struct Run {
    id: u64,
    name: Option<String>,
    status: Option<String>,
    conclusion: Option<String>,
    html_url: String,
}

#[derive(Deserialize)]
struct Statuses {
    statuses: Vec<Status>,
}

#[derive(Deserialize)]
struct Status {
    context: String,
    state: String,
    description: Option<String>,
    target_url: Option<String>,
}

#[derive(Deserialize)]
struct Jobs {
    jobs: Vec<Job>,
}

#[derive(Deserialize)]
struct Job {
    id: u64,
    name: String,
    conclusion: Option<String>,
    #[serde(default)]
    steps: Vec<Step>,
}

#[derive(Deserialize)]
struct Step {
    name: String,
    conclusion: Option<String>,
}

fn outcome(conclusion: Option<&str>) -> CheckState {
    match conclusion {
        Some("success" | "neutral" | "skipped") => CheckState::Done,
        None | Some("") => CheckState::Running,
        Some(_) => CheckState::Failed,
    }
}

impl Run {
    fn state(&self) -> CheckState {
        match self.status.as_deref() {
            Some("completed") => outcome(self.conclusion.as_deref()),
            _ => CheckState::Running,
        }
    }

    fn name(&self) -> String {
        self.name.clone().unwrap_or_else(|| self.id.to_string())
    }
}

impl Status {
    fn state(&self) -> CheckState {
        match self.state.as_str() {
            "success" => CheckState::Done,
            "pending" => CheckState::Running,
            _ => CheckState::Failed,
        }
    }
}

impl Client {
    /// The open pull request of the branch, or a new one if it has none.
    pub fn open_pull(
        &self,
        repo: &str,
        branch: &str,
        base: &str,
        title: &str,
        body: &str,
    ) -> Result<Pull, ApiError> {
        let owner = repo.split('/').next().unwrap_or_default();
        let head = format!("{owner}:{branch}");
        let path = format!("/repos/{repo}/pulls");
        let known: Vec<Found> = self.get(&path, &[("head", &head), ("state", "open")])?;
        let found = match known.into_iter().next() {
            Some(found) => found,
            None => {
                let new = json!({ "title": title, "head": branch, "base": base, "body": body });
                self.post(&path, &new)?
            }
        };
        Ok(Pull {
            repo: repo.to_string(),
            number: found.number,
            url: found.html_url,
            ended: None,
        })
    }

    pub fn pull_state(&self, pull: &Pull) -> Result<PullState, ApiError> {
        let Pull { repo, number, .. } = pull;
        let detail: Detail = self.get(&format!("/repos/{repo}/pulls/{number}"), &[])?;
        let ended = match (detail.merged, detail.state.as_str()) {
            (true, _) => Some(Ending::Merged),
            (_, "closed") => Some(Ending::Closed),
            _ => None,
        };
        let head = detail.head.sha;
        let mut checks = Vec::new();
        if ended.is_none() {
            let (runs, statuses) = self.checks(repo, &head)?;
            checks.extend(runs.iter().map(|run| Check {
                name: run.name(),
                state: run.state(),
                url: Some(run.html_url.clone()),
            }));
            checks.extend(statuses.iter().map(|status| Check {
                name: status.context.clone(),
                state: status.state(),
                url: status.target_url.clone(),
            }));
        }
        Ok(PullState {
            ended,
            head,
            checks,
        })
    }

    /// Fine-grained tokens cannot read the list of all checks, so checks by other apps are missing.
    fn checks(&self, repo: &str, head: &str) -> Result<(Vec<Run>, Vec<Status>), ApiError> {
        let query = [("head_sha", head), ("per_page", "100")];
        let runs: Runs = self.get(&format!("/repos/{repo}/actions/runs"), &query)?;
        let path = format!("/repos/{repo}/commits/{head}/status");
        let statuses: Statuses = self.get(&path, &[("per_page", "100")])?;
        Ok((runs.workflow_runs, statuses.statuses))
    }

    /// What failed on the commit, for an agent. Empty if nothing did.
    pub fn failures(&self, repo: &str, head: &str) -> Result<String, ApiError> {
        let (runs, statuses) = self.checks(repo, head)?;
        let mut texts = Vec::new();
        let mut logs = 0;
        for run in runs.iter().filter(|run| run.state() == CheckState::Failed) {
            texts.push(format!("## {}", run.name()));
            let path = format!("/repos/{repo}/actions/runs/{}/jobs", run.id);
            let jobs: Jobs = self.get(&path, &[("per_page", "100")])?;
            let failed = |conclusion: &Option<String>| {
                conclusion.is_some() && outcome(conclusion.as_deref()) == CheckState::Failed
            };
            for job in jobs.jobs.iter().filter(|job| failed(&job.conclusion)) {
                let steps = job.steps.iter().filter(|step| failed(&step.conclusion));
                let steps: Vec<&str> = steps.map(|step| step.name.as_str()).collect();
                texts.push(format!(
                    "### {}\n실패한 단계: {}",
                    job.name,
                    steps.join(", ")
                ));
                if logs == MOST_LOGS {
                    continue;
                }
                logs += 1;
                texts.push(
                    match self.text(&format!("/repos/{repo}/actions/jobs/{}/logs", job.id)) {
                        Ok(log) => format!("```\n{}\n```", tail(&log)),
                        Err(err) => format!("기록을 읽지 못했습니다. {}", String::from(err)),
                    },
                );
            }
        }
        for status in statuses {
            if status.state() == CheckState::Failed {
                let said = status.description.unwrap_or_default();
                texts.push(format!("## {}\n{said}", status.context));
            }
        }
        Ok(texts.join("\n\n"))
    }
}

/// The part of a log that leads to its last error, without the times at the beginning of each line.
fn tail(log: &str) -> String {
    let lines: Vec<&str> = log
        .lines()
        .map(|line| match line.split_once(' ') {
            Some((time, rest)) if time.ends_with('Z') && time.contains('T') => rest,
            _ => line,
        })
        .collect();
    // After it come only the steps that tidy up.
    let last = lines.iter().rposition(|line| line.contains("##[error]"));
    let text = lines[..last.map_or(lines.len(), |last| last + 1)].join("\n");
    let skipped = text.chars().count().saturating_sub(MOST_CHARS_PER_LOG);
    text.chars().skip(skipped).collect()
}

/// Stores the token only after GitHub has accepted it.
#[tauri::command(async)]
pub fn publish_connect(window: WebviewWindow, token: String) -> Result<(), String> {
    keep_token(space_of(&window)?, SECRET, &token)
}

#[tauri::command(async)]
pub fn publish_disconnect(window: WebviewWindow) -> Result<(), String> {
    secrets::delete(space_of(&window)?, SECRET)
}
