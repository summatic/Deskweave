//! What the app does on another machine, all of it over SSH. The user's own SSH settings and keys are
//! used, and nothing here asks for a password.

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

use crate::space::Space;

/// Whatever the user's SSH settings say about it, a command here is only a command.
const OPTIONS: [&str; 8] = [
    "-o",
    "BatchMode=yes",
    "-o",
    "ConnectTimeout=10",
    "-o",
    "RemoteCommand=none",
    "-o",
    "RequestTTY=no",
];
/// Where programs often are that a login shell does not look for.
const MORE_PATHS: &str = "/opt/homebrew/bin:/usr/local/bin:$HOME/.local/bin";

/// What is on the machine, found out once for each connection.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Found {
    pub home: String,
    path: String,
    pub herdr: Option<String>,
    pub evoroute: Option<String>,
}

#[derive(Clone, Debug)]
pub struct Far {
    pub host: String,
    pub space: Space,
    /// The connection that the app keeps open. Without one, every command makes its own.
    pub socket: Option<PathBuf>,
    /// Shell lines before each command of Evoroute's.
    pub evoroute_env: String,
}

impl Far {
    pub fn ssh(&self) -> Command {
        let mut command = Command::new("ssh");
        command.args(OPTIONS).args(self.shared());
        command
    }

    fn shared(&self) -> Vec<String> {
        let Some(socket) = &self.socket else {
            return Vec::new();
        };
        // As an option and not as `-S`, because `ssh` reads `%` in both.
        let path = socket.to_string_lossy().replace('%', "%%");
        [
            "ControlMaster=no".to_string(),
            format!("ControlPath={path}"),
        ]
        .into_iter()
        .flat_map(|option| ["-o".to_string(), option])
        .collect()
    }

    /// Runs lines for `sh` in a login shell, because a plain SSH command does not have the PATH that
    /// finds what the user installed.
    pub fn login(&self, script: &str) -> Command {
        let script = format!("PATH=\"$PATH:{MORE_PATHS}\"; export PATH; cd; {script}");
        let inner = format!("exec /bin/sh -c {}", quote(&script));
        let mut command = self.ssh();
        command.args(["--", &self.host]);
        command.arg(format!("exec \"$SHELL\" -lc {}", quote(&inner)));
        command
    }

    /// Runs one program at once, without the user's shell files and what they may print.
    pub fn program(&self, found: &Found, words: &[&str]) -> Command {
        let words: Vec<String> = words.iter().map(|word| quote(word)).collect();
        let script = format!(
            "PATH={}; export PATH; exec {}",
            quote(&found.path),
            words.join(" ")
        );
        let mut command = self.ssh();
        command.args(["--", &self.host]);
        command.arg(format!("exec /bin/sh -c {}", quote(&script)));
        command
    }

    pub fn look(&self) -> Result<Found, String> {
        let script = "for name in herdr evoroute; do \
             printf 'DW:%s=%s\\n' \"$name\" \"$(command -v \"$name\")\"; done; \
             printf 'DW:home=%s\\nDW:path=%s\\n' \"$HOME\" \"$PATH\"";
        let answer = output_of(&mut self.login(script))?;
        let mut found = Found::default();
        for line in answer.lines() {
            // The user's shell files can print lines of their own.
            let Some((name, value)) = line.strip_prefix("DW:").and_then(|it| it.split_once('='))
            else {
                continue;
            };
            let program = || value.starts_with('/').then(|| value.to_string());
            match name {
                "home" => found.home = value.to_string(),
                "path" => found.path = value.to_string(),
                "herdr" => found.herdr = program(),
                "evoroute" => found.evoroute = program(),
                _ => {}
            }
        }
        if !found.home.starts_with('/') {
            return Err(format!("{}의 셸이 명령을 실행하지 못했습니다.", self.host));
        }
        Ok(found)
    }

    /// Evoroute stops agents if a registered file changes, so the file stays where it is put.
    pub fn register(&self, name: &str, content: &[u8]) -> Result<(), String> {
        if !is_plain(name) {
            return Err(format!("파일 이름이 올바르지 않습니다: {name}"));
        }
        let script = format!(
            "{env}mkdir -p Deskweave/registered/{space} && \
             cat > Deskweave/registered/{space}/{name} && \
             evoroute workflow add Deskweave/registered/{space}/{name}",
            env = self.evoroute_env,
            space = self.space.id()
        );
        let failed = |err: String| format!("{name} 등록 실패({}): {err}", self.host);
        let mut child = self
            .login(&script)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|err| failed(err.to_string()))?;
        // If it does not read to the end, its own message says why.
        let _ = child.stdin.take().map(|mut input| input.write_all(content));
        said(child.wait_with_output()).map(drop).map_err(failed)
    }

    /// Clones a folder of the other machine and replaces what was brought here before.
    pub fn bring(&self, folder: &str, to: &Path) -> Result<(), String> {
        let part = to.with_extension("part");
        let _ = fs::remove_dir_all(&part);
        let options = OPTIONS.map(str::to_string).into_iter().chain(self.shared());
        let ssh: Vec<String> = options.map(|option| quote(&option)).collect();
        let cloned = Command::new("git")
            .args(["-c", "core.hooksPath=/dev/null", "clone", "--quiet", "--"])
            .arg(format!("{}:{folder}", self.host))
            .arg(&part)
            .env("GIT_SSH_COMMAND", format!("ssh {}", ssh.join(" ")))
            .env("GIT_TERMINAL_PROMPT", "0")
            .stdin(Stdio::null())
            .output();
        said(cloned)
            .and_then(|_| {
                let _ = fs::remove_dir_all(to);
                fs::rename(&part, to).map_err(|err| err.to_string())
            })
            .map_err(|err| format!("결과를 가져오지 못했습니다({}): {err}", self.host))
    }
}

/// What a command printed, or its own message if it failed.
pub fn output_of(command: &mut Command) -> Result<String, String> {
    said(command.stdin(Stdio::null()).output())
}

fn said(output: std::io::Result<Output>) -> Result<String, String> {
    let output = output.map_err(|err| err.to_string())?;
    if output.status.success() {
        return Ok(String::from_utf8_lossy(&output.stdout).into_owned());
    }
    Err(String::from_utf8_lossy(&output.stderr).trim().to_string())
}

/// One word for `sh`.
pub fn quote(word: &str) -> String {
    format!("'{}'", word.replace('\'', r"'\''"))
}

/// It must not be read as an option or as part of a command.
pub fn is_host(host: &str) -> bool {
    !host.starts_with('-') && is_plain(&host.replacen('@', "", 1))
}

fn is_plain(text: &str) -> bool {
    let plain = |c: char| c.is_ascii_alphanumeric() || "._-".contains(c);
    !text.is_empty() && text.chars().all(plain)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_host_is_a_name_and_nothing_else() {
        for host in ["studio", "me@studio.local", "10.0.0.2"] {
            assert!(is_host(host), "{host}");
        }
        for host in [
            "",
            "-oProxyCommand=x",
            "a b",
            "a;b",
            "a@b@c",
            "a:b",
            "ext::sh",
            "a/b",
        ] {
            assert!(!is_host(host), "{host}");
        }
    }

    #[test]
    fn a_word_stays_one_word_in_a_shell() {
        let word = "it's $HOME `x` \"y\"\n%";
        let nested = format!(
            "exec /bin/sh -c {}",
            quote(&format!("printf %s {}", quote(word)))
        );
        let output = Command::new("sh").args(["-c", &nested]).output().unwrap();
        assert_eq!(String::from_utf8(output.stdout).unwrap(), word);
    }
}
