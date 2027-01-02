//! Wraps a space's whole process tree so that it cannot open the other space's folders, and can
//! change files in the home folder only inside its own space.
//!
//! Each agent's own settings cover only part of what the agent runs (for example, Claude Code's
//! Bash sandbox skips its Read tool, hooks and MCP servers). Wrapping the terminal server covers
//! every program started in the space's terminals.
//!
//! macOS cannot start a sandbox inside another one, so agents run with their own sandbox off and
//! this one has to limit writes as well.
//!
//! The app's records and settings and the spaces' Evoroute are closed to all of these programs, also
//! to those of the same space: whoever can write them can approve its own work. Evoroute itself needs
//! its folder and port, so it gets a guard of its own, `for_engine`, and starts every agent through a
//! launcher that puts the agent under the limits above. The virtual device with the user's KakaoTalk is
//! closed to all of them for the same reason.

use std::ffi::{OsStr, OsString};
use std::fs;
use std::io;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::device::sdk::closed_to_agents;
use crate::evoroute;
use crate::herdr::find_programs;
use crate::network;
use crate::space::{replace_file, Space, SpaceDirs};

/// What ordinary tools have to change outside the space. Folders that hold programs or startup
/// files (`~/.local/bin`, `~/.cargo/bin`, `~/.zshrc`, `~/Library/LaunchAgents`) are left out on
/// purpose: a file planted there would later run without these limits. So are the package caches
/// (`~/.cache`, `~/.npm`, `~/.cargo`): each space has its own, see `SpaceDirs::caches`.
const WRITABLE_IN_HOME: &[&str] = &[
    ".gemini",
    ".local/share",
    ".local/state",
    "Library/Application Support",
    "Library/Caches",
    "Library/Keychains",
    "Library/Logs",
    "Library/Preferences",
];

pub struct Guard {
    home: PathBuf,
    writable: Vec<PathBuf>,
    /// A second brain that the user chose, if it can be written. Notes apps keep plugins in hidden
    /// folders there, and Git its hooks, which later run without these limits. So what is hidden in it
    /// can only be read.
    notes: Option<PathBuf>,
    /// Folders and files.
    denied: Vec<PathBuf>,
    /// Inside a denied folder, but open.
    reopened: Vec<PathBuf>,
    herdr_dir: PathBuf,
    own_session: PathBuf,
    /// Folders whose sockets this space may not use.
    closed_sockets: Vec<PathBuf>,
    closed_ports: Vec<u16>,
    profile_path: PathBuf,
    /// Antigravity keeps one login per Mac, taken to be the personal one, so the work window must
    /// not start it, whichever program asks. The list holds the real files of every installed copy.
    agy_refused: bool,
    agy: Vec<PathBuf>,
    /// Whether the program ends with the app. The terminals' server must not.
    ends_with_app: bool,
    /// Whether this is for the space's Evoroute, which may start programs under the agents' limits.
    is_engine: bool,
    /// Whether the program can change nothing but `writable`, also outside the home folder.
    only_reads: bool,
}

impl Guard {
    pub fn new(home: &Path, own: &SpaceDirs, other: &SpaceDirs) -> io::Result<Self> {
        let herdr_dir = herdr_config_dir(home);
        let own_session = herdr_dir.join("sessions").join(own.space.session());
        let other_session = herdr_dir.join("sessions").join(other.space.session());
        let denied = [
            &other.root,
            &other.sync,
            &other.workflows,
            &other.attachments,
            &other_session,
            &other.records,
            &other.settings,
            &other.engine,
            &other.browser,
            &own.records,
            &own.settings,
            &own.engine,
            &own.browser,
        ];
        let open = [&own.root, &own_session, &own.copies, &own.engine_run];
        for dir in denied.into_iter().chain(open) {
            fs::create_dir_all(dir)?;
        }
        let profiles = home.join("Deskweave").join("profiles");
        fs::create_dir_all(&profiles)?;
        let home = home.canonicalize()?;
        // The kernel compares real paths, so symlinks have to be resolved first.
        let mut denied = denied
            .into_iter()
            .map(|path| path.canonicalize())
            .collect::<io::Result<Vec<_>>>()?;
        let mut closed_ports = Space::ALL.map(Space::evoroute_port).to_vec();
        closed_ports.extend(Space::ALL.map(Space::far_port));
        closed_ports.push(other.space.browser_port());
        for (port, token_file) in evoroute::remotes(&home).map_err(io::Error::other)? {
            // Without the file there is no token to keep.
            denied.extend(token_file.canonicalize());
            closed_ports.push(port);
        }
        let mut closed_sockets = vec![
            other.root.canonicalize()?,
            other.engine.canonicalize()?,
            own.engine.canonicalize()?,
        ];
        // Whoever can drive the device can send messages in the user's name without asking.
        let device = closed_to_agents(&home);
        for folder in device.folders {
            fs::create_dir_all(&folder)?;
            let folder = folder.canonicalize()?;
            closed_sockets.push(folder.clone());
            denied.push(folder);
        }
        denied.extend(device.files.iter().flat_map(|file| file.canonicalize()));
        closed_ports.extend(device.ports);
        let copies = own.copies.canonicalize()?;
        let mut writable = vec![own.root.canonicalize()?, own_session.canonicalize()?];
        // A chosen folder is kept with its real path. Agents could put a link in its place, which must
        // not open what it leads to. One that is missing now can come back while the program runs.
        let notes = (own.has_chosen_brain()
            && own.brain.canonicalize().is_ok_and(|it| it == own.brain))
        .then(|| own.brain.clone());
        writable.extend(notes.clone());
        if other.has_chosen_brain() {
            denied.push(other.brain.clone());
        }
        writable.extend(WRITABLE_IN_HOME.iter().map(|path| home.join(path)));
        Ok(Self {
            writable,
            notes,
            denied,
            reopened: vec![copies],
            herdr_dir: herdr_dir.canonicalize()?,
            own_session: own_session.canonicalize()?,
            closed_sockets,
            closed_ports,
            profile_path: profiles.join(format!("{}.sb", own.space.id())),
            agy_refused: own.space == Space::Work,
            // The installed command may be a link to a file with another name.
            agy: find_programs("agy", &home)
                .iter()
                .filter_map(|path| path.canonicalize().ok())
                .collect(),
            ends_with_app: false,
            is_engine: false,
            only_reads: false,
            home,
        })
    }

    /// For the short commands that sign agents in and out. The profile gets a file of its own, as
    /// in `for_sync`.
    pub fn for_accounts(mut self) -> Self {
        self.profile_path = self.profile_path.with_extension("accounts.sb");
        self.ends_with_app = true;
        self
    }

    /// For an agent that must not change files, whatever its own settings say. It can write only
    /// `state`, where it keeps its login.
    pub fn for_reading(mut self, state: &Path) -> io::Result<Self> {
        self.writable = vec![state.canonicalize()?];
        self.notes = None;
        self.profile_path = self.profile_path.with_extension("reading.sb");
        self.ends_with_app = true;
        self.only_reads = true;
        Ok(self)
    }

    /// For the browser that agents use through the app. It opens pages that nobody has checked, so it
    /// changes nothing. `cookies` is the one part of the app's own folder that it can read. It ends by
    /// itself when the app no longer writes to it.
    pub fn for_browser(mut self, cookies: &Path) -> io::Result<Self> {
        self.writable.clear();
        self.notes = None;
        self.reopened = vec![cookies.canonicalize()?];
        self.profile_path = self.profile_path.with_extension("browser.sb");
        self.only_reads = true;
        Ok(self)
    }

    /// Ports of this Mac that agents must not reach, for a program that cannot run under the guard.
    pub fn closed_ports(&self) -> &[u16] {
        &self.closed_ports
    }

    /// Also lets the program write the space's git directory, which its terminals cannot, and the hidden
    /// files of the second brain, which are synced too. The profile
    /// gets a file of its own, so that a terminal starting right now does not pick it up.
    pub fn for_sync(mut self, own: &SpaceDirs) -> io::Result<Self> {
        fs::create_dir_all(&own.sync)?;
        self.writable.push(own.sync.canonicalize()?);
        self.notes = None;
        self.profile_path = self.profile_path.with_extension("sync.sb");
        Ok(self)
    }

    /// For the git that holds the token which can push. `folder` is a part of the app's own settings,
    /// where no agent can plant a hook or a setting for it.
    pub fn for_push(mut self, folder: &Path) -> io::Result<Self> {
        self.reopened.push(folder.canonicalize()?);
        self.profile_path = self.profile_path.with_extension("push.sb");
        Ok(self)
    }

    /// For the space's Evoroute, which has a folder and a port that its agents must not reach. Also
    /// returns the launcher that it has to start them with.
    pub fn for_engine(mut self, own: &SpaceDirs) -> io::Result<(Self, PathBuf)> {
        let agents = self.profile_path.with_extension("agents.sb");
        let launcher = agents.with_extension("sh");
        let words: Vec<String> = self
            .wrapper(&agents)?
            .iter()
            .map(|word| shell_quote(word))
            .collect();
        // Evoroute hands on only the variables that it knows.
        let proxy = network::proxy_env(&own.home).into_iter();
        let variables: String = own
            .caches()
            .into_iter()
            .map(|(name, path)| (name, path.into_os_string()))
            .chain(proxy.map(|(name, value)| (name, value.into())))
            .map(|(name, value)| format!("export {name}={}\n", shell_quote(&value)))
            .collect();
        let script = format!(
            "#!/bin/sh\n# Written by Deskweave.\n{variables}exec {} \"$@\"\n",
            words.join(" ")
        );
        replace_file(&launcher, script.as_bytes())?;
        fs::set_permissions(&launcher, fs::Permissions::from_mode(0o755))?;
        let launcher = launcher.canonicalize()?;

        let engine = own.engine.canonicalize()?;
        self.denied.retain(|path| *path != engine);
        self.reopened.clear();
        self.closed_sockets.retain(|path| *path != engine);
        let port = own.space.evoroute_port();
        self.closed_ports.retain(|closed| *closed != port);
        self.writable.push(engine);
        self.profile_path = self.profile_path.with_extension("engine.sb");
        self.is_engine = true;
        Ok((self, launcher))
    }

    pub fn command(&self, program: impl AsRef<OsStr>) -> io::Result<Command> {
        let wrapper = self.wrapper(&self.profile_path)?;
        let mut command = Command::new(&wrapper[0]);
        command.args(&wrapper[1..]).arg(program);
        Ok(command)
    }

    /// What to put before a command so that it runs under these limits.
    fn wrapper(&self, profile_path: &Path) -> io::Result<Vec<OsString>> {
        if cfg!(target_os = "macos") {
            replace_file(profile_path, self.seatbelt_profile().as_bytes())?;
            return Ok(vec![
                "/usr/bin/sandbox-exec".into(),
                "-f".into(),
                profile_path.into(),
            ]);
        }
        let all: &[&str] = if self.only_reads {
            &["bwrap", "--ro-bind", "/", "/", "--dev-bind", "/dev", "/dev"]
        } else {
            &["bwrap", "--dev-bind", "/", "/"]
        };
        let mut words: Vec<OsString> = all.iter().map(OsString::from).collect();
        words.push("--ro-bind".into());
        words.extend([self.home.clone().into(), self.home.clone().into()]);
        let mut add = |option: &str, paths: &[&Path]| {
            words.push(option.into());
            words.extend(paths.iter().map(OsString::from));
        };
        for path in &self.writable {
            add("--bind-try", &[path, path]);
        }
        // It knows no patterns, so new hidden folders are refused on macOS only.
        for entry in self.notes.iter().flat_map(fs::read_dir).flatten().flatten() {
            if entry.file_name().as_encoded_bytes().starts_with(b".") {
                add("--ro-bind-try", &[&entry.path(), &entry.path()]);
            }
        }
        for path in &self.denied {
            if path.is_dir() {
                add("--tmpfs", &[path]);
            } else if path.exists() {
                add("--ro-bind", &[Path::new("/dev/null"), path]);
            }
        }
        for path in &self.reopened {
            let bind = if self.only_reads {
                "--ro-bind"
            } else {
                "--bind"
            };
            add(bind, &[path, path]);
        }
        // Not before: the folders above are made inside these.
        for path in self.denied.iter().filter(|path| path.is_dir()) {
            add("--remount-ro", &[path]);
        }
        if self.agy_refused {
            for agy in &self.agy {
                add("--ro-bind", &[Path::new("/dev/null"), agy]);
            }
        }
        // Unlike sandbox-exec, bwrap stays as the parent of the program.
        if self.ends_with_app {
            add("--die-with-parent", &[]);
        }
        add("--", &[]);
        Ok(words)
    }

    /// Later rules win. Besides the folder limits, this blocks foreign Herdr servers:
    /// a server outside this profile would run commands on an agent's behalf without the limits.
    /// The same goes for tmux servers (the other space's, Evoroute's, and the user's own in /tmp) and
    /// for each Evoroute. Their ports cannot be opened from here either, or a program could wait
    /// there for the app to send the token.
    fn seatbelt_profile(&self) -> String {
        let mut profile = String::from("(version 1)\n(allow default)\n");
        if self.only_reads {
            profile += "(deny file-write*)\n(allow file-write* (subpath \"/dev\"))\n";
        } else {
            profile += &format!("(deny file-write* (subpath {}))\n", quote(&self.home));
        }
        for path in &self.writable {
            profile += &format!("(allow file-write* (subpath {}))\n", quote(path));
        }
        if let Some(notes) = &self.notes {
            // `brain::check` refuses hidden folders, so the way to this one has none.
            profile += &format!(
                "(deny file-write* (require-all (subpath {}) (regex #\"/\\.\")))\n",
                quote(notes)
            );
        }
        if !self.only_reads {
            profile += &format!(
                "(allow file-write* (regex #\"^{}/\\.(zsh_history|zsh_sessions|zcompdump|bash_history)\"))\n",
                escape_regex(&self.home)
            );
        }
        for path in &self.denied {
            // For a file, `subpath` is the file itself.
            profile += &format!("(deny file-read* file-write* (subpath {}))\n", quote(path));
        }
        for path in &self.reopened {
            let what = if self.only_reads {
                "file-read*"
            } else {
                "file-read* file-write*"
            };
            profile += &format!("(allow {what} (subpath {}))\n", quote(path));
            // Programs look at each folder on the way to resolve a path.
            for parent in path.ancestors().skip(1) {
                if self.denied.iter().any(|denied| parent.starts_with(denied)) {
                    profile += &format!("(allow file-read-metadata (literal {}))\n", quote(parent));
                }
            }
        }
        profile += &format!(
            "(deny network-outbound (remote unix-socket (subpath {})))\n\
             (allow network-outbound (remote unix-socket (subpath {})))\n",
            quote(&self.herdr_dir),
            quote(&self.own_session)
        );
        for path in &self.closed_sockets {
            profile += &format!(
                "(deny network-outbound (remote unix-socket (subpath {})))\n",
                quote(path)
            );
        }
        profile +=
            "(deny network-outbound (remote unix-socket (regex #\"^/private/tmp/tmux-\")))\n";
        for port in &self.closed_ports {
            profile += &format!(
                "(deny network-outbound (remote tcp \"localhost:{port}\"))\n\
                 (deny network-bind (local tcp \"*:{port}\"))\n"
            );
        }
        // A sandbox may not run setuid programs, and `ps` is one on macOS. Evoroute needs it to tell
        // whether a process is still the one it started. It only prints, and loads no user code.
        profile += "(allow process-exec (literal \"/bin/ps\") (with no-sandbox))\n";
        profile += if self.is_engine {
            // macOS cannot start a sandbox inside another one, so the launcher has to leave this one
            // to start the agents' own. Only Evoroute's own code runs here, never an agent.
            "(allow process-exec (literal \"/usr/bin/sandbox-exec\") (with no-sandbox))\n"
        } else {
            // Ways to have a program outside this sandbox act for one inside it: starting an app or a
            // job through macOS, scripting an app, and a signal that opens Node's debugger in Evoroute.
            "(deny lsopen)\n(deny job-creation)\n(deny appleevent-send)\n\
             (deny signal)\n(allow signal (target same-sandbox))\n\
             (deny mach-priv-task-port)\n(allow mach-priv-task-port (target same-sandbox))\n"
        };
        if self.agy_refused {
            profile += "(deny process-exec* (regex #\"/agy$\"))\n";
            for agy in &self.agy {
                profile += &format!("(deny process-exec* (literal {}))\n", quote(agy));
            }
        }
        profile
    }
}

fn shell_quote(word: &OsStr) -> String {
    format!("'{}'", word.to_string_lossy().replace('\'', r"'\''"))
}

fn quote(path: &Path) -> String {
    let escaped = path
        .to_string_lossy()
        .replace('\\', "\\\\")
        .replace('"', "\\\"");
    format!("\"{escaped}\"")
}

fn escape_regex(path: &Path) -> String {
    path.to_string_lossy()
        .chars()
        .flat_map(|c| {
            let escape = !c.is_alphanumeric() && !"/-_ ".contains(c);
            escape.then_some('\\').into_iter().chain([c])
        })
        .collect()
}

fn herdr_config_dir(home: &Path) -> PathBuf {
    std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| home.join(".config"))
        .join("herdr")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn guard() -> Guard {
        Guard {
            home: "/U/a.b".into(),
            writable: vec!["/U/a.b/p".into()],
            notes: Some("/U/a.b/n".into()),
            denied: vec!["/U/a \"b\"/work".into(), "/U/engine/p".into()],
            reopened: vec!["/U/engine/p/evoroute/work".into()],
            herdr_dir: "/U/.config/herdr".into(),
            own_session: "/U/.config/herdr/sessions/p".into(),
            closed_sockets: vec!["/U/work".into()],
            closed_ports: vec![7811, 7812],
            profile_path: "/unused".into(),
            agy_refused: true,
            agy: vec!["/U/a.b/agy-1".into()],
            ends_with_app: false,
            is_engine: false,
            only_reads: false,
        }
    }

    #[test]
    fn profile_closes_folders_before_it_opens_what_is_inside_them() {
        assert_eq!(
            guard().seatbelt_profile(),
            "(version 1)\n(allow default)\n\
             (deny file-write* (subpath \"/U/a.b\"))\n\
             (allow file-write* (subpath \"/U/a.b/p\"))\n\
             (deny file-write* (require-all (subpath \"/U/a.b/n\") (regex #\"/\\.\")))\n\
             (allow file-write* (regex #\"^/U/a\\.b/\\.(zsh_history|zsh_sessions|zcompdump|bash_history)\"))\n\
             (deny file-read* file-write* (subpath \"/U/a \\\"b\\\"/work\"))\n\
             (deny file-read* file-write* (subpath \"/U/engine/p\"))\n\
             (allow file-read* file-write* (subpath \"/U/engine/p/evoroute/work\"))\n\
             (allow file-read-metadata (literal \"/U/engine/p/evoroute\"))\n\
             (allow file-read-metadata (literal \"/U/engine/p\"))\n\
             (deny network-outbound (remote unix-socket (subpath \"/U/.config/herdr\")))\n\
             (allow network-outbound (remote unix-socket (subpath \"/U/.config/herdr/sessions/p\")))\n\
             (deny network-outbound (remote unix-socket (subpath \"/U/work\")))\n\
             (deny network-outbound (remote unix-socket (regex #\"^/private/tmp/tmux-\")))\n\
             (deny network-outbound (remote tcp \"localhost:7811\"))\n\
             (deny network-bind (local tcp \"*:7811\"))\n\
             (deny network-outbound (remote tcp \"localhost:7812\"))\n\
             (deny network-bind (local tcp \"*:7812\"))\n\
             (allow process-exec (literal \"/bin/ps\") (with no-sandbox))\n\
             (deny lsopen)\n(deny job-creation)\n(deny appleevent-send)\n\
             (deny signal)\n(allow signal (target same-sandbox))\n\
             (deny mach-priv-task-port)\n(allow mach-priv-task-port (target same-sandbox))\n\
             (deny process-exec* (regex #\"/agy$\"))\n\
             (deny process-exec* (literal \"/U/a.b/agy-1\"))\n"
        );
    }

    #[test]
    fn a_program_that_only_reads_writes_its_state_and_nothing_else() {
        let mut reading = guard();
        reading.only_reads = true;
        let profile = reading.seatbelt_profile();
        let allowed: Vec<&str> = profile
            .lines()
            .filter(|line| line.starts_with("(allow") && line.contains("file-write*"))
            .collect();
        assert_eq!(
            allowed,
            [
                "(allow file-write* (subpath \"/dev\"))",
                "(allow file-write* (subpath \"/U/a.b/p\"))"
            ]
        );
        assert!(profile.contains("(deny file-write*)\n"));
    }

    #[test]
    fn only_evoroute_may_leave_its_sandbox() {
        let rule = "(allow process-exec (literal \"/usr/bin/sandbox-exec\") (with no-sandbox))\n";
        assert!(!guard().seatbelt_profile().contains(rule));
        let mut engine = guard();
        engine.is_engine = true;
        assert!(engine.seatbelt_profile().contains(rule));
    }
}
