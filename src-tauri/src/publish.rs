//! Commits the work that the user approved, and pushes that commit.
//!
//! Agents can write a project's Git settings, so git never gets the token there. It pushes from an
//! empty repository of the app's own, which only borrows the project's objects.

use std::collections::HashMap;
use std::fs;
use std::io;
use std::path::Path;
use std::process::Stdio;

use serde::Serialize;

use crate::apply::{Entry, File, Work};
use crate::changes::Projects;
use crate::guard::Guard;
use crate::network;
use crate::sync::{CREDENTIAL_HELPER, TOKEN_ENV};

const ASKED_TOGETHER: usize = 500;
/// Branches that work is merged into and not done on.
const SHARED: [&str; 4] = ["main", "master", "develop", "dev"];

/// Where a project stands, for what the page suggests.
#[derive(Debug, PartialEq, Serialize)]
pub struct Standing {
    /// The repository on GitHub that `origin` names, as "owner/name".
    pub repo: Option<String>,
    /// Missing when no branch is checked out.
    pub branch: Option<String>,
    /// Whether that is a branch that others work from too.
    pub shared: bool,
    /// The branch on GitHub that the current one is closest to.
    pub base: Option<String>,
    /// How many commits the current branch has that `base` does not.
    pub ahead: usize,
}

impl Projects {
    pub fn standing(&self, project: &Path) -> Result<Standing, String> {
        let top = self.top_of(project)?;
        let url = self.git(&top, &["config", "--get", "remote.origin.url"]);
        let branch = self.branch(&top);
        let default = self
            .git(
                &top,
                &["symbolic-ref", "--short", "refs/remotes/origin/HEAD"],
            )
            .ok()
            .and_then(|name| Some(name.trim().strip_prefix("origin/")?.to_string()));
        let mut bases: Vec<&str> = default.as_deref().into_iter().chain(SHARED).collect();
        let shared = branch.as_deref().is_some_and(|name| bases.contains(&name));
        if let (true, Some(name)) = (shared, &branch) {
            bases = vec![name];
        }
        let ahead = |base: &str| {
            let range = format!("refs/remotes/origin/{base}..HEAD");
            let count = self.git(&top, &["rev-list", "--count", &range]).ok()?;
            count.trim().parse::<usize>().ok()
        };
        let closest = bases
            .iter()
            .filter_map(|base| Some((ahead(base)?, *base)))
            // The first one of those equally close, which is the default branch.
            .min_by_key(|(ahead, _)| *ahead);
        Ok(Standing {
            repo: url.ok().and_then(|url| repository(url.trim())),
            shared,
            base: closest.map(|(_, base)| base.to_string()),
            ahead: closest.map_or(0, |(ahead, _)| ahead),
            branch,
        })
    }

    fn branch(&self, project: &Path) -> Option<String> {
        let name = self.git(project, &["symbolic-ref", "--quiet", "--short", "HEAD"]);
        name.ok().map(|name| name.trim().to_string())
    }

    /// Commits what `work` changed and nothing else, and returns the commit. If the user already
    /// committed it, that is the current one.
    pub fn commit_work(
        &self,
        work: Work,
        project: &Path,
        branch: &str,
        message: &str,
    ) -> Result<String, String> {
        if !work.copy.is_dir() {
            return Err(
                "작업의 복사본이 지워져 무엇을 커밋할지 알 수 없습니다. 직접 커밋해 주세요.".into(),
            );
        }
        let mut entries = self.wanted(work)?;
        let now = self.files(project, &entries)?;
        let other = differing(&entries, &now);
        if !other.is_empty() {
            return Err(format!(
                "적용한 뒤에 또 바뀐 파일이 있어 커밋하지 않았습니다: {}. 그 변경까지 넣으려면 직접 커밋해 주세요.",
                other.join(", ")
            ));
        }
        if self.branch(project).as_deref() != Some(branch) {
            // It also turns short forms such as "@{-1}" into the name of a branch.
            let name = self.git(project, &["check-ref-format", "--branch", branch]);
            if name.ok().as_deref().map(str::trim) != Some(branch) {
                return Err(format!("브랜치 이름으로 쓸 수 없습니다: {branch}"));
            }
            self.git(project, &["switch", "--quiet", "--create", branch])
                .map_err(|err| format!("새 브랜치를 만들지 못했습니다. {err}"))?;
        }
        let committed = self.committed(project, &entries)?;
        entries.retain(|entry| committed.get(&entry.path) != Some(&entry.new));
        if !entries.is_empty() {
            let names: Vec<&str> = entries.iter().map(|entry| entry.path.as_str()).collect();
            let names = names.join("\0");
            let these = ["--pathspec-from-file=-", "--pathspec-file-nul"];
            let mut add = vec!["add", "--all"];
            add.extend(these);
            self.git_with(project, names.as_bytes(), &add)?;
            // Leaves alone what else is staged.
            let mut commit = vec!["commit", "--quiet", "--only", "--message", message];
            commit.extend(these);
            self.git_with(project, names.as_bytes(), &commit)
                .map_err(|err| format!("커밋하지 못했습니다. {err}"))?;
            let committed = self.committed(project, &entries)?;
            let other = differing(&entries, &committed);
            if !other.is_empty() {
                return Err(format!(
                    "커밋한 내용이 승인한 것과 다릅니다: {}",
                    other.join(", ")
                ));
            }
        }
        self.head(project)
    }

    /// The files of `entries` as they are in the last commit.
    fn committed(
        &self,
        project: &Path,
        entries: &[Entry],
    ) -> Result<HashMap<String, File>, String> {
        let mut found: HashMap<String, File> = HashMap::new();
        for some in entries.chunks(ASKED_TOGETHER) {
            let mut args = vec!["ls-tree", "-z", "HEAD", "--"];
            args.extend(some.iter().map(|entry| entry.path.as_str()));
            found.extend(some.iter().map(|entry| (entry.path.clone(), None)));
            // "<mode> <type> <hash>\t<path>"
            for line in self.git(project, &args)?.split_terminator('\0') {
                let (file, path) = line.split_once('\t').unwrap_or((line, ""));
                let fields: Vec<&str> = file.split(' ').collect();
                let [mode, _, hash] = fields[..] else {
                    return Err("git의 답을 읽지 못했습니다.".into());
                };
                found.insert(path.to_string(), Some((mode.into(), hash.into())));
            }
        }
        Ok(found)
    }

    /// Never replaces commits that only the other side has.
    pub fn push(
        &self,
        project: &Path,
        commit: &str,
        branch: &str,
        url: &str,
        token: &str,
    ) -> Result<(), String> {
        let find = [
            "rev-parse",
            "--path-format=absolute",
            "--git-path",
            "objects",
        ];
        let objects = self.git(project, &find)?;
        let own = self.own.settings.join("push");
        let failed = |err: io::Error| format!("올릴 준비를 하지 못했습니다: {err}");
        match fs::remove_dir_all(&own) {
            Err(err) if err.kind() != io::ErrorKind::NotFound => return Err(failed(err)),
            _ => {}
        }
        fs::create_dir_all(&own).map_err(failed)?;
        self.git_apart(&own, None, &["init", "--quiet", "--bare", "--template="])?;
        fs::write(own.join("objects/info/alternates"), objects).map_err(failed)?;
        let target = format!("{commit}:refs/heads/{branch}");
        let pushed = self.git_apart(&own, Some(token), &["push", "--quiet", url, &target]);
        let _ = fs::remove_dir_all(&own);
        pushed.map_err(|err| match err.contains("[rejected]") {
            true => "GitHub의 브랜치에 이 Mac에 없는 커밋이 있어 올리지 않았습니다. 받아서 합친 뒤 다시 올려 주세요.".into(),
            false => format!("올리지 못했습니다. {err}"),
        })
    }

    fn git_apart(&self, own: &Path, token: Option<&str>, args: &[&str]) -> Result<(), String> {
        let run = || -> io::Result<_> {
            let guard = Guard::new(&self.home, &self.own, &self.other)?.for_push(own)?;
            let mut command = guard.command("git")?;
            command.args(["-c", "credential.helper="]);
            if let Some(token) = token {
                command
                    .args(["-c", CREDENTIAL_HELPER])
                    .env(TOKEN_ENV, token);
            }
            command
                .args(["-c", "http.lowSpeedLimit=1000"])
                .args(["-c", "http.lowSpeedTime=30"])
                .args(args)
                .current_dir(own)
                .envs(network::proxy_env(&self.home))
                .env("GIT_DIR", own)
                .env("GIT_CONFIG_GLOBAL", "/dev/null")
                .env("GIT_CONFIG_NOSYSTEM", "1")
                .env("GIT_TERMINAL_PROMPT", "0")
                .env("LC_ALL", "C")
                .stdin(Stdio::null())
                .output()
        };
        let output = run().map_err(|err| format!("git을 실행하지 못했습니다: {err}"))?;
        if !output.status.success() {
            return Err(String::from_utf8_lossy(&output.stderr).trim().to_string());
        }
        Ok(())
    }
}

fn differing<'a>(entries: &'a [Entry], now: &HashMap<String, File>) -> Vec<&'a str> {
    let other = entries
        .iter()
        .filter(|entry| now.get(&entry.path) != Some(&entry.new));
    other.map(|entry| entry.path.as_str()).collect()
}

/// "owner/name" of an address on GitHub.
fn repository(url: &str) -> Option<String> {
    let starts = [
        "https://github.com/",
        "git@github.com:",
        "ssh://git@github.com/",
    ];
    let path = starts.iter().find_map(|start| url.strip_prefix(start))?;
    let path = path.trim_end_matches('/');
    let path = path.strip_suffix(".git").unwrap_or(path);
    crate::sync::repository_url(path).map(|_| path.to_string())
}

#[cfg(test)]
mod tests {
    use super::repository;

    #[test]
    fn only_addresses_on_github_name_a_repository() {
        for url in [
            "https://github.com/a/b.git",
            "https://github.com/a/b/",
            "git@github.com:a/b.git",
            "ssh://git@github.com/a/b",
        ] {
            assert_eq!(repository(url).as_deref(), Some("a/b"), "{url}");
        }
        for url in [
            "https://github.com.evil.example/a/b",
            "https://evil.example/https://github.com/a/b",
            "/tmp/a/b",
            "https://github.com/a",
        ] {
            assert_eq!(repository(url), None, "{url}");
        }
    }
}
