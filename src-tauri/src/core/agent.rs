//! Who works, for which side of the app, and with which model.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Space {
    Personal,
    Work,
}

impl Space {
    pub const ALL: [Space; 2] = [Space::Personal, Space::Work];

    /// The window label is assigned by the core, so it is the only trusted source of the space.
    pub fn from_label(label: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|space| space.id() == label)
    }

    pub fn id(self) -> &'static str {
        match self {
            Space::Personal => "personal",
            Space::Work => "work",
        }
    }

    pub fn title(self) -> &'static str {
        match self {
            Space::Personal => "개인",
            Space::Work => "회사",
        }
    }

    pub fn other(self) -> Self {
        match self {
            Space::Personal => Space::Work,
            Space::Work => Space::Personal,
        }
    }
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Mode {
    /// Reads the folder and answers.
    Ask,
    /// Works in a clone of the repository and commits the result to a branch there.
    Change,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Agent {
    Auto,
    Claude,
    Codex,
    Agy,
}

impl Agent {
    /// The name of its command, which Evoroute uses too.
    pub fn id(self) -> &'static str {
        match self {
            Agent::Auto => "auto",
            Agent::Claude => "claude",
            Agent::Codex => "codex",
            Agent::Agy => "agy",
        }
    }
}

pub fn agent_name(name: &str) -> &str {
    match name {
        "claude" => "Claude Code",
        "codex" => "Codex",
        "agy" => "Antigravity",
        other => other,
    }
}

/// Who can be held to a format and kept from changing files here.
pub const AGENTS: [Agent; 2] = [Agent::Claude, Agent::Codex];

/// Antigravity keeps one login per Mac, so in the work window it would use the personal account.
pub const AGY_IS_PERSONAL: &str =
    "Antigravity는 이 Mac에 로그인이 하나뿐이라 이 창에서 쓸 수 없습니다. 다른 창에서 쓰세요.";

/// Which agents may take the job, in the order Evoroute should try them.
pub fn agents_for(space: Space, mode: Mode, agent: Agent) -> Result<Vec<&'static str>, String> {
    let agents = match (agent, mode, space) {
        // Codex runs without its own sandbox here, so nothing would stop it from changing files.
        (Agent::Codex, Mode::Ask, _) => {
            return Err("Codex는 읽기 전용을 보장하지 못해 수정 작업에만 쓸 수 있습니다.".into())
        }
        (Agent::Claude, ..) => vec!["claude"],
        (Agent::Codex, ..) => vec!["codex"],
        (Agent::Agy, _, Space::Work) => return Err(AGY_IS_PERSONAL.into()),
        (Agent::Agy, ..) => vec!["agy"],
        // Codex is taken to have a personal account only.
        // Antigravity comes last because headless `agy` ends at its first shell command.
        (Agent::Auto, Mode::Ask, Space::Personal) => vec!["claude", "agy"],
        (Agent::Auto, _, Space::Work) => vec!["claude"],
        (Agent::Auto, Mode::Change, Space::Personal) => vec!["claude", "codex", "agy"],
    };
    Ok(agents)
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct Choice {
    pub agent: Agent,
    /// Empty for the agent's own default. The same goes for the effort.
    pub model: String,
    pub effort: String,
}

impl Choice {
    /// The agent with the model it uses by itself.
    pub fn default_of(agent: Agent) -> Self {
        Self {
            agent,
            model: String::new(),
            effort: String::new(),
        }
    }
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Level {
    High,
    Med,
    Easy,
}

/// Empty until the user has chosen. The app never picks a model by itself.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
pub struct Levels {
    pub high: Option<Choice>,
    pub med: Option<Choice>,
    pub easy: Option<Choice>,
    /// How to go about changing code, in the user's words. `None` for the app's own way, empty for
    /// none. See `way`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub way: Option<String>,
}

impl Levels {
    pub fn get(&self, level: Level) -> Option<&Choice> {
        match level {
            Level::High => self.high.as_ref(),
            Level::Med => self.med.as_ref(),
            Level::Easy => self.easy.as_ref(),
        }
    }

    pub fn set(&mut self, level: Level, choice: Choice) {
        let place = match level {
            Level::High => &mut self.high,
            Level::Med => &mut self.med,
            Level::Easy => &mut self.easy,
        };
        *place = Some(choice);
    }
}

/// Who the secretary and the leads are.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct Assistants {
    pub secretary: Choice,
    pub lead: Choice,
    /// Whether another agent stands in for them when they run low. See `balance`.
    #[serde(default = "on")]
    pub balance: bool,
    /// Below this many percent left another agent takes over.
    #[serde(default = "usual_line")]
    pub line: u8,
}

/// The lines that can be chosen. Higher ones would leave most of a plan unused.
pub const LINES: std::ops::RangeInclusive<u8> = 5..=50;

fn on() -> bool {
    true
}

fn usual_line() -> u8 {
    15
}

impl Default for Assistants {
    fn default() -> Self {
        Self {
            secretary: Choice::default_of(Agent::Claude),
            lead: Choice::default_of(Agent::Claude),
            balance: true,
            line: usual_line(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn work_never_reaches_the_shared_login_or_an_unsandboxed_reader_by_itself() {
        let auto = |space, mode| agents_for(space, mode, Agent::Auto).unwrap();
        for mode in [Mode::Ask, Mode::Change] {
            assert_eq!(auto(Space::Work, mode), ["claude"]);
            assert!(agents_for(Space::Work, mode, Agent::Agy).is_err());
            assert!(agents_for(Space::Personal, mode, Agent::Agy).is_ok());
        }
        for space in Space::ALL {
            assert!(!auto(space, Mode::Ask).contains(&"codex"));
            assert!(agents_for(space, Mode::Ask, Agent::Codex).is_err());
        }
    }
}
