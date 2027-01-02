//! Files that the user puts into the conversation. The app keeps a copy of each, because the original
//! can change or go away, and the agents cannot reach every folder where it may be. No agent can
//! change a copy, and those of the other window cannot read it.

use std::fs::{self, DirBuilder, File};
use std::io::{self, Write};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::process::Command;

use serde::Deserialize;
use tauri::ipc::{InvokeBody, Request};
use tauri::WebviewWindow;

use crate::core::talk::Attached;
use crate::core::workflow::checked;
use crate::desk::new_id;
use crate::dirs_of;
use crate::documents::MAX_FILE_BYTES;
use crate::space::SpaceDirs;

const MOST_FILES: usize = 10;
/// In the name of a copy. The disk allows 255 bytes, and a Korean letter takes three.
const MOST_NAME: usize = 60;
const MOST_ENDING: usize = 10;

/// A file as the page names it when it sends what it kept before.
#[derive(Debug, Deserialize)]
pub struct Sent {
    pub id: String,
    pub name: String,
}

/// Returns the ID of the copy.
pub fn keep(dirs: &SpaceDirs, name: &str, content: &[u8]) -> Result<String, String> {
    if content.len() as u64 > MAX_FILE_BYTES {
        let most = MAX_FILE_BYTES / 1024 / 1024;
        return Err(format!("{name}: {most}MB까지 붙일 수 있습니다."));
    }
    let id = new_id('f')?;
    let folder = dirs.attachments.join(&id);
    let write = || -> io::Result<()> {
        DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(&folder)?;
        let mut file = File::options()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(folder.join(safe(name)))?;
        file.write_all(content)
    };
    if let Err(err) = write() {
        // Half a file must not stay.
        let _ = fs::remove_dir_all(&folder);
        return Err(format!("{name}: 파일을 저장하지 못했습니다: {err}"));
    }
    Ok(id)
}

pub fn find(dirs: &SpaceDirs, sent: Vec<Sent>) -> Result<Vec<Attached>, String> {
    if sent.len() > MOST_FILES {
        return Err(format!(
            "파일은 한 번에 {MOST_FILES}개까지 붙일 수 있습니다."
        ));
    }
    sent.into_iter()
        .map(|Sent { id, name }| {
            let path = copy(dirs, &id)?;
            Ok(Attached { name, path })
        })
        .collect()
}

/// The one file in the folder of an ID.
fn copy(dirs: &SpaceDirs, id: &str) -> Result<PathBuf, String> {
    let mut files = fs::read_dir(dirs.attachments.join(checked(id)?))
        .into_iter()
        .flatten();
    match files.next() {
        Some(Ok(file)) => Ok(file.path()),
        _ => Err("붙인 파일을 찾지 못했습니다. 다시 붙여 주세요.".into()),
    }
}

/// The name without what means something to a shell, a web address or an option of a command.
fn safe(name: &str) -> String {
    let plain = |c: char| match c {
        c if c.is_alphanumeric() || "._-".contains(c) => c,
        _ => '_',
    };
    let name: String = name.chars().map(plain).collect();
    let name = name.trim_start_matches(['.', '-']);
    let path = Path::new(name);
    let part = |part: Option<&std::ffi::OsStr>, most| -> String {
        let part = part.and_then(|part| part.to_str()).unwrap_or_default();
        part.chars().take(most).collect()
    };
    let stem = part(path.file_stem(), MOST_NAME);
    let ending = part(path.extension(), MOST_ENDING);
    match (stem.is_empty(), ending.is_empty()) {
        (true, _) => "file".into(),
        (_, true) => stem,
        _ => format!("{stem}.{ending}"),
    }
}

/// The body is the file, and the header `name` is its name, percent-encoded.
#[tauri::command(async)]
pub fn chat_attach(window: WebviewWindow, request: Request<'_>) -> Result<String, String> {
    let InvokeBody::Raw(content) = request.body() else {
        return Err("파일의 내용을 받지 못했습니다.".into());
    };
    let name = request.headers().get("name");
    let name = name.and_then(|name| name.to_str().ok()).unwrap_or_default();
    let name = percent_encoding::percent_decode_str(name).decode_utf8_lossy();
    keep(&dirs_of(&window)?, &name, content)
}

/// Only shows where it is. Opening it could start a program.
#[tauri::command(async)]
pub fn chat_show_file(window: WebviewWindow, id: String) -> Result<(), String> {
    let path = copy(&dirs_of(&window)?, &id)?;
    let done = Command::new("/usr/bin/open").arg("-R").arg(path).status();
    match done {
        Ok(status) if status.success() => Ok(()),
        _ => Err("Finder에서 열지 못했습니다.".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::space::Space;

    #[test]
    fn a_name_is_safe_and_still_tells_what_it_is() {
        for (name, kept) in [
            ("화면 1,2 (최종).PNG", "화면_1_2__최종_.PNG"),
            ("../../.zshrc", "_.._.zshrc"),
            ("-rf", "rf"),
            ("...", "file"),
            ("", "file"),
            ("a$(b)'\"%.txt", "a__b____.txt"),
        ] {
            assert_eq!(safe(name), kept, "{name}");
        }
        assert!(safe(&"가".repeat(300)).len() < 255);
    }

    #[test]
    fn a_copy_is_found_by_its_id_only() {
        let home = std::env::temp_dir().join(format!("dw-attach-{}", std::process::id()));
        let dirs = SpaceDirs::new(&home, Space::Personal);
        let other = SpaceDirs::new(&home, Space::Work);
        let id = keep(&dirs, "메모 1.txt", b"hi").unwrap();
        let sent = |id: &str| {
            vec![Sent {
                id: id.into(),
                name: "메모 1.txt".into(),
            }]
        };
        let found = find(&dirs, sent(&id)).unwrap();
        assert_eq!(found[0].name, "메모 1.txt");
        assert_eq!(fs::read(&found[0].path).unwrap(), b"hi");
        assert!(found[0].path.ends_with(format!("{id}/메모_1.txt")));
        assert!(find(&other, sent(&id)).is_err());
        assert!(find(&dirs, sent("../personal")).is_err());
        let large = vec![0; MAX_FILE_BYTES as usize + 1];
        assert!(keep(&dirs, "b", &large).is_err());
        fs::remove_dir_all(&home).unwrap();
    }
}
