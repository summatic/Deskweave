//! The MCP servers that a bot can use, out of those that the space's Claude Code has.
//!
//! Evoroute gets the path of Claude Code's own file and the names in it, never its content, which
//! may hold tokens. Servers that the bot was not given are not started.

use std::fs;
use std::path::PathBuf;

use serde_json::{json, Value};
use tauri::WebviewWindow;

use crate::core::workflow::{Bot, McpServer};
use crate::space::SpaceDirs;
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
