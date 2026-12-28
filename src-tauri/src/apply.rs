//! Puts the changes that the user approved into the original project. The work was done in a copy,
//! so this compares every file with what the work started from, and changes nothing if one differs.

use std::collections::HashMap;
use std::fs;
use std::io;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::PermissionsExt;
use std::path::{Component, Path};

use crate::changes::{Changed, Patch, Projects, TempDir, DIFF};
use crate::core::talk::shortened;

const MOST_CHARS: usize = 40_000;
const LINK: &str = "120000";
const SUBMODULE: &str = "160000";
/// Few enough that the answers fit into a pipe while the names are still being sent.
const HASHED_TOGETHER: usize = 500;

/// Work in a copy, fixed by its commits, so that what is applied is what the user saw.
#[derive(Clone, Copy, Debug)]
pub struct Work<'a> {
    pub copy: &'a Path,
    pub base: &'a str,
    pub commit: &'a str,
}

#[derive(Debug, PartialEq)]
pub enum Applied {
    Done,
    /// These files are no longer as the work found them. Nothing was changed.
    Conflict(Vec<String>),
}

/// What Git knows of a file: its mode and the hash of its content. None if there is no file.
pub(crate) type File = Option<(String, String)>;

pub(crate) struct Entry {
    pub(crate) path: String,
    old: File,
    pub(crate) new: File,
}

impl Projects {
    pub fn head(&self, folder: &Path) -> Result<String, String> {
        let head = self.git(folder, &["rev-parse", "--verify", "HEAD^{commit}"])?;
        Ok(head.trim().to_string())
    }

    pub fn work_files(&self, work: Work) -> Result<Changed, String> {
        let kept = self.kept_links(work)?;
        let mut args = DIFF.to_vec();
        args.extend(["--raw", "--numstat", "-z", work.base, work.commit, "--"]);
        let mut changed = Changed::parse(&self.git(work.copy, &args)?);
        changed.files.retain(|file| !kept.contains(&file.path));
        Ok(changed)
    }

    pub fn work_patch(&self, work: Work, path: &str, old: Option<&str>) -> Result<Patch, String> {
        let mut args = DIFF.to_vec();
        args.extend(["--patch", "--unified=3", work.base, work.commit, "--"]);
        args.extend(old);
        args.push(path);
        Ok(Patch::shortened(&self.git(work.copy, &args)?))
    }

    /// All changes as one text, for an agent.
    pub fn work_text(&self, work: Work) -> Result<String, String> {
        let mut args = DIFF.to_vec();
        args.extend([work.base, work.commit, "--"]);
        Ok(shortened(&self.git(work.copy, &args)?, MOST_CHARS))
    }

    /// Doing it again after a crash is safe: a file that already is as it should be stays.
    pub fn apply(&self, work: Work, project: &Path) -> Result<Applied, String> {
        let mut entries = self.wanted(work)?;
        let submodule = |file: &File| file.as_ref().is_some_and(|(mode, _)| mode == SUBMODULE);
        if entries
            .iter()
            .any(|it| submodule(&it.old) || submodule(&it.new))
        {
            return Err("서브모듈을 바꾼 작업은 원본에 적용할 수 없습니다.".into());
        }
        let now = self.files(project, &entries)?;
        entries.retain(|entry| now.get(&entry.path) != Some(&entry.new));
        let conflicts: Vec<String> = entries
            .iter()
            .filter(|entry| now.get(&entry.path) != Some(&entry.old))
            .map(|entry| entry.path.clone())
            .collect();
        if !conflicts.is_empty() {
            return Ok(Applied::Conflict(conflicts));
        }
        if entries.is_empty() {
            return Ok(Applied::Done);
        }

        // As a file and not as text, because a text file need not be UTF-8.
        let temp = TempDir::new().map_err(|err| format!("임시 폴더 준비 실패: {err}"))?;
        let patch = temp.0.join("patch").to_string_lossy().into_owned();
        let output = format!("--output={patch}");
        let mut args = vec![
            "diff",
            "--no-color",
            "--no-ext-diff",
            "--no-textconv",
            "--no-renames",
            "--binary",
            "--full-index",
            "--src-prefix=a/",
            "--dst-prefix=b/",
            &output,
            work.base,
            work.commit,
            "--",
        ];
        args.extend(entries.iter().map(|entry| entry.path.as_str()));
        self.git(work.copy, &args)?;
        // Git checks all files before it changes the first one, and refuses paths through links.
        self.git(project, &["apply", "--whitespace=nowarn", &patch])
            .map_err(|err| format!("원본에 적용하지 못했습니다. {err}"))?;

        let now = self.files(project, &entries)?;
        let wrong: Vec<&str> = entries
            .iter()
            .filter(|entry| now.get(&entry.path) != Some(&entry.new))
            .map(|entry| entry.path.as_str())
            .collect();
        if wrong.is_empty() {
            return Ok(Applied::Done);
        }
        Err(format!(
            "적용했지만 결과가 복사본과 다른 파일이 있습니다: {}",
            wrong.join(", ")
        ))
    }

    /// What the work changes in the original.
    pub(crate) fn wanted(&self, work: Work) -> Result<Vec<Entry>, String> {
        let kept = self.kept_links(work)?;
        let mut entries = self.entries(work)?;
        entries.retain(|entry| !kept.contains(&entry.path));
        Ok(entries)
    }

    fn entries(&self, work: Work) -> Result<Vec<Entry>, String> {
        let args = [
            "diff-tree",
            "-r",
            "-z",
            "--no-renames",
            "--full-index",
            work.base,
            work.commit,
        ];
        let output = self.git(work.copy, &args)?;
        let mut parts = output.split_terminator('\0');
        let mut entries = Vec::new();
        // ":<old mode> <new mode> <old hash> <new hash> <status>", then the path.
        while let (Some(record), Some(path)) = (parts.next(), parts.next()) {
            let fields: Vec<&str> = record.trim_start_matches(':').split(' ').collect();
            let [old_mode, new_mode, old, new, _] = fields[..] else {
                return Err("git의 답을 읽지 못했습니다.".into());
            };
            let file = |mode: &str, hash: &str| {
                (mode != "000000").then(|| (mode.to_string(), hash.to_string()))
            };
            entries.push(Entry {
                path: path.to_string(),
                old: file(old_mode, old),
                new: file(new_mode, new),
            });
        }
        Ok(entries)
    }

    /// Evoroute takes links that lead out of the project out of its copies. That is not a part of
    /// the work, so the original keeps them.
    fn kept_links(&self, work: Work) -> Result<Vec<String>, String> {
        let mut kept = Vec::new();
        for entry in self.entries(work)? {
            if let (Some((mode, hash)), None) = (&entry.old, &entry.new) {
                if mode == LINK && leads_out(&entry.path, &self.blob(work.copy, hash)?) {
                    kept.push(entry.path);
                }
            }
        }
        Ok(kept)
    }

    fn blob(&self, folder: &Path, hash: &str) -> Result<String, String> {
        self.git(folder, &["cat-file", "blob", hash])
    }

    /// The files of `entries` as they are in the project now.
    pub(crate) fn files(
        &self,
        project: &Path,
        entries: &[Entry],
    ) -> Result<HashMap<String, File>, String> {
        let mut found = HashMap::new();
        let mut regular = Vec::new();
        for Entry { path, .. } in entries {
            let failed = |err: io::Error| format!("{path}: {err}");
            // The names go to git one per line.
            if path.contains('\n') {
                return Err(format!(
                    "이름에 줄바꿈이 있는 파일은 적용할 수 없습니다: {path:?}"
                ));
            }
            let file = project.join(path);
            let state = match fs::symlink_metadata(&file) {
                Ok(state) => state,
                Err(err) => match err.kind() {
                    io::ErrorKind::NotFound | io::ErrorKind::NotADirectory => {
                        found.insert(path.clone(), None);
                        continue;
                    }
                    _ => return Err(failed(err)),
                },
            };
            if state.is_symlink() {
                let target = fs::read_link(&file).map_err(failed)?;
                let args = ["hash-object", "--no-filters", "--stdin"];
                let hash = self.git_with(project, target.as_os_str().as_bytes(), &args)?;
                found.insert(path.clone(), Some((LINK.into(), hash.trim().into())));
            } else if state.is_file() {
                let runs = state.permissions().mode() & 0o100 != 0;
                regular.push((path, if runs { "100755" } else { "100644" }));
            } else {
                // A folder where the work has a file is never what the work found.
                found.insert(path.clone(), Some(("folder".into(), String::new())));
            }
        }
        for some in regular.chunks(HASHED_TOGETHER) {
            // Absolute, because a name that starts with a quote is read as a quoted one.
            let names: String = some
                .iter()
                .map(|(path, _)| format!("{}\n", project.join(path).display()))
                .collect();
            let args = ["hash-object", "--no-filters", "--stdin-paths"];
            let hashes = self.git_with(project, names.as_bytes(), &args)?;
            let hashes: Vec<&str> = hashes.lines().collect();
            if hashes.len() != some.len() {
                return Err("git의 답을 읽지 못했습니다.".into());
            }
            for ((path, mode), hash) in some.iter().zip(hashes) {
                found.insert(path.to_string(), Some((mode.to_string(), hash.into())));
            }
        }
        Ok(found)
    }
}

/// Whether a link at `path` in a project points to something outside of it.
fn leads_out(path: &str, target: &str) -> bool {
    let mut depth = Path::new(path).components().count() as i64 - 1;
    for part in Path::new(target).components() {
        match part {
            Component::RootDir | Component::Prefix(_) => return true,
            Component::ParentDir => depth -= 1,
            Component::Normal(_) => depth += 1,
            Component::CurDir => {}
        }
        if depth < 0 {
            return true;
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_link_out_of_the_project_is_known() {
        for (path, target, out) in [
            ("a", "b", false),
            ("d/a", "../b", false),
            ("a", "../b", true),
            ("d/a", "../../b/c", true),
            ("a", "/etc", true),
        ] {
            assert_eq!(leads_out(path, target), out, "{path} -> {target}");
        }
    }
}
