//! Reads what changed in a Git project, for the pane that shows an agent's work.
//!
//! Agents can write a project's Git settings, and some of those name programs that git starts. So
//! git runs inside the space's guard, where it can do no more than the agents themselves.

use std::collections::HashMap;
use std::fs;
use std::io::{self, Write};
use std::os::unix::fs::DirBuilderExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU32, Ordering};

use serde::{Deserialize, Serialize};
use tauri::{Manager, WebviewWindow};

use crate::guard::Guard;
use crate::space::{Space, SpaceDirs};

const MAX_FILES: usize = 1000;
const MAX_UNTRACKED: usize = 2000;
const MAX_LINES: usize = 5000;
const MAX_LINE_CHARS: usize = 2000;
const MAX_PROJECT_DEPTH: usize = 4;
/// Folders of a space that hold no projects of the user.
const NOT_PROJECTS: &[&str] = &["accounts", "artifacts", "evoroute", "second-brain", "shell"];

/// Without a user's own settings for how a diff looks, because the pane parses it.
pub(crate) const DIFF: &[&str] = &[
    "diff",
    "--no-color",
    "--no-ext-diff",
    "--no-textconv",
    "--find-renames",
    "--submodule=short",
    "--ignore-submodules=dirty",
    "--src-prefix=a/",
    "--dst-prefix=b/",
];

/// The commit that the files are compared with.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Since {
    /// The last commit.
    Commit,
    /// Where the current branch left the main one. On the main branch, what was last pushed.
    Branch,
    /// Where a delegated job began. Its clone has a branch that Evoroute made for it.
    Job,
    /// What one node of a workflow committed in such a clone, without what came before or after it.
    Node,
}

#[derive(Debug, Serialize)]
pub struct Changes {
    /// The project's top folder.
    pub folder: PathBuf,
    /// Missing when no branch is checked out.
    pub branch: Option<String>,
    pub since: Since,
    /// What `since` can be here.
    pub choices: Vec<Since>,
    pub files: Vec<FileChange>,
    /// More files changed than the list holds.
    pub truncated: bool,
}

#[derive(Debug, PartialEq, Serialize)]
pub struct FileChange {
    pub path: String,
    /// Set when the file was renamed.
    pub old_path: Option<String>,
    /// Git's letter: A, D, M, R, T or U.
    pub status: char,
    /// Missing for files that are not text or are too large.
    pub lines: Option<Lines>,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct Lines {
    pub added: u32,
    pub removed: u32,
}

#[derive(Debug, Serialize)]
pub struct Patch {
    pub text: String,
    pub truncated: bool,
}

/// The files that differ between two commits, or between a commit and the project.
#[derive(Debug, Serialize)]
pub struct Changed {
    pub files: Vec<FileChange>,
    /// Whether some were left out.
    pub truncated: bool,
}

impl Changed {
    /// Reads `git diff --raw --numstat -z`.
    pub(crate) fn parse(output: &str) -> Self {
        let mut files = parse_files(output);
        let truncated = files.len() > MAX_FILES;
        files.truncate(MAX_FILES);
        Self { files, truncated }
    }
}

pub struct Projects {
    pub(crate) home: PathBuf,
    pub(crate) own: SpaceDirs,
    pub(crate) other: SpaceDirs,
}

/// A project with a copy of its index that also names the untracked files, so that one diff covers
/// them too. The project's own index stays as the agent left it.
struct Snapshot<'a> {
    projects: &'a Projects,
    top: PathBuf,
    index: TempDir,
    truncated: bool,
}

impl Projects {
    pub fn new(home: &Path, space: Space) -> Self {
        Self {
            home: home.to_path_buf(),
            own: SpaceDirs::new(home, space),
            other: SpaceDirs::new(home, space.other()),
        }
    }

    /// Git projects in the space, and the worktrees that Claude Code makes inside them.
    pub fn list(&self) -> Vec<PathBuf> {
        let mut found = Vec::new();
        let mut folders = vec![(self.own.root.clone(), 0)];
        while let Some((folder, depth)) = folders.pop() {
            let is_project = depth > 0 && folder.join(".git").exists();
            let inside = if is_project {
                folder.join(".claude").join("worktrees")
            } else {
                folder.clone()
            };
            if is_project {
                found.push(folder);
            }
            if depth == MAX_PROJECT_DEPTH {
                continue;
            }
            for child in fs::read_dir(inside).into_iter().flatten().flatten() {
                let name = child.file_name();
                let name = name.to_string_lossy();
                let skipped = name.starts_with('.')
                    || name == "node_modules"
                    || (depth == 0 && NOT_PROJECTS.contains(&name.as_ref()));
                // The type of a link is not a folder, so links are not followed.
                if !skipped && child.file_type().is_ok_and(|kind| kind.is_dir()) {
                    folders.push((child.path(), depth + 1));
                }
            }
        }
        found.sort();
        found
    }

    pub fn changes(&self, folder: &Path, since: Option<Since>) -> Result<Changes, String> {
        let top = self.top_of(folder)?;
        let branch = self
            .git(&top, &["symbolic-ref", "--quiet", "--short", "HEAD"])
            .ok()
            .map(|name| name.trim().to_string());
        let choices = self.choices(&top, branch.as_deref());
        let since = since
            .filter(|since| choices.contains(since))
            .unwrap_or(choices[0]);
        let base = self.base(&top, since)?;
        let snapshot = Snapshot::take(self, top)?;
        let mut args = DIFF.to_vec();
        args.extend(["--raw", "--numstat", "-z", &base, "--"]);
        let Changed { files, truncated } = Changed::parse(&snapshot.git(&args)?);
        Ok(Changes {
            folder: snapshot.top.clone(),
            branch,
            since,
            choices,
            files,
            truncated: truncated || snapshot.truncated,
        })
    }

    /// Like `changes`, but shows first what the named node did, if it has committed anything.
    pub fn changes_with_node(
        &self,
        folder: &Path,
        since: Option<Since>,
        node: &str,
    ) -> Result<Changes, String> {
        let top = self.top_of(folder)?;
        let Some([from, to]) = self.commits_of(&top, node)? else {
            return self.changes(folder, since);
        };
        let mut changes = self.changes(folder, since)?;
        changes.choices.insert(0, Since::Node);
        if since.is_none_or(|since| since == Since::Node) {
            let mut args = DIFF.to_vec();
            args.extend(["--raw", "--numstat", "-z", &from, &to, "--"]);
            let Changed { files, truncated } = Changed::parse(&self.git(&top, &args)?);
            changes.since = Since::Node;
            changes.files = files;
            changes.truncated = truncated;
        }
        Ok(changes)
    }

    pub fn node_patch(
        &self,
        folder: &Path,
        node: &str,
        path: &str,
        old_path: Option<&str>,
    ) -> Result<Patch, String> {
        let top = self.top_of(folder)?;
        let [from, to] = self
            .commits_of(&top, node)?
            .ok_or("이 노드가 바꾼 내용을 찾지 못했습니다.")?;
        let mut args = DIFF.to_vec();
        args.extend(["--patch", "--unified=3", &from, &to, "--"]);
        args.extend(old_path);
        args.push(path);
        Ok(Patch::shortened(&self.git(&top, &args)?))
    }

    /// The commit before the node's work and its last one. Evoroute commits each try as
    /// "evo: <run> <node>". When a node was done again later, only the last time counts.
    fn commits_of(&self, top: &Path, node: &str) -> Result<Option<[String; 2]>, String> {
        let branch = self
            .git(top, &["symbolic-ref", "--quiet", "--short", "HEAD"])
            .unwrap_or_default();
        if !branch.starts_with("evo/") {
            return Ok(None);
        }
        let range = format!("{}..HEAD", self.base(top, Since::Job)?);
        // Merging nodes that worked side by side makes commits with the same text.
        let log = self.git(top, &["log", "--no-merges", "--format=%H %P %s", &range])?;
        let own: Vec<(&str, &str)> = log
            .lines()
            .filter_map(|line| {
                let (commit, rest) = line.split_once(' ')?;
                let (parent, text) = rest.split_once(' ')?;
                let (_, name) = text.strip_prefix("evo: ")?.split_once(' ')?;
                (name == node).then_some((commit, parent))
            })
            .collect();
        let Some(&(last, mut from)) = own.first() else {
            return Ok(None);
        };
        while let Some((_, parent)) = own.iter().find(|(commit, _)| *commit == from) {
            from = parent;
        }
        Ok(Some([from.to_string(), last.to_string()]))
    }

    /// `old_path` has to be given for a renamed file. Otherwise it would look like a new one.
    pub fn patch(
        &self,
        folder: &Path,
        since: Since,
        path: &str,
        old_path: Option<&str>,
    ) -> Result<Patch, String> {
        let top = self.top_of(folder)?;
        let base = self.base(&top, since)?;
        let snapshot = Snapshot::take(self, top)?;
        let mut args = DIFF.to_vec();
        args.extend(["--patch", "--unified=3", &base, "--"]);
        args.extend(old_path);
        args.push(path);
        Ok(Patch::shortened(&snapshot.git(&args)?))
    }

    /// Finds the project around a folder. The search ends at the space's own folder, because the
    /// user may keep the whole home folder in Git.
    pub(crate) fn top_of(&self, folder: &Path) -> Result<PathBuf, String> {
        let real = |path: &Path| path.canonicalize().map_err(|_| "이 Mac에 없는 폴더입니다.");
        // Without delegated work there is no folder for copies yet.
        let roots = [real(&self.own.root), real(&self.own.copies)];
        let inside = |path: &Path| roots.iter().flatten().any(|root| path.starts_with(root));
        let folder = real(folder)?;
        if !inside(&folder) {
            return Err("이 창의 폴더 안에 있는 프로젝트만 볼 수 있습니다.".into());
        }
        let top = self
            .git(&folder, &["rev-parse", "--show-toplevel"])
            .map_err(|err| {
                if err.contains("not a git repository") {
                    "Git 저장소가 아니라서 변경 내용을 알 수 없습니다.".to_string()
                } else {
                    err
                }
            })?;
        let top = PathBuf::from(top.trim_end_matches('\n'));
        // A project's settings can name another folder as its files.
        if !inside(&real(&top)?) {
            return Err("이 창의 폴더 안에 있는 프로젝트만 볼 수 있습니다.".into());
        }
        Ok(top)
    }

    /// Never empty. The first one is the default.
    fn choices(&self, top: &Path, branch: Option<&str>) -> Vec<Since> {
        if branch.is_some_and(|name| name.starts_with("evo/")) {
            return vec![Since::Job];
        }
        let mut choices = vec![Since::Commit];
        let head = self.git(top, &["rev-parse", "--verify", "HEAD"]);
        if let (Ok(head), Ok(base)) = (head, self.base(top, Since::Branch)) {
            if head.trim() != base {
                choices.push(Since::Branch);
            }
        }
        choices
    }

    fn base(&self, top: &Path, since: Since) -> Result<String, String> {
        let commit = match since {
            Since::Commit => self
                .git(top, &["rev-parse", "--verify", "HEAD"])
                // Nothing is committed yet, so everything is new.
                .or_else(|_| self.git(top, &["hash-object", "-t", "tree", "/dev/null"]))?,
            Since::Branch => {
                let current = self
                    .git(top, &["symbolic-ref", "--quiet", "HEAD"])
                    .unwrap_or_default();
                let refs = self.git(
                    top,
                    &[
                        "for-each-ref",
                        "--format=%(refname)",
                        "refs/remotes/origin/HEAD",
                        "refs/remotes/origin/main",
                        "refs/remotes/origin/master",
                        "refs/remotes/origin/develop",
                        "refs/heads/main",
                        "refs/heads/master",
                        "refs/heads/develop",
                    ],
                )?;
                let mut args = vec!["merge-base", "HEAD"];
                args.extend(refs.lines().filter(|name| *name != current.trim()));
                if args.len() == 2 {
                    return Err("비교할 브랜치가 없습니다.".into());
                }
                // Given several branches, git answers with the closest point to HEAD.
                self.git(top, &args)?
            }
            Since::Job => {
                let branch = self.git(top, &["symbolic-ref", "--quiet", "HEAD"])?;
                // The oldest entry in the record of where the branch pointed is its creation.
                self.git(
                    top,
                    &["log", "--walk-reflogs", "--format=%H", branch.trim()],
                )?
                .lines()
                .last()
                .ok_or("이 작업이 시작된 커밋을 찾지 못했습니다.")?
                .to_string()
            }
            Since::Node => return Err("어느 노드인지 알 수 없습니다.".into()),
        };
        Ok(commit.trim().to_string())
    }

    pub(crate) fn git(&self, folder: &Path, args: &[&str]) -> Result<String, String> {
        self.git_with(folder, b"", args)
    }

    /// Sends all of `input` before it reads the answer, so a long answer has to come after it.
    pub(crate) fn git_with(
        &self,
        folder: &Path,
        input: &[u8],
        args: &[&str],
    ) -> Result<String, String> {
        self.run(folder, None, input, "git", args)
    }

    fn run(
        &self,
        folder: &Path,
        index: Option<&Path>,
        input: &[u8],
        program: &str,
        args: &[&str],
    ) -> Result<String, String> {
        let run = || -> io::Result<_> {
            let mut command = Guard::new(&self.home, &self.own, &self.other)?.command(program)?;
            self.own.apply_env(&mut command);
            configure_git(&mut command, &[&self.own.root, &self.own.copies]);
            if let Some(index) = index {
                command.env("GIT_INDEX_FILE", index);
            }
            let mut child = command
                .args(args)
                .current_dir(folder)
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .spawn()?;
            // `git add` reads all of it before it writes anything. For others, see `git_with`.
            let sent = child.stdin.take().expect("stdin is piped").write_all(input);
            let output = child.wait_with_output()?;
            if output.status.success() {
                sent?;
            }
            Ok(output)
        };
        let output = run().map_err(|err| format!("git을 실행하지 못했습니다: {err}"))?;
        if !output.status.success() {
            let reason = String::from_utf8_lossy(&output.stderr);
            return Err(format!("git {}: {}", args[0], reason.trim()));
        }
        Ok(String::from_utf8_lossy(&output.stdout).into_owned())
    }
}

/// Settings given this way win over the project's own.
fn configure_git(command: &mut Command, roots: &[&Path]) {
    let settings = [
        ("core.fsmonitor", "false"),
        ("core.hooksPath", "/dev/null"),
        ("core.quotePath", "false"),
        // Larger files count as binary, which keeps a diff's size within reason.
        ("core.bigFileThreshold", "5m"),
    ];
    for (at, (name, value)) in settings.iter().enumerate() {
        command
            .env(format!("GIT_CONFIG_KEY_{at}"), name)
            .env(format!("GIT_CONFIG_VALUE_{at}"), value);
    }
    let ceilings = roots
        .iter()
        .map(|root| root.canonicalize().unwrap_or_else(|_| root.to_path_buf()));
    let ceilings = std::env::join_paths(ceilings).unwrap_or_default();
    command
        .env("GIT_CONFIG_COUNT", settings.len().to_string())
        .env("GIT_CEILING_DIRECTORIES", ceilings)
        .env("GIT_LITERAL_PATHSPECS", "1")
        // Do not take the lock that an agent's own git may need right now.
        .env("GIT_OPTIONAL_LOCKS", "0")
        .env("LC_ALL", "C");
    for name in ["GIT_DIR", "GIT_WORK_TREE", "GIT_INDEX_FILE"] {
        command.env_remove(name);
    }
}

impl<'a> Snapshot<'a> {
    fn take(projects: &'a Projects, top: PathBuf) -> Result<Self, String> {
        let index = TempDir::new().map_err(|err| format!("임시 폴더 준비 실패: {err}"))?;
        // Copied inside the guard: the project decides where its index is.
        let copy = "f=$(git rev-parse --git-path index) || exit; \
                    if [ -f \"$f\" ]; then cp \"$f\" \"$1\"; fi";
        let file = index.0.join("index");
        projects.run(
            &top,
            None,
            b"",
            "sh",
            &["-c", copy, "sh", &file.to_string_lossy()],
        )?;
        let list = projects.git(&top, &["ls-files", "--others", "--exclude-standard", "-z"])?;
        // A name that ends in a slash is another project inside this one.
        let mut untracked: Vec<_> = list
            .split_terminator('\0')
            .filter(|path| !path.ends_with('/'))
            .collect();
        let truncated = untracked.len() > MAX_UNTRACKED;
        untracked.truncate(MAX_UNTRACKED);
        let snapshot = Self {
            projects,
            top,
            index,
            truncated,
        };
        if !untracked.is_empty() {
            snapshot.run(
                untracked.join("\0").as_bytes(),
                &[
                    "add",
                    "--intent-to-add",
                    // A file may vanish in between.
                    "--ignore-errors",
                    "--pathspec-from-file=-",
                    "--pathspec-file-nul",
                ],
            )?;
        }
        Ok(snapshot)
    }

    fn git(&self, args: &[&str]) -> Result<String, String> {
        self.run(b"", args)
    }

    fn run(&self, input: &[u8], args: &[&str]) -> Result<String, String> {
        let index = self.index.0.join("index");
        self.projects
            .run(&self.top, Some(&index), input, "git", args)
    }
}

pub(crate) struct TempDir(pub(crate) PathBuf);

impl TempDir {
    pub(crate) fn new() -> io::Result<Self> {
        static COUNT: AtomicU32 = AtomicU32::new(0);
        let count = COUNT.fetch_add(1, Ordering::Relaxed);
        let name = format!("deskweave-changes-{}-{count}", std::process::id());
        let path = std::env::temp_dir().join(name);
        // Left over from a process with the same number.
        let _ = fs::remove_dir_all(&path);
        fs::DirBuilder::new().mode(0o700).create(&path)?;
        Ok(Self(path))
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// Reads `git diff --raw --numstat -z`: first one record per file with its status, then one per file
/// with its line counts.
fn parse_files(output: &str) -> Vec<FileChange> {
    let mut parts = output.split_terminator('\0');
    let mut files: Vec<FileChange> = Vec::new();
    let mut counts = HashMap::new();
    while let Some(part) = parts.next() {
        if let Some(record) = part.strip_prefix(':') {
            let status = record
                .rsplit(' ')
                .next()
                .and_then(|word| word.chars().next());
            let (Some(status), Some(path)) = (status, parts.next()) else {
                break;
            };
            let renamed = if status == 'R' { parts.next() } else { None };
            // A file in a merge conflict comes twice.
            if files.last().is_some_and(|last| last.path == path) {
                continue;
            }
            files.push(FileChange {
                path: renamed.unwrap_or(path).to_string(),
                old_path: renamed.map(|_| path.to_string()),
                status,
                lines: None,
            });
        } else {
            let mut fields = part.splitn(3, '\t');
            let (Some(added), Some(removed), Some(path)) =
                (fields.next(), fields.next(), fields.next())
            else {
                continue;
            };
            // For a renamed file the old and the new path follow on their own.
            let path = if path.is_empty() {
                parts.nth(1).unwrap_or_default()
            } else {
                path
            };
            if let (Ok(added), Ok(removed)) = (added.parse(), removed.parse()) {
                counts.insert(path, Lines { added, removed });
            }
        }
    }
    for file in &mut files {
        file.lines = counts.get(file.path.as_str()).copied();
    }
    files
}

impl Patch {
    pub(crate) fn shortened(patch: &str) -> Self {
        let mut truncated = false;
        let mut text = String::new();
        // Only at line feeds, as git counts lines.
        for (at, line) in patch.split_terminator('\n').enumerate() {
            if at == MAX_LINES {
                truncated = true;
                break;
            }
            match line.char_indices().nth(MAX_LINE_CHARS) {
                Some((end, _)) => {
                    truncated = true;
                    text.push_str(&line[..end]);
                    text.push('…');
                }
                None => text.push_str(line),
            }
            text.push('\n');
        }
        Self { text, truncated }
    }
}

fn projects_of(window: &WebviewWindow) -> Result<Projects, String> {
    let space = Space::from_label(window.label()).ok_or("알 수 없는 창입니다.")?;
    let home = window.path().home_dir().map_err(|err| err.to_string())?;
    Ok(Projects::new(&home, space))
}

#[tauri::command(async)]
pub fn list_projects(window: WebviewWindow) -> Result<Vec<PathBuf>, String> {
    Ok(projects_of(&window)?.list())
}

#[tauri::command(async)]
pub fn project_changes(
    window: WebviewWindow,
    folder: PathBuf,
    since: Option<Since>,
    node: Option<String>,
) -> Result<Changes, String> {
    let projects = projects_of(&window)?;
    match node {
        Some(node) => projects.changes_with_node(&folder, since, &node),
        None => projects.changes(&folder, since),
    }
}

#[tauri::command(async)]
pub fn file_patch(
    window: WebviewWindow,
    folder: PathBuf,
    since: Since,
    path: String,
    old_path: Option<String>,
    node: Option<String>,
) -> Result<Patch, String> {
    let projects = projects_of(&window)?;
    let old_path = old_path.as_deref();
    match node {
        Some(node) if since == Since::Node => projects.node_patch(&folder, &node, &path, old_path),
        _ => projects.patch(&folder, since, &path, old_path),
    }
}
