//! Reads which account each agent uses and how much of its plan is used up, by asking the agents
//! themselves. The app never touches their tokens.

use std::io::{BufRead, BufReader, Write};
use std::process::{Command, Stdio};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::thread;
use std::time::{Duration, Instant};

use serde::Serialize;
use serde_json::{json, Value};

use crate::login::Agent;
use crate::space::{Space, SpaceDirs};

const TIMEOUT: Duration = Duration::from_secs(20);
const EXIT_TIMEOUT: Duration = Duration::from_secs(2);
/// Printed by the script when the agent is about to read its input.
pub(crate) const READY: &str = "__deskweave_ready__";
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

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "state", rename_all = "camelCase")]
pub enum Antigravity {
    /// Its one login per Mac is the personal one, so the work window must not use it.
    Blocked,
    Missing,
    SignedIn {
        account: Option<String>,
    },
    SignedOut,
}

/// What the settings show beside `AccountStatus`.
#[derive(Debug, Serialize)]
pub struct Connections {
    pub antigravity: Antigravity,
    /// Agents that use the same account in both windows. Only this much is told about the other one.
    pub shared: Vec<Agent>,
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

/// Both spaces have to be prepared, as for `status`.
pub fn connections(own: &SpaceDirs, other: &SpaceDirs) -> Connections {
    thread::scope(|scope| {
        let claude = [own, other].map(|dirs| scope.spawn(|| claude_identity(dirs)));
        let codex = [own, other].map(|dirs| scope.spawn(|| codex_identity(dirs)));
        let antigravity = read_antigravity(own);
        let same = |identities: [thread::ScopedJoinHandle<Option<Value>>; 2]| {
            let [own, other] = identities.map(|identity| identity.join().expect("no panic"));
            own.is_some() && own == other
        };
        let mut shared = Vec::new();
        if same(claude) {
            shared.push(Agent::Claude);
        }
        if same(codex) {
            shared.push(Agent::Codex);
        }
        Connections {
            antigravity,
            shared,
        }
    })
}

/// One email address can belong to a personal plan and to an organization, which are two accounts.
fn claude_identity(dirs: &SpaceDirs) -> Option<Value> {
    let script = "claude auth status --json 2>/dev/null </dev/null";
    let auth = last_object(&ask(shell(dirs, script), &[], |_| false).before.join("\n"))?;
    let email = auth["email"].as_str()?;
    Some(json!([email, auth["orgId"]]))
}

/// Why Claude Code cannot be asked anything in this space. None if it can.
pub(crate) fn claude_problem(dirs: &SpaceDirs) -> Option<String> {
    let script = format!(
        "command -v claude >/dev/null && printf '\\n{ENV}\\n'; \
         claude auth status --json 2>/dev/null </dev/null"
    );
    let talk = ask(shell(dirs, &script), &[], |_| false);
    if talk.error.is_some() {
        return talk.error;
    }
    if !talk.before.iter().any(|line| line == ENV) {
        return Some("Claude Code를 찾지 못했습니다. 먼저 설치해 주세요.".to_string());
    }
    let auth = last_object(&talk.before.join("\n"));
    let signed_in = auth.is_some_and(|auth| auth["loggedIn"] == true);
    (!signed_in).then(|| "환경설정에서 Claude Code를 연결해 주세요.".to_string())
}

fn codex_identity(dirs: &SpaceDirs) -> Option<Value> {
    let talk = ask_codex(dirs, &[ACCOUNT_READ]);
    let account = answer_to(&talk, 1)?["account"].clone();
    account["email"].as_str()?;
    Some(account)
}

/// Google documents that `agy login --status` exits with 0 if signed in and with 1 otherwise.
fn read_antigravity(dirs: &SpaceDirs) -> Antigravity {
    if dirs.space == Space::Work {
        return Antigravity::Blocked;
    }
    // The terminals' `agy` is a shell function, which would hide that the program is missing.
    let script = format!(
        "unset -f agy 2>/dev/null; command -v agy >/dev/null || exit 0; echo; \
         agy login --status 2>/dev/null </dev/null; printf '\\n{ENV}%s\\n' $?"
    );
    antigravity_from(&ask(shell(dirs, &script), &[], |_| false).before)
}

fn antigravity_from(lines: &[String]) -> Antigravity {
    let Some(code) = lines.iter().find_map(|line| line.strip_prefix(ENV)) else {
        return Antigravity::Missing;
    };
    if code != "0" {
        return Antigravity::SignedOut;
    }
    // "Signed in as a@example.com (Google OAuth)."
    let account = lines.iter().find_map(|line| {
        let word = line.strip_prefix("Signed in as ")?.split(' ').next()?;
        Some(word.trim_end_matches('.').to_string())
    });
    Antigravity::SignedIn { account }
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

const ACCOUNT_READ: (&str, &str) = ("account/read", r#"{"refreshToken":false}"#);

fn read_codex(dirs: &SpaceDirs) -> Codex {
    let talk = ask_codex(dirs, &[ACCOUNT_READ, ("account/rateLimits/read", "null")]);
    Codex {
        installed: talk.ready,
        account: answer_to(&talk, 1),
        limits: answer_to(&talk, 2),
        error: talk.error,
    }
}

/// `codex app-server` is the interface that Codex's own editor extension uses. The calls are
/// methods with their parameters as JSON, and get the IDs 1, 2 and so on.
fn ask_codex(dirs: &SpaceDirs, calls: &[(&str, &str)]) -> Talk {
    let script = format!(
        "command -v codex >/dev/null || exit 0; printf '\n{READY}\n'; codex app-server 2>/dev/null"
    );
    let mut requests = vec![
        json!({ "id": 0, "method": "initialize", "params": {
            "clientInfo": { "name": "deskweave", "version": env!("CARGO_PKG_VERSION") },
        }}),
        json!({ "method": "initialized" }),
    ];
    for (index, (method, params)) in calls.iter().enumerate() {
        let params: Value = serde_json::from_str(params).expect("the parameters are JSON");
        requests.push(json!({ "id": index + 1, "method": method, "params": params }));
    }
    // The answers can come in any order.
    let mut missing = calls.len();
    ask(shell(dirs, &script), &requests, |line| {
        if line["id"].as_u64().is_some_and(|id| id > 0) {
            missing -= 1;
        }
        missing == 0
    })
}

fn answer_to(talk: &Talk, id: u32) -> Option<Value> {
    let answer = talk.answers.iter().find(|answer| answer["id"] == id)?;
    Some(answer["result"].clone()).filter(|result| !result.is_null())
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
pub(crate) fn shell(dirs: &SpaceDirs, script: &str) -> Command {
    let (shell, args) = shell_args(script);
    let mut command = Command::new(shell);
    dirs.apply_env(&mut command);
    command.args(args).current_dir(&dirs.root);
    command
}

pub(crate) fn shell_args(script: &str) -> (String, [&str; 4]) {
    let shell = std::env::var("SHELL").unwrap_or_else(|_| "/bin/zsh".to_string());
    (shell, ["-l", "-i", "-c", script])
}

/// What a program said last, without the question that stood before it on the same line.
pub(crate) fn last_line(output: &str) -> String {
    let line = output.lines().rev().find(|line| !line.trim().is_empty());
    let line = line.unwrap_or_default();
    line.rsplit(" > ").next().unwrap_or(line).trim().to_string()
}

#[derive(Debug, Default)]
pub(crate) struct Talk {
    /// Whether the script got as far as starting the agent.
    ready: bool,
    pub(crate) before: Vec<String>,
    /// The JSON lines after that.
    pub(crate) answers: Vec<Value>,
    error: Option<String>,
}

/// Sends `requests` once the script is ready and reads until `done`. The input stays open until
/// then, because agents quit at its end even if an answer is still on its way.
pub(crate) fn ask(
    mut command: Command,
    requests: &[Value],
    mut done: impl FnMut(&Value) -> bool,
) -> Talk {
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
    fn antigravity_is_signed_in_only_by_its_exit_code() {
        let state = |lines: &[&str]| {
            let lines: Vec<String> = lines.iter().map(|line| line.to_string()).collect();
            antigravity_from(&lines)
        };
        let ok = format!("{ENV}0");
        let signed_in = |account: Option<&str>| Antigravity::SignedIn {
            account: account.map(str::to_string),
        };
        assert_eq!(state(&["motd"]), Antigravity::Missing);
        assert_eq!(
            state(&["Not signed in.", &format!("{ENV}1")]),
            Antigravity::SignedOut
        );
        assert_eq!(
            state(&["Signed in as a@example.com (Google OAuth).", &ok]),
            signed_in(Some("a@example.com"))
        );
        assert_eq!(state(&["Something new", &ok]), signed_in(None));
    }

    #[test]
    fn finds_the_sign_in_after_other_output() {
        let text = "welcome {you}\n{\n  \"loggedIn\": true,\n  \"org\": {\n    \"a\": 1\n  }\n}\n";
        assert_eq!(last_object(text).unwrap()["loggedIn"], true);
        assert_eq!(last_object("welcome"), None);
    }
}
