//! How much room a window takes on the disk, and how to get some of it back.

use std::fs;
use std::io;
use std::os::unix::fs::MetadataExt;
use std::path::Path;

use serde::Serialize;
use tauri::{Manager, WebviewWindow};

use crate::space::{Space, SpaceDirs};

/// In bytes.
#[derive(Debug, PartialEq, Serialize)]
pub struct Storage {
    cache: u64,
    artifacts: u64,
    brain: u64,
    records: u64,
    /// Evoroute's logs and the copies that delegated agents worked in.
    engine: u64,
}

pub fn storage(dirs: &SpaceDirs) -> Storage {
    Storage {
        cache: size(&dirs.root.join("cache")),
        artifacts: size(&dirs.artifacts),
        brain: size(&dirs.brain),
        records: size(&dirs.records),
        engine: size(&dirs.engine),
    }
}

/// What it takes on the disk. Follows no links, and leaves out what goes away while it counts.
fn size(path: &Path) -> u64 {
    let Ok(found) = fs::symlink_metadata(path) else {
        return 0;
    };
    let inside = match found.is_dir().then(|| fs::read_dir(path)) {
        Some(Ok(entries)) => entries.flatten().map(|it| size(&it.path())).sum(),
        _ => 0,
    };
    found.blocks() * 512 + inside
}

/// Deletes what tools download or build again by themselves. Cargo keeps logins, settings and
/// installed programs in the same folder as its downloads, and those stay.
pub fn clear_cache(dirs: &SpaceDirs) -> io::Result<()> {
    let cache = dirs.root.join("cache");
    if !cache.exists() {
        return Ok(());
    }
    // Agents can write here. A link in the place of the folder would lead out of the space.
    let is_own = |path: &Path| Ok::<_, io::Error>(path.canonicalize()? == *path);
    let cache = dirs.root.canonicalize()?.join("cache");
    if !is_own(&cache)? {
        return Err(io::Error::other("캐시 폴더가 다른 곳을 가리킵니다."));
    }
    let cargo = cache.join("cargo");
    let mut doomed = vec![];
    for entry in fs::read_dir(&cache)? {
        doomed.push(entry?.path());
    }
    doomed.retain(|path| *path != cargo);
    if cargo.exists() && is_own(&cargo)? {
        doomed.extend(["registry", "git"].map(|name| cargo.join(name)));
    }
    let mut failed = None;
    for path in doomed {
        // Neither of these follows a link.
        let done = match fs::symlink_metadata(&path) {
            Ok(found) if found.is_dir() => fs::remove_dir_all(&path),
            Ok(_) => fs::remove_file(&path),
            Err(_) => continue,
        };
        failed = failed.or(done.err());
    }
    failed.map_or(Ok(()), Err)
}

fn dirs_of(window: &WebviewWindow) -> Result<SpaceDirs, String> {
    let space = Space::from_label(window.label()).ok_or("알 수 없는 창입니다.")?;
    let home = window.path().home_dir().map_err(|err| err.to_string())?;
    Ok(SpaceDirs::new(&home, space))
}

#[tauri::command(async)]
pub fn storage_use(window: WebviewWindow) -> Result<Storage, String> {
    Ok(storage(&dirs_of(&window)?))
}

#[tauri::command(async)]
pub fn storage_clear_cache(window: WebviewWindow) -> Result<Storage, String> {
    let dirs = dirs_of(&window)?;
    clear_cache(&dirs).map_err(|err| format!("캐시를 모두 비우지 못했습니다: {err}"))?;
    Ok(storage(&dirs))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;

    #[test]
    fn clearing_the_cache_keeps_logins_and_whatever_links_lead_to() {
        let home = std::env::temp_dir().join(format!("dw-storage-{}", std::process::id()));
        let [own, other] = Space::ALL.map(|space| SpaceDirs::new(&home, space));
        own.prepare(&other).unwrap();
        let write = |path: &str| {
            let path = own.root.join(path);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, vec![1; 100_000]).unwrap();
        };
        for path in [
            "cache/npm/a/b",
            "cache/cargo/registry/c",
            "cache/cargo/credentials.toml",
            "cache/file",
            "kept/d",
        ] {
            write(path);
        }
        symlink(own.root.join("kept"), own.root.join("cache/link")).unwrap();
        let before = storage(&own).cache;
        assert!((400_000..800_000).contains(&before), "{before}");

        clear_cache(&own).unwrap();
        let left: Vec<_> = fs::read_dir(own.root.join("cache"))
            .unwrap()
            .map(|entry| entry.unwrap().file_name())
            .collect();
        assert_eq!(left, ["cargo"]);
        assert!(own.root.join("cache/cargo/credentials.toml").exists());
        assert!(!own.root.join("cache/cargo/registry").exists());
        assert!(own.root.join("kept/d").exists());

        fs::remove_dir_all(own.root.join("cache")).unwrap();
        symlink(own.root.join("kept"), own.root.join("cache")).unwrap();
        assert!(clear_cache(&own).is_err());
        assert!(own.root.join("kept/d").exists());
        fs::remove_dir_all(&home).unwrap();
    }
}
