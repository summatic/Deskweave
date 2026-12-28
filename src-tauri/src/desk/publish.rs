//! What the user has the app do with changes that are in the original project: a commit, a pull
//! request, and another pass for checks that failed there. Agents cannot start any of it.

use std::path::Path;

use serde::{Deserialize, Serialize};
use tauri::{State, WebviewWindow};

use super::{lock, now, Desk, Desks};
use crate::core::task::{Published, Pull, Task};
use crate::github::space_of;
use crate::publish::Standing;
use crate::pulls::{Account, PullState};

const NO_TOKEN: &str = "PR을 올릴 GitHub 토큰이 없습니다. 먼저 연결해 주세요.";

/// What the user confirmed on the page.
#[derive(Clone, Debug, Deserialize)]
pub struct Wanted {
    pub branch: String,
    /// Of the commit and of the pull request.
    pub title: String,
    /// None for a commit that stays on this computer.
    pub pull: Option<WantedPull>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct WantedPull {
    /// The repository that the page showed, because an agent could name another one meanwhile.
    pub repo: String,
    pub base: String,
    pub body: String,
}

#[derive(Debug, Serialize)]
pub struct PublishPlace {
    #[serde(flatten)]
    pub standing: Standing,
    /// A name for a new branch.
    pub suggested: String,
    /// Whether there is a token that can push.
    pub connected: bool,
}

fn project(task: &Task) -> Result<&Path, String> {
    let folder = task.order.folder.as_deref().map(Path::new);
    folder.ok_or_else(|| "프로젝트가 없는 작업입니다.".to_string())
}

fn pull(task: &Task) -> Result<(&Published, &Pull), String> {
    let published = task.published();
    published
        .and_then(|it| Some((it, it.pull.as_ref()?)))
        .ok_or_else(|| "이 작업으로 올린 PR이 없습니다.".to_string())
}

impl Desk {
    pub fn standing(&self, id: &str) -> Result<Standing, String> {
        self.projects().standing(project(&self.task(id)?)?)
    }

    /// Doing it again after a failure goes on where it stopped.
    pub fn publish(
        &self,
        id: &str,
        wanted: &Wanted,
        account: Option<&Account>,
    ) -> Result<(), String> {
        let _publishing = lock(&self.0.publishing);
        let task = self.task(id)?;
        let work = task.work(task.passes.len());
        let (Some(work), Some(_)) = (work, task.pass().applied) else {
            return Err("원본에 적용한 변경이 없습니다.".into());
        };
        let project = project(&task)?;
        let (branch, title) = (wanted.branch.trim(), wanted.title.trim());
        if title.is_empty() || branch.is_empty() {
            return Err("브랜치와 제목을 적어 주세요.".into());
        }
        let projects = self.projects();
        let standing = projects.standing(project)?;
        let to = match &wanted.pull {
            None => None,
            Some(to) => {
                let account = account.ok_or(NO_TOKEN)?;
                if standing.repo.as_ref() != Some(&to.repo) {
                    return Err(
                        "프로젝트가 가리키는 GitHub 저장소가 그사이 바뀌었습니다. 다시 확인해 주세요."
                            .into(),
                    );
                }
                if to.base.trim().is_empty() || to.base.trim() == branch {
                    return Err("PR을 합칠 브랜치는 올리는 브랜치와 달라야 합니다.".into());
                }
                Some((account, to))
            }
        };
        let commit = projects.commit_work(work, project, branch, title)?;
        let known = task.published().filter(|known| known.branch == branch);
        let mut done = Published {
            branch: branch.to_string(),
            commit,
            at: now(),
            pushed: false,
            pull: known.and_then(|known| known.pull.clone()),
        };
        // Known at once, because the next step can fail.
        self.keep(id, &done)?;
        if let Some((account, to)) = to {
            let url = format!("{}/{}.git", account.web, to.repo);
            projects.push(project, &done.commit, branch, &url, &account.token)?;
            let base = to.base.trim();
            let pull = account
                .client
                .open_pull(&to.repo, branch, base, title, to.body.trim())?;
            (done.pushed, done.pull) = (true, Some(pull));
            self.keep(id, &done)?;
        }
        Ok(())
    }

    /// It is the user's own doing and so no news to them.
    fn keep(&self, id: &str, done: &Published) -> Result<(), String> {
        self.annotate(id, |task| {
            task.pass_mut().published = Some(done.clone());
            Ok(())
        })
    }

    pub fn pull_state(&self, id: &str, account: &Account) -> Result<PullState, String> {
        let task = self.task(id)?;
        let (_, pull) = pull(&task)?;
        let state = account.client.pull_state(pull)?;
        if state.ended != pull.ended {
            self.annotate(id, |task| {
                let passes = task.passes.iter_mut().rev();
                let mut pulls = passes.filter_map(|pass| pass.published.as_mut()?.pull.as_mut());
                if let Some(known) = pulls.find(|known| known.number == pull.number) {
                    known.ended = state.ended;
                }
                Ok(())
            })?;
        }
        Ok(state)
    }

    /// Has the lead find out why checks failed. The changes come back for approval like any others.
    pub fn fix_checks(&self, id: &str, account: &Account) -> Result<(), String> {
        let task = self.task(id)?;
        let decided = |task: &Task| task.is_over() && task.pass().remark.is_some();
        if !decided(&task) {
            return Err("이 작업의 결과를 먼저 정해 주세요.".into());
        }
        if task.pass().applied.is_some()
            && !task.pass().published.as_ref().is_some_and(|it| it.pushed)
        {
            return Err("원본에 적용한 변경을 먼저 PR에 올려 주세요.".into());
        }
        let (published, pull) = pull(&task)?;
        let project = project(&task)?;
        let branch = &published.branch;
        if self.projects().standing(project)?.branch.as_ref() != Some(branch) {
            return Err(format!(
                "프로젝트가 PR의 브랜치에 있지 않습니다. {branch} 브랜치로 옮긴 뒤 다시 눌러 주세요."
            ));
        }
        let state = account.client.pull_state(pull)?;
        if self.projects().head(project)? != state.head {
            return Err(
                "이 Mac의 커밋과 PR의 커밋이 다릅니다. 올리거나 받아서 맞춘 뒤 다시 눌러 주세요."
                    .into(),
            );
        }
        let failed = account.client.failures(&pull.repo, &state.head)?;
        if failed.is_empty() {
            return Err("실패한 검사가 없습니다.".into());
        }
        self.update(id, |task| {
            // Pressed twice.
            if !decided(task) {
                return Err("이미 고치고 있습니다.".into());
            }
            task.fix_checks(failed);
            Ok(())
        })?;
        self.start(id);
        Ok(())
    }
}

fn account(window: &WebviewWindow) -> Result<Account, String> {
    Account::of(space_of(window)?)?.ok_or_else(|| NO_TOKEN.to_string())
}

#[tauri::command(async)]
pub fn task_publish_place(
    window: WebviewWindow,
    desks: State<'_, Desks>,
    task: String,
) -> Result<PublishPlace, String> {
    let short: String = task.chars().take(7).collect();
    Ok(PublishPlace {
        standing: desks.of(&window)?.standing(&task)?,
        suggested: format!("deskweave/{short}"),
        connected: Account::of(space_of(&window)?)?.is_some(),
    })
}

#[tauri::command(async)]
pub fn task_publish(
    window: WebviewWindow,
    desks: State<'_, Desks>,
    task: String,
    wanted: Wanted,
) -> Result<(), String> {
    let account = match wanted.pull {
        Some(_) => Some(account(&window)?),
        None => None,
    };
    desks.of(&window)?.publish(&task, &wanted, account.as_ref())
}

#[tauri::command(async)]
pub fn task_pull(
    window: WebviewWindow,
    desks: State<'_, Desks>,
    task: String,
) -> Result<PullState, String> {
    desks.of(&window)?.pull_state(&task, &account(&window)?)
}

#[tauri::command(async)]
pub fn task_fix_checks(
    window: WebviewWindow,
    desks: State<'_, Desks>,
    task: String,
) -> Result<(), String> {
    desks.of(&window)?.fix_checks(&task, &account(&window)?)
}
