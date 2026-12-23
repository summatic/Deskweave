//! Wraps a space's whole process tree so that it cannot open the other space's folders.
//!
//! Each agent's own settings cover only part of what the agent runs (for example, Claude Code's
//! Bash sandbox skips its Read tool, hooks and MCP servers). Wrapping the terminal server covers
//! every program started in the space's terminals.

use std::ffi::OsStr;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::space::SpaceDirs;

pub struct Guard {
    denied: Vec<PathBuf>,
    herdr_dir: PathBuf,
    own_session: PathBuf,
    profile_path: PathBuf,
}

impl Guard {
    pub fn new(home: &Path, own: &SpaceDirs, other: &SpaceDirs) -> io::Result<Self> {
        let herdr_dir = herdr_config_dir(home);
        let own_session = herdr_dir.join("sessions").join(own.space.session());
        let other_session = herdr_dir.join("sessions").join(other.space.session());
        for dir in [&own_session, &other_session, &other.root] {
            fs::create_dir_all(dir)?;
        }
        let profiles = home.join("Deskweave").join("profiles");
        fs::create_dir_all(&profiles)?;
        Ok(Self {
            // The kernel compares real paths, so symlinks have to be resolved first.
            denied: vec![other.root.canonicalize()?, other_session.canonicalize()?],
            herdr_dir: herdr_dir.canonicalize()?,
            own_session: own_session.canonicalize()?,
            profile_path: profiles.join(format!("{}.sb", own.space.id())),
        })
    }

    pub fn command(&self, program: impl AsRef<OsStr>) -> io::Result<Command> {
        if cfg!(target_os = "macos") {
            fs::write(&self.profile_path, self.seatbelt_profile())?;
            let mut command = Command::new("/usr/bin/sandbox-exec");
            command.arg("-f").arg(&self.profile_path).arg(program);
            return Ok(command);
        }
        let mut command = Command::new("bwrap");
        command.args(["--dev-bind", "/", "/"]);
        for path in &self.denied {
            command.arg("--tmpfs").arg(path);
        }
        command.arg("--").arg(program);
        Ok(command)
    }

    /// Later rules win. Everything stays allowed except the other space and foreign Herdr servers:
    /// a server outside this profile would run commands on an agent's behalf without the limits.
    fn seatbelt_profile(&self) -> String {
        let mut profile = String::from("(version 1)\n(allow default)\n");
        for path in &self.denied {
            profile += &format!("(deny file-read* file-write* (subpath {}))\n", quote(path));
        }
        profile += &format!(
            "(deny network-outbound (remote unix-socket (subpath {})))\n\
             (allow network-outbound (remote unix-socket (subpath {})))\n",
            quote(&self.herdr_dir),
            quote(&self.own_session)
        );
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
            denied: vec!["/U/a \"b\"/work".into()],
            herdr_dir: "/U/.config/herdr".into(),
            own_session: "/U/.config/herdr/sessions/p".into(),
            profile_path: "/unused".into(),
        };
        assert_eq!(
            guard.seatbelt_profile(),
            "(version 1)\n(allow default)\n\
             (deny file-read* file-write* (subpath \"/U/a \\\"b\\\"/work\"))\n\
             (deny network-outbound (remote unix-socket (subpath \"/U/.config/herdr\")))\n\
             (allow network-outbound (remote unix-socket (subpath \"/U/.config/herdr/sessions/p\")))\n"
        );
    }
}
