//! What the user tells the agents of a window's terminals: the file that each agent reads its
//! user-wide instructions from. Agents can change their own file too.

use std::fs;
use std::io;
use std::path::PathBuf;

use tauri::{Manager, WebviewWindow};

use crate::core::agent::Agent;
use crate::space::{read_own_file, replace_file, Space, SpaceDirs};

const MOST_BYTES: usize = 40_000;

fn file(dirs: &SpaceDirs, agent: Agent) -> Result<PathBuf, String> {
    match agent {
        Agent::Claude => Ok(dirs.claude.join("CLAUDE.md")),
        Agent::Codex => Ok(dirs.codex.join("AGENTS.md")),
        Agent::Auto | Agent::Agy => Err("지침을 따로 둘 수 없는 에이전트입니다.".into()),
    }
}

pub fn read(dirs: &SpaceDirs, agent: Agent) -> Result<String, String> {
    match read_own_file(&file(dirs, agent)?) {
        Ok(bytes) => Ok(String::from_utf8_lossy(&bytes).into_owned()),
        Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(String::new()),
        Err(err) => Err(format!("지침을 읽지 못했습니다: {err}")),
    }
}

/// `before` is what the user started from, so that a change made meanwhile is not lost.
pub fn save(dirs: &SpaceDirs, agent: Agent, before: &str, text: &str) -> Result<(), String> {
    let file = file(dirs, agent)?;
    if text.len() > MOST_BYTES {
        return Err("지침이 너무 깁니다. 줄여 주세요.".into());
    }
    if read(dirs, agent)? != before {
        return Err("그동안 파일이 바뀌었습니다. 환경설정을 다시 열어 확인해 주세요.".into());
    }
    fs::create_dir_all(file.parent().expect("the file is in a folder"))
        .and_then(|()| replace_file(&file, text.as_bytes()))
        .map_err(|err| format!("지침을 저장하지 못했습니다: {err}"))
}

fn dirs_of(window: &WebviewWindow) -> Result<SpaceDirs, String> {
    let space = Space::from_label(window.label()).ok_or("알 수 없는 창입니다.")?;
    let home = window.path().home_dir().map_err(|err| err.to_string())?;
    Ok(SpaceDirs::new(&home, space))
}

#[tauri::command(async)]
pub fn instructions(window: WebviewWindow, agent: Agent) -> Result<String, String> {
    read(&dirs_of(&window)?, agent)
}

#[tauri::command(async)]
pub fn save_instructions(
    window: WebviewWindow,
    agent: Agent,
    before: String,
    text: String,
) -> Result<(), String> {
    save(&dirs_of(&window)?, agent, &before, &text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_change_made_meanwhile_is_not_lost() {
        let home = std::env::temp_dir().join(format!("dw-instructions-{}", std::process::id()));
        let [own, other] = Space::ALL.map(|space| SpaceDirs::new(&home, space));
        own.prepare(&other).unwrap();
        let first = read(&own, Agent::Claude).unwrap();
        assert!(first.contains("DESKWEAVE_ARTIFACTS"));
        save(&own, Agent::Claude, &first, "짧게 답합니다.").unwrap();
        assert_eq!(read(&own, Agent::Claude).unwrap(), "짧게 답합니다.");
        // The app writes its own text only once, so what the user wrote stays.
        own.prepare(&other).unwrap();
        assert_eq!(read(&own, Agent::Claude).unwrap(), "짧게 답합니다.");
        assert!(save(&own, Agent::Claude, &first, "다른 말").is_err());
        assert!(read(&own, Agent::Codex).unwrap().contains("DESKWEAVE"));
        assert!(read(&own, Agent::Agy).is_err());
        fs::remove_dir_all(&home).unwrap();
    }
}
