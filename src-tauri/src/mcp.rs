//! The MCP servers that a bot can use, out of those that the space's Claude Code has.
//!
//! Evoroute gets the path of Claude Code's own file and the names in it, never its content, which
//! may hold tokens. Servers that the bot was not given are not started.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::thread;
use std::time::Duration;

use serde_json::{json, Value};
use tauri::WebviewWindow;

use crate::core::workflow::{Bot, McpServer};
use crate::space::{read_own_file, replace_file, SpaceDirs};
use crate::workflows::workflows_for;

/// Where `claude mcp add --scope user` writes in this space's terminals.
fn config(dirs: &SpaceDirs) -> PathBuf {
    dirs.claude.join(".claude.json")
}

pub fn servers(dirs: &SpaceDirs) -> Vec<String> {
    let text = fs::read(config(dirs)).unwrap_or_default();
    let config: Value = serde_json::from_slice(&text).unwrap_or_default();
    let servers = config["mcpServers"].as_object().into_iter().flatten();
    // A bot can only be given names that stand unchanged in the names of the tools.
    servers
        .map(|(name, _)| name.clone())
        .filter(|name| McpServer::is_name(name))
        .collect()
}

/// Puts a server of the app's own in the file, or takes it out.
pub(crate) fn set(dirs: &SpaceDirs, name: &str, server: Option<Value>) -> Result<(), String> {
    let path = config(dirs);
    let failed = |err: &dyn std::fmt::Display| format!("{}: {err}", path.display());
    let _lock = Lock::of(&path);
    let mut config: Value = match read_own_file(&path) {
        Ok(text) => serde_json::from_slice(&text).map_err(|err| failed(&err))?,
        Err(err) if err.kind() == io::ErrorKind::NotFound => json!({}),
        Err(err) => return Err(failed(&err)),
    };
    let Some(root) = config.as_object_mut() else {
        return Err(failed(&"not an object"));
    };
    let servers = root.entry("mcpServers").or_insert_with(|| json!({}));
    let Some(servers) = servers.as_object_mut() else {
        return Err(failed(&"mcpServers is not an object"));
    };
    if servers.get(name) == server.as_ref() {
        return Ok(());
    }
    match server {
        Some(server) => servers.insert(name.to_string(), server),
        None => servers.remove(name),
    };
    let text = serde_json::to_vec_pretty(&config).map_err(|err| failed(&err))?;
    fs::create_dir_all(&dirs.claude)
        .and_then(|()| replace_file(&path, &text))
        .map_err(|err| failed(&err))
}

/// Claude Code changes the same file, and makes this folder while it does.
struct Lock(Option<PathBuf>);

impl Lock {
    /// Goes on without it after a while, because a program that crashed leaves it behind.
    fn of(path: &Path) -> Self {
        let mut lock = path.as_os_str().to_owned();
        lock.push(".lock");
        let lock = PathBuf::from(lock);
        for _ in 0..20 {
            match fs::create_dir(&lock) {
                Ok(()) => return Self(Some(lock)),
                Err(err) if err.kind() == io::ErrorKind::AlreadyExists => {
                    thread::sleep(Duration::from_millis(100));
                }
                Err(_) => break,
            }
        }
        Self(None)
    }
}

impl Drop for Lock {
    fn drop(&mut self) {
        if let Some(lock) = &self.0 {
            let _ = fs::remove_dir(lock);
        }
    }
}

/// Lets Claude Code use the bot's servers. Fails if one was taken away.
pub(crate) fn open(bot: &Bot, dirs: &SpaceDirs, guard: Option<Value>) -> Result<Value, String> {
    let there = servers(dirs);
    if let Some(gone) = bot.mcp.iter().find(|it| !there.contains(&it.name)) {
        return Err(format!("MCP 서버 ‘{}’를 찾지 못했습니다.", gone.name));
    }
    let mut guard = guard.unwrap_or_else(|| json!({ "deny_tools": [], "hooks": [] }));
    guard["mcp"] = json!({ "config": config(dirs), "servers": bot.mcp });
    Ok(guard)
}

#[tauri::command(async)]
pub fn bot_servers(window: WebviewWindow) -> Result<Vec<String>, String> {
    Ok(servers(workflows_for(&window)?.dirs()))
}
