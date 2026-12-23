//! Reads which account each agent uses and how much of its plan is used up, by asking the agents
//! themselves. The app never touches their tokens.

use std::io::{BufRead, BufReader, Write};
use std::process::{Command, Stdio};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::thread;
use std::time::{Duration, Instant};

use serde::Serialize;
use serde_json::{json, Value};

use crate::space::SpaceDirs;

const TIMEOUT: Duration = Duration::from_secs(20);
const EXIT_TIMEOUT: Duration = Duration::from_secs(2);
/// Printed by the script when the agent is about to read its input.
const READY: &str = "__deskweave_ready__";
const ENV: &str = "__deskweave_env__";

/// The agents' own answers, unchanged. src/accounts.ts picks out what to show.
#[derive(Debug, Serialize)]
pub struct AccountStatus {
    pub claude: Claude,
    pub codex: Codex,
    pub warnings: Vec<String>,
}

#[derive(Debug, Default, Serialize)]
pub struct Claude {
    pub installed: bool,
    /// `claude auth status --json`
    pub auth: Option<Value>,
    /// The answer to `get_usage`, which Claude Code still calls experimental.
    pub usage: Option<Value>,
    pub error: Option<String>,
}

#[derive(Debug, Default, Serialize)]
pub struct Codex {
    pub installed: bool,
    /// `account/read`
    pub account: Option<Value>,
    /// `account/rateLimits/read`
    pub limits: Option<Value>,
    pub error: Option<String>,
}

/// The space has to be prepared, because its shell startup file leads to the user's own.
pub fn status(dirs: &SpaceDirs) -> AccountStatus {
    let (claude, codex) = thread::scope(|scope| {
        let codex = scope.spawn(|| read_codex(dirs));
        (read_claude(dirs), codex.join().expect("no panic"))
    });
    let (claude, warnings) = claude;
    AccountStatus {
        claude,
        codex,
        warnings,
    }
}

/// Asks for the usage in stream mode, which needs no model call. Settings, hooks and MCP servers are
/// left out, so that a check in the background runs nothing of the user's.
fn read_claude(dirs: &SpaceDirs) -> (Claude, Vec<String>) {
    let script = format!(
        "printf '\\n{ENV}%s\\n' \"$CLAUDE_CONFIG_DIR\" \"$CODEX_HOME\" \
         \"${{ANTHROPIC_API_KEY:+set}}${{ANTHROPIC_AUTH_TOKEN:+set}}\" \"${{OPENAI_API_KEY:+set}}\"; \
         command -v claude >/dev/null || exit 0; \
         claude auth status --json 2>/dev/null </dev/null; \
         printf '\\n{READY}\\n'; \
         claude -p --input-format stream-json --output-format stream-json --verbose \
         --no-session-persistence --strict-mcp-config --setting-sources '' 2>/dev/null"
    );
    let request = json!({
        "type": "control_request",
        "request_id": "usage",
        "request": { "subtype": "get_usage", "skip_behaviors": true },
    });
    let talk = ask(shell(dirs, &script), &[request], |line| {
        line["type"] == "control_response"
    });
    let warnings = warnings(&talk.before, dirs);
    let auth_text: String = talk
        .before
        .iter()
        .filter(|line| !line.starts_with(ENV))
        .map(|line| format!("{line}\n"))
        .collect();
    let claude = Claude {
        installed: talk.ready,
        auth: last_object(&auth_text),
        usage: talk
            .answers
            .last()
            .map(|answer| answer["response"]["response"].clone())
            .filter(|usage| !usage.is_null()),
        error: talk.error,
    };
    (claude, warnings)
}

/// `codex app-server` is the interface that Codex's own editor extension uses.
fn read_codex(dirs: &SpaceDirs) -> Codex {
    let script = format!(
        "command -v codex >/dev/null || exit 0; printf '\\n{READY}\\n'; codex app-server 2>/dev/null"
    );
    let requests = [
        json!({ "id": 0, "method": "initialize", "params": {
            "clientInfo": { "name": "deskweave", "version": env!("CARGO_PKG_VERSION") },
        }}),
        json!({ "method": "initialized" }),
        json!({ "id": 1, "method": "account/read", "params": { "refreshToken": false } }),
        json!({ "id": 2, "method": "account/rateLimits/read" }),
    ];
    // The answers can come in any order.
    let mut missing = 2;
    let talk = ask(shell(dirs, &script), &requests, |line| {
        if line["id"] == 1 || line["id"] == 2 {
            missing -= 1;
        }
        missing == 0
    });
    let result = |id: u32| {
        let answer = talk.answers.iter().find(|answer| answer["id"] == id)?;
        Some(answer["result"].clone()).filter(|result| !result.is_null())
    };
    Codex {
        installed: talk.ready,
        account: result(1),
        limits: result(2),
        error: talk.error,
    }
}

/// Apps opened from Finder get a minimal PATH, but the agents need the one from the user's shell.
pub(crate) fn login_path(dirs: &SpaceDirs) -> Result<String, String> {
    let talk = ask(
        shell(dirs, &format!("printf '\\n{ENV}%s\\n' \"$PATH\"")),
        &[],
        |_| true,
    );
    let path = talk.before.iter().find_map(|line| line.strip_prefix(ENV));
    path.map(str::to_string).ok_or_else(|| {
        talk.error
            .unwrap_or_else(|| "셸의 PATH를 읽지 못했습니다.".to_string())
    })
}

/// An interactive login shell, because the user's shell files set PATH and can override the space's
/// environment. That is exactly the mistake the warnings have to catch.
fn shell(dirs: &SpaceDirs, script: &str) -> Command {
    let shell = std::env::var("SHELL").unwrap_or_else(|_| "/bin/zsh".to_string());
    let mut command = Command::new(shell);
    dirs.apply_env(&mut command);
    command
        .args(["-l", "-i", "-c", script])
        .current_dir(&dirs.root);
    command
}

#[derive(Debug, Default)]
struct Talk {
    /// Whether the script got as far as starting the agent.
    ready: bool,
    before: Vec<String>,
    /// The JSON lines after that.
    answers: Vec<Value>,
    error: Option<String>,
}

/// Sends `requests` once the script is ready and reads until `done`. The input stays open until
/// then, because agents quit at its end even if an answer is still on its way.
fn ask(mut command: Command, requests: &[Value], mut done: impl FnMut(&Value) -> bool) -> Talk {
    let mut talk = Talk::default();
    let child = command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn();
    let mut child = match child {
        Ok(child) => child,
        Err(err) => {
            talk.error = Some(format!("셸 실행 실패: {err}"));
            return talk;
        }
    };
    let mut stdin = child.stdin.take().expect("stdin is piped");
    let stdout = child.stdout.take().expect("stdout is piped");
    let (sender, lines) = mpsc::channel();
    thread::spawn(move || {
        for line in BufReader::new(stdout).split(b'\n').map_while(Result::ok) {
            let line = String::from_utf8_lossy(&line).trim_end().to_string();
            if sender.send(line).is_err() {
                break;
            }
        }
    });

    let deadline = Instant::now() + TIMEOUT;
    loop {
        let line = match lines.recv_timeout(deadline.saturating_duration_since(Instant::now())) {
            Ok(line) => line,
            Err(RecvTimeoutError::Timeout) => {
                talk.error = Some("20초 안에 답이 없습니다.".to_string());
                break;
            }
            Err(RecvTimeoutError::Disconnected) => {
                if talk.ready {
                    talk.error = Some("답하지 않고 끝났습니다.".to_string());
                }
                break;
            }
        };
        if !talk.ready {
            if line == READY {
                talk.ready = true;
                for request in requests {
                    // A program that has already quit shows up as the end of its output.
                    let _ = writeln!(stdin, "{request}");
                }
            } else {
                talk.before.push(line);
            }
        } else if let Ok(answer) = serde_json::from_str::<Value>(&line) {
            let last = done(&answer);
            talk.answers.push(answer);
            if last {
                break;
            }
        }
    }

    drop(stdin);
    let deadline = Instant::now() + EXIT_TIMEOUT;
    while matches!(child.try_wait(), Ok(None)) && Instant::now() < deadline {
        thread::sleep(Duration::from_millis(20));
    }
    let _ = child.kill();
    let _ = child.wait();
    talk
}

/// Shell files may print something of their own first, so the object is looked for from the end.
fn last_object(text: &str) -> Option<Value> {
    text.rmatch_indices('{').find_map(|(start, _)| {
        serde_json::from_str::<Value>(text[start..].trim())
            .ok()
            .filter(|value| value.get("loggedIn").is_some())
    })
}

fn warnings(before: &[String], dirs: &SpaceDirs) -> Vec<String> {
    let mut env = before.iter().filter_map(|line| line.strip_prefix(ENV));
    let (Some(claude_dir), Some(codex_dir), Some(anthropic_key), Some(openai_key)) =
        (env.next(), env.next(), env.next(), env.next())
    else {
        return vec!["셸 설정을 읽지 못해 계정이 맞는지 확인하지 못했습니다.".to_string()];
    };
    let mut warnings = Vec::new();
    if claude_dir != dirs.claude.to_string_lossy() {
        warnings.push(format!(
            "셸 설정이 CLAUDE_CONFIG_DIR을 바꿉니다: {claude_dir:?}"
        ));
    }
    if codex_dir != dirs.codex.to_string_lossy() {
        warnings.push(format!("셸 설정이 CODEX_HOME을 바꿉니다: {codex_dir:?}"));
    }
    if !anthropic_key.is_empty() {
        warnings.push("셸 설정의 Anthropic API 키가 로그인보다 먼저 쓰입니다.".to_string());
    }
    if !openai_key.is_empty() {
        warnings.push("셸 설정에 OPENAI_API_KEY가 있습니다.".to_string());
    }
    warnings
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::space::Space;
    use std::path::Path;

    fn sh(script: &str) -> Command {
        let mut command = Command::new("sh");
        command.args(["-c", script]);
        command
    }

    #[test]
    fn warns_when_shell_files_override_the_space() {
        let dirs = SpaceDirs::new(Path::new("/h"), Space::Work);
        let before = [
            "motd".to_string(),
            format!("{ENV}/other"),
            format!("{ENV}{}", dirs.codex.display()),
            format!("{ENV}set"),
            ENV.to_string(),
        ];
        assert_eq!(warnings(&before, &dirs).len(), 2);
    }

    #[test]
    fn keeps_the_input_open_until_the_answer_comes() {
        // Like an agent, this one gives up on an answer when its input ends.
        let script = format!(
            "echo hello; echo {READY}; read -r line; echo 'not json'; \
             exec 3<&0; (read -r _ <&3 || echo '{{\"ended\":true}}') & sleep 0.3; echo \"$line\"; wait"
        );
        let talk = ask(sh(&script), &[json!({ "id": 1 })], |line| {
            line["id"] == 1 || line["ended"] == true
        });
        assert!(talk.ready);
        assert_eq!(talk.before, ["hello"]);
        assert_eq!(talk.answers, [json!({ "id": 1 })]);
        assert_eq!(talk.error, None);
    }

    #[test]
    fn a_missing_agent_is_not_an_error_but_one_that_quits_is() {
        let talk = ask(sh("exit 0"), &[], |_| true);
        assert!(!talk.ready && talk.error.is_none());
        let talk = ask(sh(&format!("echo {READY}")), &[json!({})], |_| true);
        assert!(talk.ready && talk.error.is_some());
    }

    #[test]
    fn finds_the_sign_in_after_other_output() {
        let text = "welcome {you}\n{\n  \"loggedIn\": true,\n  \"org\": {\n    \"a\": 1\n  }\n}\n";
        assert_eq!(last_object(text).unwrap()["loggedIn"], true);
        assert_eq!(last_object("welcome"), None);
    }
}
