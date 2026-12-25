//! What Evoroute's HTTP address does not offer, done over SSH on the machine it runs on. The user's
//! own SSH settings and keys are used, and nothing here asks for a password.

use std::fs;
use std::io::Write;
use std::path::Path;
use std::process::{Command, Output, Stdio};

use crate::space::Space;

const OPTIONS: [&str; 4] = ["-o", "BatchMode=yes", "-o", "ConnectTimeout=10"];

pub struct Far<'a> {
    pub host: &'a str,
    pub space: Space,
}

impl Far<'_> {
    /// Evoroute stops agents if a registered file changes, so the file stays where it is put.
    pub fn register(&self, name: &str, content: &[u8]) -> Result<(), String> {
        if !is_plain(name) {
            return Err(format!("파일 이름이 올바르지 않습니다: {name}"));
        }
        // A login shell, because a plain SSH command does not have the PATH that finds evoroute.
        let script = format!(
            "\"$SHELL\" -lc 'cd && mkdir -p Deskweave/registered/{space} && \
             cat > Deskweave/registered/{space}/{name} && \
             evoroute workflow add Deskweave/registered/{space}/{name}'",
            space = self.space.id()
        );
        let mut child = Command::new("ssh")
            .args(OPTIONS)
            .args(["--", self.host, &script])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|err| format!("ssh 실행 실패: {err}"))?;
        // If it does not read to the end, its own message says why.
        let _ = child.stdin.take().map(|mut input| input.write_all(content));
        self.done(child.wait_with_output())
            .map_err(|err| format!("{name} 등록 실패({}): {err}", self.host))
    }

    /// Clones a folder of the other machine and replaces what was brought here before.
    pub fn bring(&self, folder: &str, to: &Path) -> Result<(), String> {
        let part = to.with_extension("part");
        let _ = fs::remove_dir_all(&part);
        let cloned = Command::new("git")
            .args(["-c", "core.hooksPath=/dev/null", "clone", "--quiet", "--"])
            .arg(format!("{}:{folder}", self.host))
            .arg(&part)
            .env("GIT_SSH_COMMAND", format!("ssh {}", OPTIONS.join(" ")))
            .env("GIT_TERMINAL_PROMPT", "0")
            .stdin(Stdio::null())
            .output();
        self.done(cloned)
            .and_then(|()| {
                let _ = fs::remove_dir_all(to);
                fs::rename(&part, to).map_err(|err| err.to_string())
            })
            .map_err(|err| format!("결과를 가져오지 못했습니다({}): {err}", self.host))
    }

    fn done(&self, output: std::io::Result<Output>) -> Result<(), String> {
        let output = output.map_err(|err| err.to_string())?;
        if output.status.success() {
            return Ok(());
        }
        Err(String::from_utf8_lossy(&output.stderr).trim().to_string())
    }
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
        ] {
            assert!(!is_host(host), "{host}");
        }
    }
}
