//! A space is one side of the app (personal or work): its folders, accounts and environment.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::{json, Value};

/// Credentials that would override a space's own login if they leaked in from the parent process.
const SCRUBBED_ENV: &[&str] = &[
    "ANTHROPIC_API_KEY",
    "ANTHROPIC_AUTH_TOKEN",
    "ANTHROPIC_PROFILE",
    "ANTHROPIC_FEDERATION_RULE_ID",
    "CLAUDE_CODE_OAUTH_TOKEN",
    "CLAUDE_SECURESTORAGE_CONFIG_DIR",
    "OPENAI_API_KEY",
    "CODEX_API_KEY",
    "CODEX_ACCESS_TOKEN",
    "GEMINI_API_KEY",
    "GOOGLE_API_KEY",
];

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

    pub fn session(self) -> String {
        format!("deskweave-{}", self.id())
    }
}

/// Every folder of one space. `home` is the user's home, a parameter so tests can use a temp folder.
#[derive(Clone, Debug)]
pub struct SpaceDirs {
    pub space: Space,
    pub root: PathBuf,
    pub claude: PathBuf,
    pub codex: PathBuf,
    pub brain: PathBuf,
}

impl SpaceDirs {
    pub fn new(home: &Path, space: Space) -> Self {
        let root = home.join("Deskweave").join(space.id());
        Self {
            space,
            claude: root.join("accounts").join("claude"),
            codex: root.join("accounts").join("codex"),
            brain: root.join("second-brain"),
            root,
        }
    }

    /// Creates the folders and the per-agent settings. Existing user settings are kept.
    pub fn prepare(&self, other: &SpaceDirs) -> io::Result<()> {
        for dir in [&self.claude, &self.codex, &self.brain, &other.root] {
            fs::create_dir_all(dir)?;
        }
        restrict_to_owner(&self.root)?;
        write_if_missing(
            &self.brain.join("README.md"),
            &format!("# {} second brain\n", self.space.title()),
        )?;
        self.write_claude_settings(&other.root)?;
        self.write_codex_config(&other.root)
    }

    fn write_claude_settings(&self, denied: &Path) -> io::Result<()> {
        let path = self.claude.join("settings.json");
        let mut settings: Value = match fs::read(&path) {
            Ok(bytes) => serde_json::from_slice(&bytes)?,
            Err(err) if err.kind() == io::ErrorKind::NotFound => json!({}),
            Err(err) => return Err(err),
        };
        // `//` marks an absolute path in Claude Code permission rules.
        let rules = ["Read", "Edit"].map(|tool| format!("{tool}(/{}/**)", denied.display()));
        if !add_deny_rules(&mut settings, &rules) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                format!("{}: permissions.deny is not a list", path.display()),
            ));
        }
        fs::write(&path, serde_json::to_vec_pretty(&settings)?)
    }

    fn write_codex_config(&self, denied: &Path) -> io::Result<()> {
        let denied = serde_json::to_string(&denied.to_string_lossy())?;
        write_if_missing(
            &self.codex.join("config.toml"),
            &format!(
                "cli_auth_credentials_store = \"file\"\n\
                 default_permissions = \"deskweave\"\n\n\
                 [permissions.deskweave]\n\
                 extends = \":workspace\"\n\n\
                 [permissions.deskweave.filesystem]\n\
                 {denied} = \"deny\"\n"
            ),
        )
    }

    pub fn apply_env(&self, command: &mut Command) {
        for (name, _) in std::env::vars_os() {
            let Some(name) = name.to_str() else { continue };
            if SCRUBBED_ENV.contains(&name)
                || name.starts_with("HERDR_")
                || name.starts_with("CLAUDE_CODE_USE_")
            {
                command.env_remove(name);
            }
        }
        command
            .env("CLAUDE_CONFIG_DIR", &self.claude)
            .env("CODEX_HOME", &self.codex)
            .env("DESKWEAVE_SPACE", self.space.id())
            .env("DESKWEAVE_BRAIN", &self.brain);
        // Apps opened from Finder have no locale, which breaks Korean output in many programs.
        if ["LC_ALL", "LC_CTYPE", "LANG"]
            .iter()
            .all(|name| std::env::var_os(name).is_none())
        {
            command.env("LANG", "en_US.UTF-8");
        }
    }
}

fn add_deny_rules(settings: &mut Value, rules: &[String]) -> bool {
    let Some(root) = settings.as_object_mut() else {
        return false;
    };
    let Some(permissions) = root
        .entry("permissions")
        .or_insert_with(|| json!({}))
        .as_object_mut()
    else {
        return false;
    };
    let Some(deny) = permissions
        .entry("deny")
        .or_insert_with(|| json!([]))
        .as_array_mut()
    else {
        return false;
    };
    for rule in rules {
        if !deny.iter().any(|existing| existing == rule) {
            deny.push(json!(rule));
        }
    }
    true
}

fn write_if_missing(path: &Path, content: &str) -> io::Result<()> {
    if path.exists() {
        return Ok(());
    }
    fs::write(path, content)
}

fn restrict_to_owner(path: &Path) -> io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(path, fs::Permissions::from_mode(0o700))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deny_rules_keep_existing_settings() {
        let mut settings = json!({"model": "x", "permissions": {"deny": ["Read(~/.ssh/**)"]}});
        let rules = vec!["Read(//w/**)".to_string()];
        assert!(add_deny_rules(&mut settings, &rules));
        assert!(add_deny_rules(&mut settings, &rules));
        assert_eq!(
            settings,
            json!({"model": "x", "permissions": {"deny": ["Read(~/.ssh/**)", "Read(//w/**)"]}})
        );
    }

    #[test]
    fn only_known_labels_map_to_a_space() {
        assert_eq!(Space::from_label("work"), Some(Space::Work));
        assert_eq!(Space::from_label("main"), None);
    }
}
