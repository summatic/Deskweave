//! Wraps a space's whole process tree so that it cannot open the other space's folders, and can
//! change files in the home folder only inside its own space.
//!
//! Each agent's own settings cover only part of what the agent runs (for example, Claude Code's
//! Bash sandbox skips its Read tool, hooks and MCP servers). Wrapping the terminal server covers
//! every program started in the space's terminals.
//!
//! macOS cannot start a sandbox inside another one, so agents run with their own sandbox off and
//! this one has to limit writes as well.

use std::ffi::OsStr;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::herdr::find_programs;
use crate::space::{Space, SpaceDirs};

/// What ordinary tools have to change outside the space. Folders that hold programs or startup
/// files (`~/.local/bin`, `~/.cargo/bin`, `~/.zshrc`, `~/Library/LaunchAgents`) are left out on
/// purpose: a file planted there would later run without these limits.
const WRITABLE_IN_HOME: &[&str] = &[
    ".cache",
    ".cargo/git",
    ".cargo/registry",
    ".config/herdr",
    ".gemini",
    ".local/share",
    ".local/state",
    ".npm",
    "Library/Application Support",
    "Library/Caches",
    "Library/Keychains",
    "Library/Logs",
    "Library/Preferences",
];

pub struct Guard {
    home: PathBuf,
    writable: Vec<PathBuf>,
    denied: Vec<PathBuf>,
    herdr_dir: PathBuf,
    own_session: PathBuf,
    other_root: PathBuf,
    other_port: u16,
    profile_path: PathBuf,
    /// Antigravity keeps one login per Mac, taken to be the personal one, so the work window must
    /// not start it, whichever program asks. The list holds the real files of every installed copy.
    agy_refused: bool,
    agy: Vec<PathBuf>,
    /// Whether the program ends with the app. The terminals' server must not.
    ends_with_app: bool,
}

impl Guard {
    pub fn new(home: &Path, own: &SpaceDirs, other: &SpaceDirs) -> io::Result<Self> {
        let herdr_dir = herdr_config_dir(home);
        let own_session = herdr_dir.join("sessions").join(own.space.session());
        let other_session = herdr_dir.join("sessions").join(other.space.session());
        for dir in [
            &own.root,
            &own_session,
            &other_session,
            &other.root,
            &other.sync,
            &other.workflows,
        ] {
            fs::create_dir_all(dir)?;
        }
        let profiles = home.join("Deskweave").join("profiles");
        fs::create_dir_all(&profiles)?;
        let home = home.canonicalize()?;
        let mut writable = vec![own.root.canonicalize()?, herdr_dir.canonicalize()?];
        writable.extend(WRITABLE_IN_HOME.iter().map(|path| home.join(path)));
        Ok(Self {
            writable,
            // The kernel compares real paths, so symlinks have to be resolved first.
            denied: vec![
                other.root.canonicalize()?,
                other.sync.canonicalize()?,
                other.workflows.canonicalize()?,
                other_session.canonicalize()?,
            ],
            herdr_dir: herdr_dir.canonicalize()?,
            own_session: own_session.canonicalize()?,
            other_root: other.root.canonicalize()?,
            other_port: other.space.evoroute_port(),
            profile_path: profiles.join(format!("{}.sb", own.space.id())),
            agy_refused: own.space == Space::Work,
            // The installed command may be a link to a file with another name.
            agy: find_programs("agy", &home)
                .iter()
                .filter_map(|path| path.canonicalize().ok())
                .collect(),
            ends_with_app: false,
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

    /// Also lets the program write the space's git directory, which its terminals cannot. The profile
    /// gets a file of its own, so that a terminal starting right now does not pick it up.
    pub fn for_sync(mut self, own: &SpaceDirs) -> io::Result<Self> {
        fs::create_dir_all(&own.sync)?;
        self.writable.push(own.sync.canonicalize()?);
        self.profile_path = self.profile_path.with_extension("sync.sb");
        Ok(self)
    }

    pub fn command(&self, program: impl AsRef<OsStr>) -> io::Result<Command> {
        if cfg!(target_os = "macos") {
            let profile = self.seatbelt_profile();
            // Another program may be starting with this file right now, so it is not emptied first
            // unless something changed.
            if fs::read_to_string(&self.profile_path).ok().as_ref() != Some(&profile) {
                fs::write(&self.profile_path, profile)?;
            }
            let mut command = Command::new("/usr/bin/sandbox-exec");
            command.arg("-f").arg(&self.profile_path).arg(program);
            return Ok(command);
        }
        let mut command = Command::new("bwrap");
        command.args(["--dev-bind", "/", "/", "--ro-bind"]);
        command.arg(&self.home).arg(&self.home);
        for path in &self.writable {
            command.arg("--bind-try").arg(path).arg(path);
        }
        for path in &self.denied {
            command.arg("--tmpfs").arg(path);
        }
        if self.agy_refused {
            for agy in &self.agy {
                command.args(["--ro-bind", "/dev/null"]).arg(agy);
            }
        }
        // Unlike sandbox-exec, bwrap stays as the parent of the program.
        if self.ends_with_app {
            command.arg("--die-with-parent");
        }
        command.arg("--").arg(program);
        Ok(command)
    }

    /// Later rules win. Besides the folder limits, this blocks foreign Herdr servers:
    /// a server outside this profile would run commands on an agent's behalf without the limits.
    /// The same goes for tmux servers (the other space's, and the user's own in /tmp) and for the
    /// other space's Evoroute. Its port cannot be opened from here either, or a program could wait
    /// there for the app to send that space's token.
    fn seatbelt_profile(&self) -> String {
        let mut profile = String::from("(version 1)\n(allow default)\n");
        profile += &format!("(deny file-write* (subpath {}))\n", quote(&self.home));
        for path in &self.writable {
            profile += &format!("(allow file-write* (subpath {}))\n", quote(path));
        }
        profile += &format!(
            "(allow file-write* (regex #\"^{}/\\.(zsh_history|zsh_sessions|zcompdump|bash_history)\"))\n",
            escape_regex(&self.home)
        );
        for path in &self.denied {
            profile += &format!("(deny file-read* file-write* (subpath {}))\n", quote(path));
        }
        profile += &format!(
            "(deny network-outbound (remote unix-socket (subpath {})))\n\
             (allow network-outbound (remote unix-socket (subpath {})))\n",
            quote(&self.herdr_dir),
            quote(&self.own_session)
        );
        profile += &format!(
            "(deny network-outbound (remote unix-socket (subpath {})))\n\
             (deny network-outbound (remote unix-socket (regex #\"^/private/tmp/tmux-\")))\n\
             (deny network-outbound (remote tcp \"localhost:{port}\"))\n\
             (deny network-bind (local tcp \"*:{port}\"))\n",
            quote(&self.other_root),
            port = self.other_port
        );
        // A sandbox may not run setuid programs, and `ps` is one on macOS. Evoroute needs it to tell
        // whether a process is still the one it started. It only prints, and loads no user code.
        profile += "(allow process-exec (literal \"/bin/ps\") (with no-sandbox))\n";
        if self.agy_refused {
            profile += "(deny process-exec* (regex #\"/agy$\"))\n";
            for agy in &self.agy {
                profile += &format!("(deny process-exec* (literal {}))\n", quote(agy));
            }
        }
        profile
    }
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

    #[test]
    fn profile_denies_the_other_space_and_reallows_its_own_socket_last() {
        let guard = Guard {
            home: "/U/a.b".into(),
            writable: vec!["/U/a.b/p".into()],
            denied: vec!["/U/a \"b\"/work".into()],
            herdr_dir: "/U/.config/herdr".into(),
            own_session: "/U/.config/herdr/sessions/p".into(),
            other_root: "/U/work".into(),
            other_port: 7812,
            profile_path: "/unused".into(),
            agy_refused: true,
            agy: vec!["/U/a.b/agy-1".into()],
            ends_with_app: false,
        };
        assert_eq!(
            guard.seatbelt_profile(),
            "(version 1)\n(allow default)\n\
             (deny file-write* (subpath \"/U/a.b\"))\n\
             (allow file-write* (subpath \"/U/a.b/p\"))\n\
             (allow file-write* (regex #\"^/U/a\\.b/\\.(zsh_history|zsh_sessions|zcompdump|bash_history)\"))\n\
             (deny file-read* file-write* (subpath \"/U/a \\\"b\\\"/work\"))\n\
             (deny network-outbound (remote unix-socket (subpath \"/U/.config/herdr\")))\n\
             (allow network-outbound (remote unix-socket (subpath \"/U/.config/herdr/sessions/p\")))\n\
             (deny network-outbound (remote unix-socket (subpath \"/U/work\")))\n\
             (deny network-outbound (remote unix-socket (regex #\"^/private/tmp/tmux-\")))\n\
             (deny network-outbound (remote tcp \"localhost:7812\"))\n\
             (deny network-bind (local tcp \"*:7812\"))\n\
             (allow process-exec (literal \"/bin/ps\") (with no-sandbox))\n\
             (deny process-exec* (regex #\"/agy$\"))\n\
             (deny process-exec* (literal \"/U/a.b/agy-1\"))\n"
        );
    }
}
