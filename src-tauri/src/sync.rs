//! Optional sync of a space's second brain with one private GitHub repository. The repository is
//! the source of truth: when both sides changed the same place, its version of the file stays.
//!
//! The git directory lives outside the space's folders. If agents could write it, they could plant
//! a hook or a setting there that git would run while it holds the token.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::Mutex;

use serde::Serialize;
use tauri::{Manager, WebviewWindow};

use crate::guard::Guard;
use crate::secrets;
use crate::space::{Space, SpaceDirs};

const TOKEN: &str = "second-brain-sync";
const TOKEN_ENV: &str = "DESKWEAVE_SYNC_TOKEN";
/// Keeps the token out of the command line, the git settings and the remote address.
const CREDENTIAL_HELPER: &str = "credential.helper=!f() { [ \"$1\" = get ] && \
    printf 'username=x-access-token\\npassword=%s\\n' \"$DESKWEAVE_SYNC_TOKEN\"; }; f";
const ATTEMPTS: usize = 3;

#[derive(Debug, Default, Serialize)]
pub struct Outcome {
    /// Files where a local change gave way to the repository's version.
    pub replaced: Vec<String>,
}

pub struct Sync {
    home: PathBuf,
    own: SpaceDirs,
    other: SpaceDirs,
}

impl Sync {
    pub fn new(home: &Path, space: Space) -> Self {
        Self {
            home: home.to_path_buf(),
            own: SpaceDirs::new(home, space),
            other: SpaceDirs::new(home, space.other()),
        }
    }

    fn git(&self, token: Option<&str>, args: &[&str]) -> Result<String, String> {
        let run = || -> io::Result<_> {
            fs::create_dir_all(&self.own.brain)?;
            let guard = Guard::new(&self.home, &self.own, &self.other)?.for_sync(&self.own)?;
            let mut command = guard.command("git")?;
            command
                .args([
                    "-c",
                    "user.name=Deskweave",
                    "-c",
                    "user.email=sync@deskweave.invalid",
                ])
                .args(["-c", "core.quotePath=false", "-c", "credential.helper="])
                .args([
                    "-c",
                    "http.lowSpeedLimit=1000",
                    "-c",
                    "http.lowSpeedTime=30",
                ]);
            if let Some(token) = token {
                command
                    .args(["-c", CREDENTIAL_HELPER])
                    .env(TOKEN_ENV, token);
            }
            command
                .args(args)
                .current_dir(&self.own.brain)
                .env("GIT_DIR", &self.own.sync)
                .env("GIT_WORK_TREE", &self.own.brain)
                .env("GIT_CONFIG_GLOBAL", "/dev/null")
                .env("GIT_CONFIG_NOSYSTEM", "1")
                .env("GIT_TERMINAL_PROMPT", "0")
                .env("LC_ALL", "C")
                .stdin(Stdio::null())
                .output()
        };
        let output = run().map_err(|err| format!("git을 실행하지 못했습니다: {err}"))?;
        if !output.status.success() {
            let reason = String::from_utf8_lossy(&output.stderr);
            return Err(format!("git {}: {}", args[0], reason.trim()));
        }
        Ok(String::from_utf8_lossy(&output.stdout).into_owned())
    }

    pub fn remote(&self) -> Option<String> {
        if !self.own.sync.join("config").exists() {
            return None;
        }
        let url = self.git(None, &["config", "remote.origin.url"]).ok()?;
        Some(url.trim().to_string())
    }

    /// Anyone can read a repository that answers without a token.
    fn is_public(&self, url: &str) -> bool {
        self.git(None, &["ls-remote", url]).is_ok()
    }

    pub fn connect(&self, token: Option<&str>, url: &str) -> Result<(), String> {
        self.git(token, &["ls-remote", url])?;
        self.git(None, &["init", "--quiet"])?;
        self.git(None, &["remote", "add", "origin", url])?;
        Ok(())
    }

    /// Forgets the repository. The documents stay in the folder.
    pub fn disconnect(&self) -> io::Result<()> {
        match fs::remove_dir_all(&self.own.sync) {
            Err(err) if err.kind() != io::ErrorKind::NotFound => Err(err),
            _ => Ok(()),
        }
    }

    pub fn run(&self, token: Option<&str>) -> Result<Outcome, String> {
        // The limits do not cover the rest of the home folder, which a planted link could expose.
        let brain = fs::symlink_metadata(&self.own.brain).map_err(|err| err.to_string())?;
        if !brain.is_dir() {
            return Err("second brain 폴더가 다른 곳을 가리키는 링크입니다.".into());
        }
        if self.own.sync.join("MERGE_HEAD").exists() {
            self.git(None, &["merge", "--abort"])?;
        }
        let mut outcome = Outcome::default();
        for attempt in 1.. {
            self.commit_local()?;
            let head = self.git(token, &["ls-remote", "--symref", "origin", "HEAD"])?;
            let branch = head
                .lines()
                .find_map(|line| line.strip_prefix("ref: ")?.split('\t').next());
            if let Some(branch) = branch {
                self.git(token, &["fetch", "--quiet", "origin", branch])?;
                outcome.replaced.extend(self.merge()?);
            }
            if self.git(None, &["rev-parse", "--verify", "HEAD"]).is_err() {
                break; // Both sides are empty.
            }
            let target = format!("HEAD:{}", branch.unwrap_or("refs/heads/main"));
            match self.git(token, &["push", "--quiet", "origin", &target]) {
                Ok(_) => break,
                // Someone else pushed since the fetch.
                Err(err) if attempt < ATTEMPTS && err.contains("[rejected]") => {}
                Err(err) => return Err(err),
            }
        }
        Ok(outcome)
    }

    fn commit_local(&self) -> Result<(), String> {
        self.git(None, &["add", "--all"])?;
        if !self.git(None, &["status", "--porcelain"])?.is_empty() {
            self.git(
                None,
                &["commit", "--quiet", "--message", "Update from Deskweave"],
            )?;
        }
        Ok(())
    }

    /// The local version of a replaced file stays in the history, in the commit before the merge.
    fn merge(&self) -> Result<Vec<String>, String> {
        let merge = [
            "merge",
            "--quiet",
            "--no-edit",
            "--allow-unrelated-histories",
            "FETCH_HEAD",
        ];
        let Err(failure) = self.git(None, &merge) else {
            return Ok(Vec::new());
        };
        let list = self.git(None, &["diff", "--name-only", "--diff-filter=U", "-z"])?;
        let conflicts: Vec<_> = list.split_terminator('\0').map(str::to_string).collect();
        if conflicts.is_empty() {
            return Err(failure);
        }
        for path in &conflicts {
            // Fails when the repository deleted the file.
            if self
                .git(None, &["checkout", "--theirs", "--", path])
                .is_ok()
            {
                self.git(None, &["add", "--", path])?;
            } else {
                self.git(None, &["rm", "--quiet", "--force", "--", path])?;
            }
        }
        self.git(None, &["commit", "--quiet", "--no-edit"])?;
        Ok(conflicts)
    }
}

/// One at a time: two runs would fight over git's lock file.
static RUNNING: Mutex<()> = Mutex::new(());

fn sync_for(window: &WebviewWindow) -> Result<(Space, Sync), String> {
    let space = Space::from_label(window.label()).ok_or("알 수 없는 창입니다.")?;
    let home = window.path().home_dir().map_err(|err| err.to_string())?;
    Ok((space, Sync::new(&home, space)))
}

fn repository_url(repository: &str) -> Option<String> {
    let (owner, name) = repository.split_once('/')?;
    let valid = |part: &str| {
        !part.is_empty()
            && !part.starts_with(['.', '-'])
            && part
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c))
    };
    (valid(owner) && valid(name)).then(|| format!("https://github.com/{owner}/{name}.git"))
}

fn run_private(sync: &Sync, token: &str, url: &str) -> Result<Outcome, String> {
    if sync.is_public(url) {
        return Err("공개 저장소에는 second brain을 올리지 않습니다.".into());
    }
    sync.run(Some(token))
}

/// The connected repository's address, or null when sync is off.
#[tauri::command(async)]
pub fn sync_status(window: WebviewWindow) -> Result<Option<String>, String> {
    Ok(sync_for(&window)?.1.remote())
}

#[tauri::command(async)]
pub fn connect_sync(
    window: WebviewWindow,
    repository: String,
    token: String,
) -> Result<Outcome, String> {
    let (space, sync) = sync_for(&window)?;
    let url = repository_url(repository.trim()).ok_or("저장소를 소유자/이름으로 적어 주세요.")?;
    let _running = RUNNING.lock().unwrap();
    if sync.remote().is_some() {
        return Err("먼저 지금 연결을 끊어 주세요.".into());
    }
    if sync.is_public(&url) {
        return Err("공개 저장소에는 second brain을 올리지 않습니다.".into());
    }
    secrets::set(space, TOKEN, token.trim())?;
    let result = sync
        .connect(Some(token.trim()), &url)
        .and_then(|()| run_private(&sync, token.trim(), &url));
    if result.is_err() {
        let _ = sync.disconnect();
        let _ = secrets::delete(space, TOKEN);
    }
    result
}

#[tauri::command(async)]
pub fn run_sync(window: WebviewWindow) -> Result<Outcome, String> {
    let (space, sync) = sync_for(&window)?;
    let _running = RUNNING.lock().unwrap();
    let url = sync.remote().ok_or("연결한 저장소가 없습니다.")?;
    let token = secrets::get(space, TOKEN)?.ok_or("토큰이 없습니다. 다시 연결해 주세요.")?;
    run_private(&sync, &token, &url)
}

#[tauri::command(async)]
pub fn disconnect_sync(window: WebviewWindow) -> Result<(), String> {
    let (space, sync) = sync_for(&window)?;
    let _running = RUNNING.lock().unwrap();
    sync.disconnect().map_err(|err| err.to_string())?;
    secrets::delete(space, TOKEN)
}

#[cfg(test)]
mod tests {
    use super::repository_url;

    #[test]
    fn only_github_repositories_can_be_named() {
        assert_eq!(
            repository_url("a-b/c.d").as_deref(),
            Some("https://github.com/a-b/c.d.git")
        );
        for name in [
            "a",
            "a/",
            "a/b/c",
            "a/../b",
            "--upload-pack/x",
            "u@evil.com/x",
            "a/b?c",
        ] {
            assert_eq!(repository_url(name), None, "{name}");
        }
    }
}
