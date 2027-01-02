//! Workflows as the user draws them or a lead plans them, and the bots that work in them.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use super::agent::{agents_for, Agent, Choice, Level, Mode, Space};

const MOST_TURNS: u32 = 1000;
/// What a node gets without a bot, too.
const MOST_MINUTES: u32 = 60;
const MOST_INSTRUCTIONS: usize = 20_000;
/// Evoroute takes two more, which `own_checks` and `knowledge` add.
const MOST_HOOKS: usize = 18;
pub const WEB_TOOLS: [&str; 2] = ["WebSearch", "WebFetch"];

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct Workflow {
    pub id: String,
    pub name: String,
    pub nodes: Vec<Node>,
    /// Only in the graph of a run that workflows before this one led to: what they came to. The
    /// nodes that follow no other node get it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub given: Vec<Given>,
    /// Files outside the folder that its nodes can read: what the user attached to a lead's task.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub files: Vec<PathBuf>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct Given {
    pub name: String,
    pub result: String,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct Node {
    pub id: String,
    pub name: String,
    pub prompt: String,
    pub mode: Mode,
    pub worker: Worker,
    /// The nodes whose results this one gets.
    pub after: Vec<String>,
    /// A shell command that has to succeed in the changed copy. Empty for none.
    pub check: String,
    /// Whether new files that the command leaves behind are deleted, so that they do not count as
    /// the node's work. Ignored files stay. A lead's nodes have it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub tidy: bool,
    /// Whether the user has to approve the result before the nodes after it start.
    #[serde(default)]
    pub review: bool,
    /// The bot in charge, as it was when the work was given to it. `worker` then says with which
    /// model. A workflow of the user has the bot in `worker` instead, so that it follows changes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bot: Option<Box<Bot>>,
    pub x: f64,
    pub y: f64,
}

/// Who does a node's work: whatever the user chose for a difficulty, or one choice for this node.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(tag = "by", rename_all = "snake_case")]
pub enum Worker {
    Level {
        level: Level,
    },
    /// The level is for a bot without a model of its own.
    Bot {
        bot: String,
        level: Level,
    },
    Choice(Choice),
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct Bot {
    pub id: String,
    pub name: String,
    /// What kind of work it is for. The secretary and the lead choose by this.
    pub description: String,
    pub instructions: String,
    /// None for the model of the work's difficulty.
    pub choice: Option<Choice>,
    /// The most it may do.
    pub mode: Mode,
    /// The user approves each of its results before the work goes on.
    pub review: bool,
    /// The fields from here on are kept by the agent's own program, which only Claude Code does.
    pub limits: Limits,
    pub hooks: Vec<Hook>,
    pub max_minutes: Option<u32>,
    /// The secretary and the lead give it no new work. Workflows that have it go on.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub paused: bool,
    #[serde(default, skip_serializing_if = "Knowledge::is_empty")]
    pub knows: Knowledge,
    /// MCP servers of the space's Claude Code. Only Claude Code gets them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub mcp: Vec<McpServer>,
    /// Fields of the file that the app keeps but does not follow, by name.
    #[serde(default)]
    pub ignored: Vec<String>,
}

/// What a bot can read besides the project. The files are read as they are when the bot works.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(default)]
pub struct Knowledge {
    /// Files and folders of the second brain, by their path in it.
    pub documents: Vec<String>,
    /// Folders in the space's Claude Code skills.
    pub skills: Vec<String>,
    /// Whether it keeps notes from one work to the next.
    pub remembers: bool,
}

impl Knowledge {
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    fn check(&self) -> Result<(), String> {
        let plain =
            |part: &str| !part.is_empty() && !part.starts_with('.') && !part.contains(['\n', '\\']);
        if !self.documents.iter().all(|path| path.split('/').all(plain)) {
            return Err("참고 문서는 second brain 안의 경로로 적어 주세요.".into());
        }
        if !self
            .skills
            .iter()
            .all(|name| plain(name) && !name.contains('/'))
        {
            return Err("스킬은 폴더 이름으로 적어 주세요.".into());
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct McpServer {
    pub name: String,
    /// The tools it may use. Empty for all, which only a bot that changes nothing can have: Claude
    /// Code then keeps it to the tools that the server calls read-only.
    #[serde(default)]
    pub tools: Vec<String>,
}

impl McpServer {
    /// Whether Claude Code has the name unchanged in `mcp__<server>__<tool>`.
    pub fn is_name(name: &str) -> bool {
        let plain = |c: char| c.is_ascii_alphanumeric() || c == '_' || c == '-';
        !name.is_empty() && name.chars().all(plain)
    }
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
pub struct Limits {
    /// How commands begin that it may not run.
    pub commands: Vec<String>,
    /// Paths from the project's folder, with `*` and `**`.
    pub files: Vec<String>,
    pub no_web: bool,
    /// Other rules in Claude Code's own form.
    pub rules: Vec<String>,
    pub max_turns: Option<u32>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct Hook {
    pub on: Moment,
    /// Names of tools as a pattern. Empty for every tool.
    pub tools: String,
    pub run: String,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Moment {
    BeforeTool,
    AfterTool,
    Stop,
}

impl Moment {
    pub const ALL: [(Self, &str); 3] = [
        (Self::BeforeTool, "PreToolUse"),
        (Self::AfterTool, "PostToolUse"),
        (Self::Stop, "Stop"),
    ];
}

impl Bot {
    /// Says what the user has to change before the bot can work.
    pub fn check(&self, space: Space) -> Result<(), String> {
        checked(&self.id)?;
        let name = self.name.trim();
        if name.is_empty() || name.chars().count() > 40 || name.contains([':', '\n']) {
            return Err("이름은 콜론(:) 없이 한 줄, 40자까지로 적어 주세요.".into());
        }
        if self.description.trim().is_empty() {
            return Err("어떤 일을 맡길지 적어 주세요. 비서와 리드가 이것을 보고 고릅니다.".into());
        }
        if self.instructions.trim().is_empty() {
            return Err("지시문을 적어 주세요.".into());
        }
        if self.instructions.chars().count() > MOST_INSTRUCTIONS {
            return Err(format!(
                "지시문은 {MOST_INSTRUCTIONS}자까지 쓸 수 있습니다."
            ));
        }
        // They go inside the brackets of a rule.
        let plain = |text: &String| !text.trim().is_empty() && !text.contains(['(', ')', '\n']);
        if !self.limits.commands.iter().all(plain) || !self.limits.files.iter().all(plain) {
            return Err("막을 명령과 파일은 괄호 없이 한 줄에 하나씩 적어 주세요.".into());
        }
        let within = |value: Option<u32>, most| value.is_none_or(|it| (1..=most).contains(&it));
        if !within(self.limits.max_turns, MOST_TURNS) {
            return Err(format!("최대 차례 수는 1에서 {MOST_TURNS}까지입니다."));
        }
        if !within(self.max_minutes, MOST_MINUTES) {
            return Err(format!("최대 시간은 1분에서 {MOST_MINUTES}분까지입니다."));
        }
        if self.hooks.len() > MOST_HOOKS || self.hooks.iter().any(|it| it.run.trim().is_empty()) {
            return Err(format!(
                "훅마다 명령을 적어 주세요. {MOST_HOOKS}개까지 쓸 수 있습니다."
            ));
        }
        self.knows.check()?;
        for McpServer { name, tools } in &self.mcp {
            if !McpServer::is_name(name) || !tools.iter().all(|tool| McpServer::is_name(tool)) {
                return Err("MCP 서버와 도구의 이름은 영문, 숫자, _, -로만 적어 주세요.".into());
            }
            if self.mode == Mode::Change && tools.is_empty() {
                return Err(format!(
                    "MCP 서버 ‘{name}’에서 쓸 도구를 적어 주세요. 수정까지 하는 봇은 적은 도구를 묻지 않고 씁니다."
                ));
            }
        }
        match &self.choice {
            Some(choice) => self.can_use(space, self.mode, choice.agent).map(|_| ()),
            None => Ok(()),
        }
    }

    /// Whether it can do work of this kind with this agent. Returns the agent's name.
    pub fn can_use(&self, space: Space, mode: Mode, agent: Agent) -> Result<&'static str, String> {
        if mode == Mode::Change && self.mode == Mode::Ask {
            return Err(format!("‘{}’ 봇은 읽기만 할 수 있습니다.", self.name));
        }
        if agent == Agent::Auto {
            return Err("에이전트를 골라 주세요.".into());
        }
        if agent != Agent::Claude && self.guard().is_some() {
            return Err(format!(
                "‘{}’ 봇의 훅과 막을 것, 최대 차례 수는 Claude Code만 지킬 수 있습니다.",
                self.name
            ));
        }
        if agent != Agent::Claude && !self.mcp.is_empty() {
            return Err(format!(
                "‘{}’ 봇의 MCP는 Claude Code에서만 쓸 수 있습니다.",
                self.name
            ));
        }
        // Whether it can open files outside its folder has not been tried.
        if agent == Agent::Agy && !self.knows.is_empty() {
            return Err(format!(
                "‘{}’ 봇의 참고 문서, 스킬, 기억은 Claude Code와 Codex에서만 쓸 수 있습니다.",
                self.name
            ));
        }
        Ok(agents_for(space, mode, agent)?[0])
    }

    /// Whether a lead can give it work of this kind. With a model by difficulty, that is seen later.
    pub fn takes(&self, space: Space, mode: Mode) -> bool {
        let agent = self.choice.as_ref().map_or(Agent::Claude, |it| it.agent);
        self.can_use(space, mode, agent).is_ok()
    }

    pub fn deny_rules(&self) -> Vec<String> {
        let Limits {
            commands,
            files,
            no_web,
            rules,
            ..
        } = &self.limits;
        let mut deny: Vec<String> = commands
            .iter()
            .map(|command| format!("Bash({}*)", command.trim()))
            .collect();
        for file in files {
            let file = file.trim();
            // In these rules one slash means the settings' own folder, and two the whole disk.
            let root = if file.starts_with('/') { "/" } else { "" };
            let all = if file.ends_with('/') { "**" } else { "" };
            deny.extend(["Read", "Edit"].map(|tool| format!("{tool}({root}{file}{all})")));
        }
        if *no_web {
            deny.extend(WEB_TOOLS.map(String::from));
        }
        deny.extend(rules.iter().cloned());
        deny
    }

    /// What Evoroute has the agent's own program keep. None if there is nothing.
    pub fn guard(&self) -> Option<Value> {
        let deny = self.deny_rules();
        if deny.is_empty() && self.hooks.is_empty() && self.limits.max_turns.is_none() {
            return None;
        }
        let hooks = self.hooks.iter().map(|hook| {
            let mut value = json!({ "on": hook.on, "run": hook.run });
            if hook.on != Moment::Stop && !hook.tools.trim().is_empty() {
                value["tools"] = json!(hook.tools.trim());
            }
            value
        });
        let mut guard = json!({ "deny_tools": deny, "hooks": hooks.collect::<Vec<_>>() });
        if let Some(turns) = self.limits.max_turns {
            guard["max_turns"] = json!(turns);
        }
        Some(guard)
    }

    /// Puts the bot in charge of a node. The node keeps a copy, so that a run shows what it was told.
    pub fn take(&self, node: &mut Node, level: Level) {
        node.worker = match &self.choice {
            Some(choice) => Worker::Choice(choice.clone()),
            None => Worker::Level { level },
        };
        node.review |= self.review;
        // Resting changes nothing about the work, so it must not make a new version of a workflow.
        node.bot = Some(Box::new(Self {
            paused: false,
            ..self.clone()
        }));
    }
}

/// Ids come from the page and go into a URL path.
pub fn checked(id: &str) -> Result<&str, String> {
    let valid = !id.is_empty() && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_');
    valid.then_some(id).ok_or("잘못된 ID입니다.".to_string())
}
