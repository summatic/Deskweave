//! Asks a signed-in agent for one answer in a fixed format. The secretary and the lead work this
//! way: each call gets everything it needs from the app's records and leaves nothing behind.

use std::fs;
use std::io::{self, Read, Write};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use serde::de::DeserializeOwned;
use serde_json::{json, Value};

use crate::accounts;
use crate::evoroute::Agent;
use crate::guard::Guard;
use crate::space::{Space, SpaceDirs};
use crate::workflows::Choice;

/// An answer that breaks the app's rules goes back this many times in total, with the reason.
const TRIES: usize = 2;
const POLL: Duration = Duration::from_millis(50);

pub struct Request<'a> {
    pub choice: &'a Choice,
    /// What the agent is, and the rules it follows.
    pub role: &'a str,
    pub prompt: String,
    /// JSON Schema of the answer.
    pub schema: Value,
    /// The only folder the agent can read.
    pub folder: &'a Path,
    pub timeout: Duration,
    /// Set from outside to end the call early.
    pub stopped: &'a AtomicBool,
}

pub struct Caller {
    home: PathBuf,
    own: SpaceDirs,
    other: SpaceDirs,
}

impl Caller {
    pub fn new(home: &Path, space: Space) -> Self {
        Self {
            home: home.to_path_buf(),
            own: SpaceDirs::new(home, space),
            other: SpaceDirs::new(home, space.other()),
        }
    }

    /// Returns the answer once `check` accepts it.
    pub fn ask<T: DeserializeOwned>(
        &self,
        request: &Request,
        check: impl Fn(&T) -> Result<(), String>,
    ) -> Result<T, String> {
        let mut prompt = request.prompt.clone();
        let mut problem = String::new();
        for _ in 0..TRIES {
            let answer = self.once(request, &prompt)?;
            let checked = serde_json::from_value::<T>(answer.clone())
                .map_err(|err| err.to_string())
                .and_then(|value| check(&value).map(|()| value));
            match checked {
                Ok(value) => return Ok(value),
                Err(reason) => problem = reason,
            }
            prompt = format!(
                "{}\n\n# 돌려받은 답\n앱이 아래 답을 받지 않았습니다. 이유: {problem}\n이유를 고친 전체 답을 다시 내세요.\n{answer}",
                request.prompt
            );
        }
        Err(format!(
            "정해진 형식에 맞는 답을 받지 못했습니다. {problem}"
        ))
    }

    fn once(&self, request: &Request, prompt: &str) -> Result<Value, String> {
        // The only one that can be held to a format and kept from changing files here.
        if request.choice.agent != Agent::Claude {
            return Err("비서와 리드는 아직 Claude Code만 맡을 수 있습니다.".into());
        }
        let failed = |err: io::Error| format!("Claude Code를 실행하지 못했습니다: {err}");
        let path = accounts::login_path(&self.own)?;
        let program = std::env::split_paths(&path)
            .map(|dir| dir.join("claude"))
            .find(|file| file.is_file())
            .ok_or("Claude Code를 찾지 못했습니다. 먼저 설치해 주세요.")?;
        let mut command = Guard::new(&self.home, &self.own, &self.other)
            .map(Guard::for_accounts)
            .and_then(|guard| guard.command(program))
            .map_err(failed)?;
        self.own.apply_env(&mut command);
        command
            .env("PATH", path)
            .args(["-p", "--output-format", "json", "--no-session-persistence"])
            // Nothing of the user's or the project's own setup runs or adds instructions.
            .args(["--setting-sources", "", "--strict-mcp-config"])
            .args(["--disable-slash-commands", "--tools", "Read,Glob,Grep"])
            // Reading in `folder` needs no permission. Anything else would, and is refused.
            .args(["--permission-mode", "dontAsk"])
            .args(["--permission-prompts", "none"])
            .args(["--settings", &self.settings().to_string()])
            .args(["--system-prompt", request.role])
            .args(["--json-schema", &request.schema.to_string()]);
        for (option, value) in [
            ("--model", &request.choice.model),
            ("--effort", &request.choice.effort),
        ] {
            if !value.trim().is_empty() {
                command.args([option, value.trim()]);
            }
        }
        let mut child = command
            .current_dir(request.folder)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            // So that everything it started can be ended with it.
            .process_group(0)
            .spawn()
            .map_err(failed)?;
        let stdout = read(child.stdout.take());
        let stderr = read(child.stderr.take());
        let mut stdin = child.stdin.take().expect("stdin is piped");
        let text = prompt.to_string();
        // An agent that has already quit shows up in its output.
        thread::spawn(move || stdin.write_all(text.as_bytes()));

        let deadline = Instant::now() + request.timeout;
        let ended = loop {
            if child.try_wait().map_err(failed)?.is_some() {
                break Ok(());
            }
            if request.stopped.load(Ordering::Relaxed) {
                break Err("중단했습니다.".to_string());
            }
            if Instant::now() >= deadline {
                let minutes = request.timeout.as_secs().div_ceil(60);
                break Err(format!("{minutes}분 안에 답이 없어 멈췄습니다."));
            }
            thread::sleep(POLL);
        };
        if let Err(reason) = ended {
            end(&mut child);
            return Err(reason);
        }
        let stdout = stdout.join().unwrap_or_default();
        let stderr = stderr.join().unwrap_or_default();
        answer(&stdout, &stderr)
    }

    /// The accounts' folder can hold logins, and no answer needs them.
    fn settings(&self) -> Value {
        let accounts = self.own.root.join("accounts");
        // `//` marks an absolute path in Claude Code permission rules.
        json!({ "permissions": { "deny": [
            format!("Read(/{}/**)", accounts.display()),
            format!("Read(/{}/.token)", self.own.evoroute.display()),
        ] } })
    }
}

fn read(pipe: Option<impl Read + Send + 'static>) -> thread::JoinHandle<String> {
    let mut pipe = pipe.expect("the output is piped");
    thread::spawn(move || {
        let mut bytes = Vec::new();
        let _ = pipe.read_to_end(&mut bytes);
        String::from_utf8_lossy(&bytes).into_owned()
    })
}

fn end(child: &mut Child) {
    // SAFETY: the process has not been waited for, so its ID, also that of its group, is still its own.
    unsafe { libc::kill(-(child.id() as libc::pid_t), libc::SIGKILL) };
    let _ = child.wait();
}

/// Claude Code calls a failed sign-in a "success" too, so `is_error` counts.
fn answer(stdout: &str, stderr: &str) -> Result<Value, String> {
    let result = stdout
        .lines()
        .rev()
        .filter_map(|line| serde_json::from_str::<Value>(line).ok())
        .find(|line| line["type"] == "result");
    let Some(result) = result else {
        let reason = accounts::last_line(stderr);
        return Err(format!("Claude Code가 답하지 않고 끝났습니다. {reason}"));
    };
    if result["is_error"] == false && result["structured_output"].is_object() {
        return Ok(result["structured_output"].clone());
    }
    let reason = result["result"].as_str().unwrap_or_default().trim();
    if result["is_error"] == false {
        return Err("Claude Code가 정해진 형식으로 답하지 않았습니다.".into());
    }
    let subtype = result["subtype"].as_str().unwrap_or_default();
    Err(format!(
        "Claude Code 오류: {}",
        if reason.is_empty() { subtype } else { reason }
    ))
}

/// Cuts a long text and says so, because an agent must not take a part for the whole.
pub fn shortened(text: &str, most: usize) -> String {
    let length = text.chars().count();
    if length <= most {
        return text.to_string();
    }
    let kept: String = text.chars().take(most).collect();
    format!("{kept}\n[앱이 뒤의 {}자를 뺐습니다]", length - most)
}

/// The folder if it is there, or else the space's own.
pub fn readable(folder: &str, dirs: &SpaceDirs) -> PathBuf {
    fs::canonicalize(folder)
        .ok()
        .filter(|path| path.is_dir())
        .unwrap_or_else(|| dirs.root.clone())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_an_answer_in_the_format_counts() {
        // What Claude Code 2.1.357 prints, shortened.
        let good = r#"{"type":"result","subtype":"success","is_error":false,"result":"{\"reply\":\"a\"}","structured_output":{"reply":"a"}}"#;
        assert_eq!(answer(good, "").unwrap(), json!({ "reply": "a" }));
        let plain = r#"{"type":"result","subtype":"success","is_error":false,"result":"a"}"#;
        assert!(answer(plain, "").is_err());
        let signed_out =
            r#"{"type":"result","subtype":"success","is_error":true,"result":"Not logged in"}"#;
        assert!(answer(signed_out, "")
            .unwrap_err()
            .contains("Not logged in"));
        assert!(answer("", "a\nboom\n").unwrap_err().contains("boom"));
    }

    #[test]
    fn a_cut_text_says_so() {
        assert_eq!(shortened("가나다", 3), "가나다");
        assert_eq!(
            shortened("가나다라", 3),
            "가나다\n[앱이 뒤의 1자를 뺐습니다]"
        );
    }
}
