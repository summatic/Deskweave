//! The profiles of a space and the pane layout of each, saved as `layout.json` in its folder.

use std::fs;
use std::io;
use std::path::Path;

use serde::{Deserialize, Serialize};
use serde_json::Value;

const FILE: &str = "layout.json";

#[derive(Debug, Deserialize, PartialEq, Serialize)]
pub struct Layout {
    pub active: String,
    pub profiles: Vec<Profile>,
}

#[derive(Debug, Deserialize, PartialEq, Serialize)]
pub struct Profile {
    pub id: String,
    pub name: String,
    /// dockview's own format. `null` until the profile is first shown.
    pub panes: Value,
}

/// Returns `None` before the first save. A file that cannot be read is renamed, not overwritten.
pub fn load(root: &Path) -> Result<Option<Layout>, String> {
    let path = root.join(FILE);
    let bytes = match fs::read(&path) {
        Ok(bytes) => bytes,
        Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(err) => return Err(format!("{}: {err}", path.display())),
    };
    serde_json::from_slice(&bytes).map(Some).map_err(|err| {
        let broken = root.join("layout.broken.json");
        let kept = match fs::rename(&path, &broken) {
            Ok(()) => broken,
            Err(_) => path,
        };
        format!(
            "저장된 배치를 읽지 못해 기본 배치로 엽니다({err}). 이전 파일: {}",
            kept.display()
        )
    })
}

/// Writes a new file and renames it, so that a crash cannot leave half a layout.
pub fn save(root: &Path, layout: &Layout) -> Result<(), String> {
    let write = || {
        fs::create_dir_all(root)?;
        let next = root.join("layout.next.json");
        fs::write(&next, serde_json::to_vec_pretty(layout)?)?;
        fs::rename(next, root.join(FILE))
    };
    write().map_err(|err: io::Error| format!("배치 저장 실패: {err}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_layout_comes_back_and_a_broken_one_is_kept_aside() {
        let root = std::env::temp_dir().join(format!("dw-layout-{}", std::process::id()));
        assert_eq!(load(&root).unwrap(), None);
        let layout = Layout {
            active: "a".into(),
            profiles: vec![Profile {
                id: "a".into(),
                name: "앱".into(),
                panes: json!({"grid": {}}),
            }],
        };
        save(&root, &layout).unwrap();
        assert_eq!(load(&root).unwrap(), Some(layout));

        fs::write(root.join(FILE), "{").unwrap();
        assert!(load(&root).is_err());
        assert_eq!(load(&root).unwrap(), None);
        assert_eq!(
            fs::read_to_string(root.join("layout.broken.json")).unwrap(),
            "{"
        );
        fs::remove_dir_all(&root).unwrap();
    }
}
