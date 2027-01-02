//! A space is one side of the app (personal or work): its folders, accounts and environment.

use std::fs;
use std::io::{self, Read, Write};
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU32, Ordering};

use serde_json::{json, Value};

pub use crate::core::agent::Space;
use crate::language;
use crate::network;
use crate::preferences::Preferences;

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

/// Agents cannot know these folders, or how the Artifacts pane limits pages, unless they are told.
const AGENT_GUIDE: &str = "\
# Deskweave

- 사용자에게 보여 줄 결과물(보고서, 시각화, 시안)은 `$DESKWEAVE_ARTIFACTS` 폴더에 `.html`이나 `.md` 파일로 저장합니다. 저장하면 Artifacts 창에 나타납니다.
- HTML은 파일 하나로 완결되게 만듭니다. Artifacts 창은 CDN, 웹 글꼴, API 같은 외부 접속을 막습니다.
- 사용자의 메모와 문서는 `$DESKWEAVE_BRAIN` 폴더에 있습니다.
";

/// Names another first port. The tests do, because at their end they stop the Evoroute that they
/// find there, which could be the one of an app in use.
pub const EVOROUTE_PORTS: &str = "DESKWEAVE_EVOROUTE_PORTS";

impl Space {
    /// Port of the Evoroute that the app runs for this space. The guard closes both to agents.
    pub fn evoroute_port(self) -> u16 {
        let first = std::env::var(EVOROUTE_PORTS)
            .ok()
            .and_then(|port| port.parse().ok())
            .unwrap_or(7811);
        match self {
            Space::Personal => first,
            Space::Work => first + 1,
        }
    }

    /// Port of the Evoroute that the app runs on the space's other machine, here and there.
    pub fn far_port(self) -> u16 {
        self.evoroute_port() + 10
    }

    /// Port where the app offers the browser to the space's agents. Closed to those of the other one.
    pub fn browser_port(self) -> u16 {
        self.evoroute_port() + 20
    }

    /// Whether the app itself needs this port for the space.
    pub fn takes(self, port: u16) -> bool {
        [self.evoroute_port(), self.far_port(), self.browser_port()].contains(&port)
    }

    pub fn session(self) -> String {
        format!("deskweave-{}", self.id())
    }
}

/// Antigravity's own sandbox cannot start inside the space's sandbox on macOS, and its `auto` mode
/// always turns that sandbox on. Its settings are shared by the whole Mac, so only the command typed
/// in this app's terminals changes. A wrapper in PATH would not do: shell files put their own folders
/// first. Antigravity also keeps one login per Mac, taken to be the personal one, so the guard
/// keeps the work window from starting it; here the user is told why. ZDOTDIR is given back at once, so zsh reads the user's other files from the usual place.
const SHELL_STARTUP: &str = r#"# Written by Deskweave at every start. Changes here are lost.
if [[ -n ${DESKWEAVE_USER_ZDOTDIR-} ]]; then
  export ZDOTDIR=$DESKWEAVE_USER_ZDOTDIR
else
  unset ZDOTDIR
fi
unset DESKWEAVE_USER_ZDOTDIR
[[ -r ${ZDOTDIR:-$HOME}/.zshenv ]] && source "${ZDOTDIR:-$HOME}/.zshenv"

function agy {
  if [[ $DESKWEAVE_SPACE == work ]]; then
    print -u2 "Antigravity는 이 Mac에서 로그인을 하나만 저장해 이 창에서도 다른 창의 계정을 씁니다. 그래서 막아 두었습니다."
    return 1
  elif [[ $# -eq 0 || $1 == -* ]]; then
    command agy --settings '{"agentMode":"","enableTerminalSandbox":false}' "$@"
  else
    command agy "$@"
  fi
}
"#;

/// Holds the path of the folder that the user chose as the second brain, and nothing else.
const BRAIN_FILE: &str = "brain-folder.txt";

const NAME_FILE: &str = "name.txt";
/// The name has to fit in the status bar and in a notification.
const NAME_LENGTH: usize = 20;

/// One short line. `None` if nothing is left of it.
fn tidy_name(name: &str) -> Option<String> {
    let line = name.split_whitespace().collect::<Vec<_>>().join(" ");
    let short: String = line.chars().take(NAME_LENGTH).collect();
    let short = short.trim();
    (!short.is_empty()).then(|| short.to_string())
}

const FIRST_BRAIN: &str = "second-brain";

fn chosen_brain(settings: &Path) -> Option<PathBuf> {
    let path = fs::read(settings.join(BRAIN_FILE)).ok()?;
    let path = PathBuf::from(std::ffi::OsString::from_vec(path));
    path.is_absolute().then_some(path)
}

/// Every folder of one space. `home` is the user's home, a parameter so tests can use a temp folder.
#[derive(Clone, Debug)]
pub struct SpaceDirs {
    pub space: Space,
    pub home: PathBuf,
    pub root: PathBuf,
    pub claude: PathBuf,
    pub codex: PathBuf,
    /// In `root`, or any folder that the user chose. See `brain.rs`.
    pub brain: PathBuf,
    /// Sockets of the tmux servers that the user starts. Inside the space, so that the other space
    /// cannot reach them.
    pub run: PathBuf,
    pub artifacts: PathBuf,
    /// The git directory of the second brain's sync. Outside `root`, so agents cannot change it.
    pub sync: PathBuf,
    /// Workflows made in the app. Outside `root`, so agents cannot change what they are told to do.
    pub workflows: PathBuf,
    /// Copies of what the user attached in the chat. Outside `root`, so agents can only read them.
    pub attachments: PathBuf,
    /// The folders below are closed to the agents of both spaces. See `Guard`.
    ///
    /// The database of `records`.
    pub records: PathBuf,
    /// The app's own settings that agents could widen their reach with.
    pub settings: PathBuf,
    /// Everything of the space's Evoroute.
    pub engine: PathBuf,
    /// Its data folder, with the token and the database.
    pub evoroute: PathBuf,
    /// Where delegated agents work: the one folder in `engine` that agents can use.
    pub copies: PathBuf,
    /// The socket of its tmux server, which runs commands outside the agents' limits.
    pub engine_run: PathBuf,
    /// The logins of the browser that agents use through the app. Closed to agents too.
    pub browser: PathBuf,
}

impl SpaceDirs {
    pub fn new(home: &Path, space: Space) -> Self {
        let base = home.join("Deskweave");
        let root = base.join(space.id());
        let engine = base.join("engine").join(space.id());
        let evoroute = engine.join("evoroute");
        let settings = base.join("settings").join(space.id());
        let brain = chosen_brain(&settings).unwrap_or_else(|| root.join(FIRST_BRAIN));
        Self {
            space,
            home: home.to_path_buf(),
            claude: root.join("accounts").join("claude"),
            codex: root.join("accounts").join("codex"),
            brain,
            run: root.join("run"),
            artifacts: root.join("artifacts"),
            sync: base.join("sync").join(space.id()),
            workflows: base.join("workflows").join(space.id()),
            attachments: base.join("attachments").join(space.id()),
            records: base.join("records").join(space.id()),
            settings,
            copies: evoroute.join("work"),
            engine_run: engine.join("run"),
            browser: base.join("browser").join(space.id()),
            evoroute,
            engine,
            root,
        }
    }

    /// What the user calls this window. Only shown: folders and rules go by the space.
    pub fn name(&self) -> String {
        fs::read_to_string(self.settings.join(NAME_FILE))
            .ok()
            .and_then(|name| tidy_name(&name))
            .unwrap_or_else(|| language::say(self.space.title(), &[]))
    }

    /// An empty name brings back the one that the app came with. So does that name itself, because it
    /// is another one in the other language.
    pub fn rename(&self, name: &str) -> io::Result<()> {
        fs::create_dir_all(&self.settings)?;
        let own = language::say(self.space.title(), &[]);
        let name = tidy_name(name)
            .filter(|name| *name != own)
            .unwrap_or_default();
        replace_file(&self.settings.join(NAME_FILE), name.as_bytes())
    }

    /// The second brain that the app makes, used until the user chooses another folder.
    pub fn first_brain(&self) -> PathBuf {
        self.root.join(FIRST_BRAIN)
    }

    /// The app never makes a chosen folder: an empty one in the place of a folder that was moved away
    /// would look as if the user had deleted every document.
    pub fn has_chosen_brain(&self) -> bool {
        self.brain != self.first_brain()
    }

    /// Counts for the `SpaceDirs` made after it. Only `brain::change` knows what else has to happen.
    pub(crate) fn choose_brain(&self, folder: &Path) -> io::Result<()> {
        let file = self.settings.join(BRAIN_FILE);
        if folder != self.first_brain() {
            fs::create_dir_all(&self.settings)?;
            return replace_file(&file, folder.as_os_str().as_bytes());
        }
        match fs::remove_file(file) {
            Err(err) if err.kind() != io::ErrorKind::NotFound => Err(err),
            _ => Ok(()),
        }
    }

    /// Creates the folders and the per-agent settings. Existing user settings are kept.
    pub fn prepare(&self, other: &SpaceDirs) -> io::Result<()> {
        let first_time = !self.has_chosen_brain() && !self.brain.exists();
        for dir in [
            &self.claude,
            &self.codex,
            &self.run,
            &self.artifacts,
            &other.root,
        ] {
            fs::create_dir_all(dir)?;
        }
        restrict_to_owner(&self.root)?;
        // Only once: a README deleted later, here or in the synced repository, stays deleted.
        if first_time {
            fs::create_dir_all(&self.brain)?;
            write_if_missing(
                &self.brain.join("README.md"),
                &format!("# {} second brain\n", self.space.title()),
            )?;
        }
        // The file names each agent reads its user-wide instructions from.
        write_if_missing(&self.claude.join("CLAUDE.md"), AGENT_GUIDE)?;
        write_if_missing(&self.codex.join("AGENTS.md"), AGENT_GUIDE)?;
        fs::create_dir_all(self.shell())?;
        replace_file(&self.shell().join(".zshenv"), SHELL_STARTUP.as_bytes())?;
        self.write_claude_settings(&other.root)?;
        self.write_codex_config()
    }

    fn write_claude_settings(&self, denied: &Path) -> io::Result<()> {
        let path = self.claude.join("settings.json");
        let mut settings: Value = match read_own_file(&path) {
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
        replace_file(&path, &serde_json::to_vec_pretty(&settings)?)
    }

    /// Codex's own sandbox cannot start inside the space's sandbox on macOS, and Codex then refuses
    /// to run any command. The space's sandbox limits files instead.
    fn write_codex_config(&self) -> io::Result<()> {
        write_if_missing(
            &self.codex.join("config.toml"),
            "cli_auth_credentials_store = \"file\"\n\
             default_permissions = \":danger-full-access\"\n",
        )
    }

    /// Where common tools keep what they download and build. A cache holds code that runs later, so the
    /// spaces must not share one, or use the one that the user's own terminals use.
    pub fn caches(&self) -> [(&'static str, PathBuf); 7] {
        let cache = self.root.join("cache");
        [
            ("XDG_CACHE_HOME", cache.clone()),
            ("npm_config_cache", cache.join("npm")),
            ("YARN_CACHE_FOLDER", cache.join("yarn")),
            ("PIP_CACHE_DIR", cache.join("pip")),
            ("GOCACHE", cache.join("go-build")),
            ("PUPPETEER_CACHE_DIR", cache.join("puppeteer")),
            // Cargo has no setting for its downloads alone.
            ("CARGO_HOME", cache.join("cargo")),
        ]
    }

    /// The folder zsh is pointed at so that it reads `SHELL_STARTUP` first.
    fn shell(&self) -> PathBuf {
        self.root.join("shell")
    }

    pub fn apply_env(&self, command: &mut Command) {
        for (name, _) in std::env::vars_os() {
            let Some(name) = name.to_str() else { continue };
            if SCRUBBED_ENV.contains(&name)
                || name.starts_with("HERDR_")
                || name.starts_with("EVOROUTE_")
                || name.starts_with("TMUX")
                || name.starts_with("CLAUDE_CODE_USE_")
            {
                command.env_remove(name);
            }
        }
        command
            .env("CLAUDE_CONFIG_DIR", &self.claude)
            .env("CODEX_HOME", &self.codex)
            .env("DESKWEAVE_SPACE", self.space.id())
            .env("DESKWEAVE_BRAIN", &self.brain)
            .env("TMUX_TMPDIR", &self.run)
            .env("DESKWEAVE_ARTIFACTS", &self.artifacts)
            .env("ZDOTDIR", self.shell())
            .envs(self.caches())
            .envs(network::proxy_env(&self.home));
        if let Some(own) = std::env::var_os("ZDOTDIR") {
            command.env("DESKWEAVE_USER_ZDOTDIR", own);
        }
        // Apps opened from Finder have no locale, which breaks Korean output in many programs.
        if ["LC_ALL", "LC_CTYPE", "LANG"]
            .iter()
            .all(|name| std::env::var_os(name).is_none())
        {
            command.env("LANG", "en_US.UTF-8");
        }
    }

    /// For the space's Evoroute itself. `launcher` puts the agents that it starts back under the limits
    /// of the space's terminals.
    pub fn apply_engine_env(&self, command: &mut Command, launcher: &Path) {
        self.apply_env(command);
        let runs = u32::from(Preferences::of(self).runs_per_hour);
        command
            .env("TMUX_TMPDIR", &self.engine_run)
            .env("EVOROUTE_AGENT_LAUNCHER", launcher)
            .env("EVOROUTE_HOME", &self.evoroute)
            .env("EVOROUTE_PORT", self.space.evoroute_port().to_string())
            .env("EVOROUTE_CLAUDE_CONFIG_DIR", &self.claude)
            .env("EVOROUTE_CODEX_HOME", &self.codex)
            .env(
                "EVOROUTE_KEYCHAIN_PREFIX",
                format!("deskweave-{}", self.space.id()),
            )
            // Nodes of one workflow that run together. The other window can run as many at the same time.
            .env("EVOROUTE_MAX_PARALLEL", "2")
            // Every task of a lead is a run. Evoroute's own 6 an hour and 60 tries a day are too few.
            .env("EVOROUTE_MAX_MISSIONS_PER_HOUR", runs.to_string())
            .env("EVOROUTE_MAX_ATTEMPTS_PER_DAY", (runs * 10).to_string())
            // The guard is that sandbox, and macOS cannot start Codex's own one inside it.
            .env("EVOROUTE_EXTERNAL_SANDBOX", "1");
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
    replace_file(path, content.as_bytes())
}

/// Several commands of a space start at the same time, and each prepares the same files. So nobody may
/// find one empty or half written: it is written beside its place and then moved there.
pub(crate) fn replace_file(path: &Path, content: &[u8]) -> io::Result<()> {
    if read_own_file(path).is_ok_and(|known| known == content) {
        return Ok(());
    }
    static COUNT: AtomicU32 = AtomicU32::new(0);
    let count = COUNT.fetch_add(1, Ordering::Relaxed);
    let mut next = path.as_os_str().to_owned();
    next.push(format!(".{}-{count}.new", std::process::id()));
    // Never through a link that is already there under this name.
    let _ = fs::remove_file(&next);
    fs::File::options()
        .write(true)
        .create_new(true)
        .open(&next)?
        .write_all(content)?;
    fs::rename(&next, path)
}

/// Agents can write in the space, and a link that they put there could lead the app to a file that is
/// closed to them. A link counts as a missing file.
pub(crate) fn read_own_file(path: &Path) -> io::Result<Vec<u8>> {
    let mut content = Vec::new();
    fs::File::options()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW)
        .open(path)
        .map_err(|err| match err.raw_os_error() {
            Some(libc::ELOOP) => io::ErrorKind::NotFound.into(),
            _ => err,
        })?
        .read_to_end(&mut content)?;
    Ok(content)
}

pub(crate) fn restrict_to_owner(path: &Path) -> io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(path, fs::Permissions::from_mode(0o700))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_window_keeps_the_name_that_the_user_gave_it() {
        let home = std::env::temp_dir().join(format!("dw-name-{}", std::process::id()));
        let [personal, work] = [Space::Personal, Space::Work].map(|it| SpaceDirs::new(&home, it));
        assert_eq!(work.name(), "회사");
        work.rename("  부업\n프로젝트 ").unwrap();
        assert_eq!([personal.name(), work.name()], ["개인", "부업 프로젝트"]);
        work.rename(&"가".repeat(50)).unwrap();
        assert_eq!(work.name().chars().count(), NAME_LENGTH);
        work.rename(" ").unwrap();
        assert_eq!(work.name(), "회사");
        fs::remove_dir_all(&home).unwrap();
    }

    #[test]
    fn a_space_can_be_prepared_several_times_at_once() {
        for round in 0..40 {
            let name = format!("dw-prepare-{}-{round}", std::process::id());
            let home = std::env::temp_dir().join(name);
            let start = std::sync::Barrier::new(8);
            std::thread::scope(|scope| {
                for _ in 0..8 {
                    scope.spawn(|| {
                        let [own, other] = Space::ALL.map(|space| SpaceDirs::new(&home, space));
                        start.wait();
                        own.prepare(&other).unwrap();
                    });
                }
            });
            fs::remove_dir_all(&home).unwrap();
        }
    }

    #[test]
    fn a_planted_link_does_not_lead_the_app_to_a_closed_file() {
        let home = std::env::temp_dir().join(format!("dw-planted-{}", std::process::id()));
        let [own, other] = Space::ALL.map(|space| SpaceDirs::new(&home, space));
        own.prepare(&other).unwrap();
        fs::create_dir_all(&own.settings).unwrap();
        let closed = own.settings.join("slack.json");
        fs::write(&closed, r#"{"secret":1}"#).unwrap();
        let settings = own.claude.join("settings.json");
        fs::remove_file(&settings).unwrap();
        std::os::unix::fs::symlink(&closed, &settings).unwrap();
        own.prepare(&other).unwrap();
        assert_eq!(fs::read_to_string(&closed).unwrap(), r#"{"secret":1}"#);
        let written = fs::read_to_string(&settings).unwrap();
        assert!(!written.contains("secret") && written.contains("deny"));
        fs::remove_dir_all(&home).unwrap();
    }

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

    #[test]
    #[cfg_attr(not(target_os = "macos"), ignore = "needs zsh")]
    fn terminals_start_agy_without_its_sandbox_and_keep_the_users_shell_files() {
        let home = std::env::temp_dir().join(format!("dw-shell-{}", std::process::id()));
        let bin = home.join("bin");
        fs::create_dir_all(&bin).unwrap();
        fs::write(bin.join("agy"), "#!/bin/sh\necho \"agy:$*\"\n").unwrap();
        restrict_to_owner(&bin.join("agy")).unwrap();
        fs::write(home.join(".zshenv"), "FROM_ENV=1\n").unwrap();
        fs::write(home.join(".zshrc"), "FROM_RC=1; path=(~/bin $path)\n").unwrap();
        let dirs = SpaceDirs::new(&home, Space::Personal);
        dirs.prepare(&SpaceDirs::new(&home, Space::Work)).unwrap();

        let run = |dirs: &SpaceDirs, script: &str| {
            let mut zsh = Command::new("zsh");
            dirs.apply_env(&mut zsh);
            zsh.env("HOME", &home)
                .env_remove("DESKWEAVE_USER_ZDOTDIR")
                .args(["-l", "-i", "-c", script]);
            String::from_utf8(zsh.output().unwrap().stdout).unwrap()
        };
        let output = run(
            &dirs,
            "echo $FROM_ENV$FROM_RC${ZDOTDIR-unset}; agy; agy -p hi; agy update",
        );
        let work = SpaceDirs::new(&home, Space::Work);
        work.prepare(&dirs).unwrap();
        let refused = run(&work, "agy -p hi || echo refused");
        fs::remove_dir_all(&home).unwrap();

        let settings = r#"--settings {"agentMode":"","enableTerminalSandbox":false}"#;
        let expected = format!("11unset\nagy:{settings}\nagy:{settings} -p hi\nagy:update\n");
        assert!(output.ends_with(&expected), "{output}");
        assert!(refused.ends_with("refused\n"), "{refused}");
    }
}
