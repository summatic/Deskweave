//! Bots that the user makes: what an agent is told, which model it runs on and what it may not do.
//! A lead gives work to them, and so does the user in a workflow.
//!
//! Each one is a Markdown file in the form of a Claude Code subagent, with the instructions as its
//! body. Fields that Claude Code does not know are the app's own. The files are where agents cannot
//! change them. What a bot may not do only narrows the space's limits (see `Guard`), never widens them.

use std::fs;
use std::io;
use std::path::PathBuf;

use serde::Serialize;
use serde_json::{json, Value};
use tauri::WebviewWindow;

use crate::core::workflow::WEB_TOOLS;
pub use crate::core::workflow::{Bot, Hook, Knowledge, Limits, McpServer, Moment};
use crate::evoroute::{checked, Agent, Mode};
use crate::workflows::{workflows_for, Choice, Node, Worker, Workflow, Workflows};

const FOLDER: &str = "bots";

#[derive(Debug, Serialize)]
pub struct BotList {
    pub bots: Vec<Bot>,
    /// Files that could not be read, with the reason.
    pub problems: Vec<String>,
}

/// One field of a file's head: its name and all of its lines.
type Field = (String, Vec<String>);

/// Every value is JSON on one line, which is also YAML.
fn write(bot: &Bot, others: &[Field]) -> String {
    let mut head = vec![
        ("name", json!(bot.name.trim())),
        ("description", json!(bot.description.trim())),
    ];
    if let Some(choice) = &bot.choice {
        head.push(("agent", json!(choice.agent)));
        for (key, value) in [("model", &choice.model), ("effort", &choice.effort)] {
            if !value.trim().is_empty() {
                head.push((key, json!(value.trim())));
            }
        }
    }
    let mode = match bot.mode {
        Mode::Ask => "plan",
        Mode::Change => "acceptEdits",
    };
    head.push(("permissionMode", json!(mode)));
    let deny = bot.deny_rules();
    if !deny.is_empty() {
        head.push(("disallowedTools", json!(deny)));
    }
    if let Some(turns) = bot.limits.max_turns {
        head.push(("maxTurns", json!(turns)));
    }
    if let Some(minutes) = bot.max_minutes {
        head.push(("maxMinutes", json!(minutes)));
    }
    if bot.review {
        head.push(("review", json!(true)));
    }
    for (key, list) in [
        ("documents", &bot.knows.documents),
        ("skills", &bot.knows.skills),
    ] {
        if !list.is_empty() {
            head.push((key, json!(list)));
        }
    }
    if bot.knows.remembers {
        head.push(("remembers", json!(true)));
    }
    if !bot.mcp.is_empty() {
        head.push(("mcp", json!(bot.mcp)));
    }
    if bot.paused {
        head.push(("paused", json!(true)));
    }
    if !bot.hooks.is_empty() {
        let mut hooks = json!({});
        for (moment, name) in Moment::ALL {
            let groups: Vec<Value> = bot
                .hooks
                .iter()
                .filter(|hook| hook.on == moment)
                .map(|hook| {
                    let mut group =
                        json!({ "hooks": [{ "type": "command", "command": hook.run }] });
                    if moment != Moment::Stop {
                        group["matcher"] = json!(hook.tools.trim());
                    }
                    group
                })
                .collect();
            if !groups.is_empty() {
                hooks[name] = json!(groups);
            }
        }
        head.push(("hooks", hooks));
    }
    let mut text = "---\n".to_string();
    for (key, value) in head {
        text += &format!("{key}: {value}\n");
    }
    for (_, lines) in others {
        text += &format!("{}\n", lines.join("\n"));
    }
    format!("{text}---\n\n{}\n", bot.instructions.trim())
}

fn read(id: &str, text: &str) -> Result<(Bot, Vec<Field>), String> {
    let text = text.replace("\r\n", "\n");
    let (head, body) = text
        .strip_prefix("---\n")
        .and_then(|rest| rest.split_once("\n---\n"))
        .ok_or("맨 위에 ---로 둘러싼 설정이 없습니다.")?;
    let mut bot = Bot {
        id: id.to_string(),
        name: String::new(),
        description: String::new(),
        instructions: body.trim().to_string(),
        choice: None,
        mode: Mode::Ask,
        review: false,
        limits: Limits::default(),
        hooks: Vec::new(),
        max_minutes: None,
        paused: false,
        knows: Knowledge::default(),
        mcp: Vec::new(),
        ignored: Vec::new(),
    };
    let mut fields: Vec<Field> = Vec::new();
    for line in head.lines() {
        let starts = line.starts_with(|c: char| c.is_ascii_alphabetic());
        match (line.split_once(':'), fields.last_mut()) {
            (Some((key, _)), _) if starts => {
                fields.push((key.trim().to_string(), vec![line.to_string()]));
            }
            (_, Some((_, lines))) => lines.push(line.to_string()),
            _ => return Err(format!("읽을 수 없는 줄입니다: {line}")),
        }
    }
    let mut others = Vec::new();
    let mut agent = None;
    let mut model = String::new();
    let mut effort = String::new();
    for (key, lines) in fields {
        let bad = |why: &str| format!("{key}: {why}");
        let value = lines[0]
            .split_once(':')
            .map_or("", |(_, value)| value.trim());
        let several = lines[1..].iter().any(|line| !line.trim().is_empty());
        let value: Value =
            serde_json::from_str(value).unwrap_or_else(|_| json!(value.trim_matches('\'')));
        let word = || {
            value
                .as_str()
                .map(str::to_string)
                .ok_or(bad("글자로 적어 주세요."))
        };
        let count = || {
            let count = value.as_u64().and_then(|it| u32::try_from(it).ok());
            count.map(Some).ok_or(bad("숫자로 적어 주세요."))
        };
        let own = [
            "name",
            "description",
            "agent",
            "model",
            "effort",
            "permissionMode",
            "disallowedTools",
            "maxTurns",
            "maxMinutes",
            "review",
            "paused",
            "remembers",
            "mcp",
            "hooks",
        ];
        if own.contains(&key.as_str()) && several {
            return Err(bad("한 줄로 적어 주세요."));
        }
        match key.as_str() {
            "name" => bot.name = word()?,
            "description" => bot.description = word()?,
            "agent" => {
                agent = Some(
                    serde_json::from_value(value.clone())
                        .map_err(|_| bad("claude, codex, agy 중 하나입니다."))?,
                );
            }
            "model" => model = word()?,
            "effort" => effort = word()?,
            "permissionMode" => {
                bot.mode = match value.as_str() {
                    Some("plan" | "default" | "manual") => Mode::Ask,
                    Some("acceptEdits") => Mode::Change,
                    _ => return Err(bad("plan이나 acceptEdits만 쓸 수 있습니다.")),
                }
            }
            "disallowedTools" => {
                read_rules(&value, &mut bot.limits).ok_or(bad("목록으로 적어 주세요."))?
            }
            "maxTurns" => bot.limits.max_turns = count()?,
            "maxMinutes" => bot.max_minutes = count()?,
            "review" => bot.review = value.as_bool().ok_or(bad("true나 false로 적어 주세요."))?,
            "paused" => bot.paused = value.as_bool().ok_or(bad("true나 false로 적어 주세요."))?,
            "documents" => {
                bot.knows.documents =
                    read_list(&value, &lines[1..]).ok_or(bad("목록으로 적어 주세요."))?
            }
            "skills" => {
                bot.knows.skills =
                    read_list(&value, &lines[1..]).ok_or(bad("목록으로 적어 주세요."))?
            }
            "remembers" => {
                bot.knows.remembers = value.as_bool().ok_or(bad("true나 false로 적어 주세요."))?
            }
            "mcp" => {
                bot.mcp = serde_json::from_value(value.clone())
                    .map_err(|_| bad("서버의 name과 tools를 목록으로 적어 주세요."))?
            }
            "hooks" => bot.hooks = read_hooks(&value).ok_or(bad("읽을 수 없는 훅이 있습니다."))?,
            _ => {
                bot.ignored.push(key.clone());
                others.push((key, lines));
            }
        }
    }
    if model == "inherit" {
        model.clear();
    }
    if agent.is_some() || !model.is_empty() || !effort.is_empty() {
        bot.choice = Some(Choice {
            agent: agent.unwrap_or(Agent::Claude),
            model,
            effort,
        });
    }
    Ok((bot, others))
}

/// A list on the field's own line, or below it with a dash for each.
fn read_list(value: &Value, below: &[String]) -> Option<Vec<String>> {
    match value {
        Value::String(text) if text.is_empty() => {
            let lines = below
                .iter()
                .map(|line| line.trim())
                .filter(|line| !line.is_empty());
            lines
                .map(|line| {
                    let item = line.strip_prefix("- ")?.trim();
                    Some(item.trim_matches(['"', '\'']).to_string())
                })
                .collect()
        }
        _ if below.iter().any(|line| !line.trim().is_empty()) => None,
        Value::String(text) => Some(split_rules(text)),
        value => serde_json::from_value(value.clone()).ok(),
    }
}

/// Sorts Claude Code's rules into the fields of the form. The rest stay as they are.
fn read_rules(value: &Value, limits: &mut Limits) -> Option<()> {
    let rules: Vec<String> = match value {
        Value::String(text) => split_rules(text),
        value => serde_json::from_value(value.clone()).ok()?,
    };
    let web = WEB_TOOLS
        .iter()
        .all(|tool| rules.iter().any(|rule| rule == tool));
    limits.no_web = web;
    let inside = |rule: &str, tool: &str| {
        let rest = rule.strip_prefix(tool)?.strip_prefix('(')?;
        rest.strip_suffix(')').map(str::to_string)
    };
    for rule in &rules {
        if web && WEB_TOOLS.contains(&rule.as_str()) {
            continue;
        }
        if let Some(command) =
            inside(rule, "Bash").and_then(|it| Some(it.strip_suffix('*')?.to_string()))
        {
            if !command.trim().is_empty() && !command.contains(['*', ':']) {
                limits.commands.push(command);
                continue;
            }
        }
        let path = inside(rule, "Read").or_else(|| inside(rule, "Edit"));
        let both = path.as_ref().is_some_and(|path| {
            ["Read", "Edit"]
                .iter()
                .all(|tool| rules.contains(&format!("{tool}({path})")))
        });
        match path {
            Some(path) if both && (!path.starts_with('/') || path.starts_with("//")) => {
                let path = path.strip_prefix('/').unwrap_or(&path).to_string();
                if !limits.files.contains(&path) {
                    limits.files.push(path);
                }
            }
            _ => limits.rules.push(rule.clone()),
        }
    }
    Some(())
}

/// Splits `Read, Bash(a, b)` at the commas outside the brackets.
fn split_rules(text: &str) -> Vec<String> {
    let mut depth = 0;
    let parts = text.split(|c: char| {
        match c {
            '(' => depth += 1,
            ')' => depth -= 1,
            _ => {}
        }
        c == ',' && depth == 0
    });
    let parts = parts.map(|part| part.trim().to_string());
    parts.filter(|part| !part.is_empty()).collect()
}

fn read_hooks(value: &Value) -> Option<Vec<Hook>> {
    let mut hooks = Vec::new();
    for (name, groups) in value.as_object()? {
        let (on, _) = *Moment::ALL.iter().find(|(_, known)| known == name)?;
        for group in groups.as_array()? {
            let tools = match &group["matcher"] {
                Value::Null => "",
                matcher => matcher.as_str()?,
            };
            for hook in group["hooks"].as_array()? {
                // Anything else in it, such as a condition, would get lost.
                let known = |key: &String| key == "type" || key == "command";
                if hook["type"] != "command" || !hook.as_object()?.keys().all(known) {
                    return None;
                }
                hooks.push(Hook {
                    on,
                    tools: if tools == "*" { "" } else { tools }.to_string(),
                    run: hook["command"].as_str()?.to_string(),
                });
            }
        }
    }
    Some(hooks)
}

impl Workflows {
    fn bot_file(id: &str) -> Result<String, String> {
        Ok(format!("{FOLDER}/{}.md", checked(id)?))
    }

    fn read_bot(&self, path: &PathBuf) -> Result<(Bot, Vec<Field>), String> {
        let id = path.file_stem().unwrap_or_default().to_string_lossy();
        let text = fs::read_to_string(path).map_err(|err| err.to_string());
        checked(&id)
            .map_err(|_| "파일 이름은 영문자, 숫자, _만 쓸 수 있습니다.".to_string())
            .and_then(|id| read(id, &text?))
            .map_err(|err| format!("{id}.md: {err}"))
    }

    /// One bad file does not hide the others.
    pub fn bots(&self) -> Result<BotList, String> {
        let mut list = BotList {
            bots: Vec::new(),
            problems: Vec::new(),
        };
        let entries = match fs::read_dir(self.folder.join(FOLDER)) {
            Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(list),
            entries => entries.map_err(|err| format!("봇을 읽지 못했습니다: {err}"))?,
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().is_none_or(|kind| kind != "md") {
                continue;
            }
            match self.read_bot(&path) {
                Ok((bot, _)) => list.bots.push(bot),
                Err(problem) => list.problems.push(problem),
            }
        }
        list.bots
            .sort_by(|a, b| a.name.cmp(&b.name).then_with(|| a.id.cmp(&b.id)));
        Ok(list)
    }

    /// The bots that a lead can give work to.
    pub fn bots_at_work(&self) -> Result<Vec<Bot>, String> {
        let mut bots = self.bots()?.bots;
        bots.retain(|bot| !bot.paused);
        Ok(bots)
    }

    /// Workflows do not change with it, so they are not published again.
    pub fn pause_bot(&self, id: &str, paused: bool) -> Result<(), String> {
        let file = Self::bot_file(id)?;
        let (mut bot, others) = self.read_bot(&self.folder.join(&file))?;
        bot.paused = paused;
        self.write(&file, write(&bot, &others).as_bytes())?;
        Ok(())
    }

    /// Returns why a workflow that uses the bot has not taken over the change.
    pub fn save_bot(&self, bot: &Bot) -> Result<Option<String>, String> {
        bot.check(self.engine.dirs().space)?;
        let same = |other: &Bot| other.id != bot.id && other.name.trim() == bot.name.trim();
        if self.bots()?.bots.iter().any(same) {
            return Err("같은 이름의 봇이 있습니다. 다른 이름을 적어 주세요.".into());
        }
        let file = Self::bot_file(&bot.id)?;
        let path = self.folder.join(&file);
        let others = if path.exists() {
            self.read_bot(&path)?.1
        } else {
            Vec::new()
        };
        self.write(&file, write(bot, &others).as_bytes())?;
        if bot.knows.remembers {
            self.begin_memory(&bot.id)?;
        }
        let mut problems = Vec::new();
        for workflow in self.with_bot(&bot.id)? {
            if let Err(problem) = self.publish(&workflow) {
                problems.push(format!("‘{}’: {problem}", workflow.name));
            }
        }
        Ok((!problems.is_empty()).then(|| problems.join("\n")))
    }

    /// A workflow that lost its bot could not run, and a schedule would go on with the old one.
    pub fn delete_bot(&self, id: &str) -> Result<(), String> {
        let used = self.with_bot(checked(id)?)?;
        if !used.is_empty() {
            let names: Vec<_> = used.iter().map(|it| format!("‘{}’", it.name)).collect();
            return Err(format!(
                "이 봇을 쓰는 워크플로우가 있습니다: {}. 노드를 맡을 봇을 먼저 바꿔 주세요.",
                names.join(", ")
            ));
        }
        if self.is_on_trial(id)? {
            return Err(
                "이 봇을 평가하고 있습니다. 끝나기를 기다리거나 평가를 먼저 멈춰 주세요.".into(),
            );
        }
        fs::remove_file(self.folder.join(Self::bot_file(id)?))
            .map_err(|err| format!("삭제 실패: {err}"))?;
        self.forget(id)?;
        self.forget_golden(id)
    }

    pub(crate) fn with_bot(&self, id: &str) -> Result<Vec<Workflow>, String> {
        let uses = |node: &Node| matches!(&node.worker, Worker::Bot { bot, .. } if bot == id);
        let mut workflows = self.library()?.workflows;
        workflows.retain(|workflow| workflow.nodes.iter().any(uses));
        Ok(workflows)
    }

    /// The graph with each bot's current settings in the nodes that it is in charge of.
    pub(crate) fn staffed(&self, workflow: &Workflow) -> Result<Workflow, String> {
        let mut staffed = workflow.clone();
        let mut known = None;
        for node in &mut staffed.nodes {
            let Worker::Bot { bot: id, level } = node.worker.clone() else {
                continue;
            };
            if known.is_none() {
                known = Some(self.bots()?.bots);
            }
            let mut bots = known.iter().flatten();
            let bot = bots.find(|bot| bot.id == id).ok_or_else(|| {
                format!(
                    "‘{}’ 노드: 맡은 봇을 찾지 못했습니다. 다시 골라 주세요.",
                    node.name
                )
            })?;
            bot.take(node, level);
        }
        let has_more = |bot: &Bot| !bot.knows.is_empty() || !bot.mcp.is_empty();
        let nodes = &staffed.nodes;
        if let Some(node) = nodes
            .iter()
            .find(|it| it.bot.as_deref().is_some_and(has_more))
        {
            if self.engine.is_far() {
                return Err(format!(
                    "‘{}’ 노드: 다른 컴퓨터의 Evoroute에서는 봇의 참고 문서, 기억, 스킬, MCP를 쓸 수 없습니다.",
                    node.name
                ));
            }
        }
        Ok(staffed)
    }
}

#[tauri::command(async)]
pub fn bots(window: WebviewWindow) -> Result<BotList, String> {
    workflows_for(&window)?.bots()
}

#[tauri::command(async)]
pub fn bot_save(window: WebviewWindow, bot: Bot) -> Result<Option<String>, String> {
    workflows_for(&window)?.save_bot(&bot)
}

#[tauri::command(async)]
pub fn bot_delete(window: WebviewWindow, id: String) -> Result<(), String> {
    workflows_for(&window)?.delete_bot(&id)
}

#[tauri::command(async)]
pub fn bot_pause(window: WebviewWindow, id: String, paused: bool) -> Result<(), String> {
    workflows_for(&window)?.pause_bot(&id, paused)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::agent::Space;

    fn bot() -> Bot {
        Bot {
            id: "b1".into(),
            name: "검토: \"꼼꼼\"".replace(':', ""),
            description: "코드 검토".into(),
            instructions: "읽고\n\n---\n\n문제를 적는다.".into(),
            choice: Some(Choice {
                agent: Agent::Claude,
                model: "opus".into(),
                effort: "high".into(),
            }),
            mode: Mode::Change,
            review: true,
            limits: Limits {
                commands: vec!["git commit".into(), "npm publish".into()],
                files: vec![".env".into(), "/etc/hosts".into(), "secrets/**".into()],
                no_web: true,
                rules: vec!["NotebookEdit".into()],
                max_turns: Some(30),
            },
            hooks: vec![
                Hook {
                    on: Moment::BeforeTool,
                    tools: "Edit|Write".into(),
                    run: "a \"b\"".into(),
                },
                Hook {
                    on: Moment::Stop,
                    tools: String::new(),
                    run: "npm test >&2 || exit 2".into(),
                },
            ],
            max_minutes: Some(10),
            paused: true,
            knows: Knowledge {
                documents: vec!["요리/된장찌개.md".into(), "여행".into()],
                skills: vec!["pdf".into()],
                remembers: true,
            },
            mcp: vec![McpServer {
                name: "notes".into(),
                tools: vec!["search".into()],
            }],
            ignored: Vec::new(),
        }
    }

    #[test]
    fn a_bot_comes_back_from_its_file() {
        let mut plain = bot();
        plain.choice = None;
        plain.limits = Limits::default();
        plain.hooks.clear();
        plain.knows = Knowledge::default();
        plain.mcp.clear();
        for bot in [bot(), plain] {
            assert_eq!(read("b1", &write(&bot, &[])).unwrap().0, bot);
        }
    }

    #[test]
    fn a_claude_code_file_can_be_used_and_keeps_its_other_fields() {
        let file = "---\nname: reviewer\ndescription: Reviews: all code\nmodel: inherit\ntools: Read, Grep\nskills:\n  - a\n  - b\ndisallowedTools: WebFetch, Bash(rm -rf:*)\n---\nYou review.\n";
        let (mut bot, others) = read("b1", file).unwrap();
        assert_eq!(
            (bot.name.as_str(), bot.description.as_str()),
            ("reviewer", "Reviews: all code")
        );
        assert_eq!((bot.mode, bot.choice.clone()), (Mode::Ask, None));
        assert_eq!(bot.ignored, ["tools"]);
        assert_eq!(bot.knows.skills, ["a", "b"]);
        // One of the two web tools is not the form's switch for both.
        assert!(!bot.limits.no_web);
        assert_eq!(bot.limits.rules, ["WebFetch", "Bash(rm -rf:*)"]);
        bot.name = "new".into();
        let saved = write(&bot, &others);
        assert!(
            saved.contains("skills: [\"a\",\"b\"]\ntools: Read, Grep\n---"),
            "{saved}"
        );
        assert_eq!(read("b1", &saved).unwrap().0, bot);
    }

    #[test]
    fn what_cannot_be_followed_is_refused() {
        for (field, reason) in [
            ("mcp: [\"notes\"]", "name"),
            ("permissionMode: bypassPermissions", "acceptEdits"),
            ("description: |\n  long", "한 줄"),
            ("hooks: {\"SessionStart\":[]}", "훅"),
            ("maxTurns: many", "숫자"),
        ] {
            let problem = read("b1", &format!("---\n{field}\n---\nx")).unwrap_err();
            assert!(problem.contains(reason), "{problem}");
        }
        assert!(read("b1", "no head").is_err());
    }

    #[test]
    fn limits_hold_only_where_the_agent_can_keep_them() {
        let mut bot = bot();
        assert_eq!(bot.check(Space::Work), Ok(()));
        let guard = bot.guard().unwrap();
        assert_eq!(guard["deny_tools"][0], "Bash(git commit*)");
        assert_eq!(guard["deny_tools"][4], "Read(//etc/hosts)");
        assert_eq!(guard["hooks"][0]["on"], "before_tool");
        assert_eq!(guard["max_turns"], 30);

        bot.choice.as_mut().unwrap().agent = Agent::Codex;
        assert!(bot
            .check(Space::Personal)
            .unwrap_err()
            .contains("Claude Code만"));
        bot.limits = Limits::default();
        bot.hooks.clear();
        let codex = bot.can_use(Space::Personal, Mode::Ask, Agent::Codex);
        assert!(codex.unwrap_err().contains("MCP"));
        bot.mcp[0].tools.clear();
        bot.mode = Mode::Change;
        assert!(bot.check(Space::Personal).unwrap_err().contains("쓸 도구"));
        bot.mcp.clear();
        bot.knows = Knowledge::default();
        assert_eq!(bot.guard(), None);
        assert_eq!(bot.check(Space::Personal), Ok(()));
        bot.choice.as_mut().unwrap().agent = Agent::Agy;
        assert!(bot.check(Space::Work).is_err());

        bot.mode = Mode::Ask;
        assert!(!bot.takes(Space::Personal, Mode::Change));
        bot.choice = None;
        assert!(bot.takes(Space::Personal, Mode::Ask));

        for path in ["../a", "/etc/passwd", "a//b", ".git/config"] {
            bot.knows.documents = vec![path.into()];
            assert!(bot.check(Space::Personal).is_err(), "{path}");
        }
    }
}
