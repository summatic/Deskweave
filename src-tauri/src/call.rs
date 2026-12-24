//! Asks a signed-in agent for one answer in a fixed format. The secretary and the lead work this
//! way: each call gets everything it needs from the app's records and leaves nothing behind.

use std::ffi::OsString;
use std::fs;
use std::io::{self, Read, Write};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use serde::de::DeserializeOwned;
use serde_json::{json, Value};

use crate::accounts;
use crate::attention::agent_name;
use crate::evoroute::Agent;
use crate::guard::Guard;
use crate::reader;
use crate::space::{replace_file, Space, SpaceDirs};
use crate::workflows::Choice;

/// An answer that breaks the app's rules goes back this many times in total, with the reason.
const TRIES: usize = 2;
/// Who can be held to a format and kept from changing files here.
pub const AGENTS: [Agent; 2] = [Agent::Claude, Agent::Codex];
/// Everything of Codex that runs commands, brings in the user's own setup or reaches other services.
/// All of them have been there since 0.170, the oldest version checked, and 0.180 refuses unknown ones.
const CODEX_WITHOUT: &[&str] = &[
    "shell_tool",
    "unified_exec",
    "view_image",
    "apps",
    "plugins",
    "remote_plugin",
    "hooks",
    "multi_agent",
    "goals",
    "image_generation",
    "tool_suggest",
    "browser_use",
    "computer_use",
    "memories",
];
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
    /// Runs `reader` for Codex. The app itself, unless a test brings its own.
    reader: Option<PathBuf>,
    codex_extra: Vec<String>,
}

impl Caller {
    pub fn new(home: &Path, space: Space) -> Self {
        Self {
            home: home.to_path_buf(),
            own: SpaceDirs::new(home, space),
            other: SpaceDirs::new(home, space.other()),
            reader: None,
            codex_extra: Vec::new(),
        }
    }

    /// For tests of the real Codex: the program that runs `reader`, and arguments such as another
    /// server for the model.
    pub fn with_codex(mut self, reader: &Path, extra: &[String]) -> Self {
        self.reader = Some(reader.to_path_buf());
        self.codex_extra = extra.to_vec();
        self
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
        let agent = request.choice.agent;
        let name = agent_name(agent.id());
        // Antigravity can neither be held to a format nor be kept from changing files.
        if !AGENTS.contains(&agent) {
            return Err(format!("{name}는 비서와 리드를 맡을 수 없습니다."));
        }
        let failed = |err: io::Error| format!("{name}를 실행하지 못했습니다: {err}");
        let path = accounts::login_path(&self.own)?;
        let program = std::env::split_paths(&path)
            .map(|dir| dir.join(agent.id()))
            .find(|file| file.is_file())
            .ok_or_else(|| format!("{name}를 찾지 못했습니다. 먼저 설치해 주세요."))?;
        let guard = Guard::new(&self.home, &self.own, &self.other).map_err(failed)?;
        // Deleted when the call is over.
        let mut files = Vec::new();
        let mut command = if agent == Agent::Codex {
            files = vec![
                self.file("role.md", request.role).map_err(failed)?,
                self.file("schema.json", &request.schema.to_string())
                    .map_err(failed)?,
            ];
            let mut command = guard
                .for_reading(&self.own.codex)
                .and_then(|guard| guard.command(program))
                .map_err(failed)?;
            command.args(self.codex_args(request, &files[0].0, &files[1].0)?);
            command
        } else {
            let mut command = guard.for_accounts().command(program).map_err(failed)?;
            command.args(self.claude_args(request));
            command
        };
        self.own.apply_env(&mut command);
        let mut child = command
            .env("PATH", path)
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
        drop(files);
        let stdout = stdout.join().unwrap_or_default();
        let stderr = stderr.join().unwrap_or_default();
        match agent {
            Agent::Codex => codex_answer(&stdout, &stderr),
            _ => claude_answer(&stdout, &stderr),
        }
    }

    fn claude_args(&self, request: &Request) -> Vec<OsString> {
        let mut args: Vec<OsString> = [
            // Nothing of the user's or the project's own setup runs or adds instructions.
            "-p --output-format json --no-session-persistence --strict-mcp-config",
            // Reading in `folder` needs no permission. Anything else would, and is refused.
            "--disable-slash-commands --tools Read,Glob,Grep",
            "--permission-mode dontAsk --permission-prompts none",
        ]
        .iter()
        .flat_map(|line| line.split(' '))
        .map(OsString::from)
        .collect();
        let mut add = |option: &str, value: &str| args.extend([option.into(), value.into()]);
        add("--setting-sources", "");
        add("--settings", &self.settings().to_string());
        add("--system-prompt", request.role);
        add("--json-schema", &request.schema.to_string());
        for (option, value) in [
            ("--model", request.choice.model.trim()),
            ("--effort", request.choice.effort.trim()),
        ] {
            if !value.is_empty() {
                add(option, value);
            }
        }
        args
    }

    /// Three things keep Codex from changing anything: it gets no tool that runs commands, its own
    /// read-only mode refuses patches, and the guard closes everything but its own folder. It reads
    /// through `reader`, because its only other way to read is a command.
    fn codex_args(
        &self,
        request: &Request,
        role: &Path,
        schema: &Path,
    ) -> Result<Vec<OsString>, String> {
        let reader = match &self.reader {
            Some(reader) => reader.clone(),
            None => std::env::current_exe().map_err(|err| err.to_string())?,
        };
        let folder = request.folder.display().to_string();
        let closed = self.own.root.join("accounts").display().to_string();
        let mut settings = vec![
            ("model_instructions_file", json!(role)),
            ("approval_policy", json!("never")),
            ("web_search", json!("disabled")),
            // Set in the config file as well, which is not read here.
            ("cli_auth_credentials_store", json!("file")),
            // The project's own instructions, as for Claude Code, are only something to read.
            ("project_doc_max_bytes", json!(0)),
            ("skills.bundled.enabled", json!(false)),
            ("skills.include_instructions", json!(false)),
            ("include_environment_context", json!(false)),
            ("include_permissions_instructions", json!(false)),
            ("mcp_servers.files.command", json!(reader)),
            (
                "mcp_servers.files.args",
                json!([reader::FLAG, folder, closed]),
            ),
            ("mcp_servers.files.required", json!(true)),
            (
                "mcp_servers.files.default_tools_approval_mode",
                json!("approve"),
            ),
        ];
        let off: Vec<String> = CODEX_WITHOUT
            .iter()
            .map(|feature| format!("features.{feature}"))
            .collect();
        settings.extend(off.iter().map(|feature| (feature.as_str(), json!(false))));
        if !request.choice.effort.trim().is_empty() {
            let effort = json!(request.choice.effort.trim());
            settings.push(("model_reasoning_effort", effort));
        }

        let mut args: Vec<OsString> = [
            "exec --json --ephemeral --ignore-user-config --ignore-rules",
            "--skip-git-repo-check --sandbox read-only",
        ]
        .iter()
        .flat_map(|line| line.split(' '))
        .map(OsString::from)
        .collect();
        args.extend(["--output-schema".into(), schema.into()]);
        if !request.choice.model.trim().is_empty() {
            args.extend(["--model".into(), request.choice.model.trim().into()]);
        }
        for (key, value) in settings {
            // Texts, numbers and lists of texts are written the same in TOML and in JSON.
            args.extend(["-c".into(), format!("{key}={value}").into()]);
        }
        args.extend(self.codex_extra.iter().map(OsString::from));
        args.push("-".into());
        Ok(args)
    }

    /// Writes a file that the agents of the space can read and not change.
    fn file(&self, name: &str, content: &str) -> io::Result<Passing> {
        static COUNT: AtomicU32 = AtomicU32::new(0);
        let count = COUNT.fetch_add(1, Ordering::Relaxed);
        let folder = self.home.join("Deskweave").join("profiles");
        let space = self.own.space.id();
        let file = folder.join(format!(
            "{space}.call-{}-{count}.{name}",
            std::process::id()
        ));
        replace_file(&file, content.as_bytes())?;
        Ok(Passing(file))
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

/// A file that is needed only for one call.
struct Passing(PathBuf);

impl Drop for Passing {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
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

/// What Codex did comes as one JSON object a line, and its last message is the answer.
fn codex_answer(stdout: &str, stderr: &str) -> Result<Value, String> {
    let events: Vec<Value> = stdout
        .lines()
        .filter_map(|line| serde_json::from_str(line).ok())
        .collect();
    let items = || {
        let done = events
            .iter()
            .filter(|event| event["type"] == "item.completed");
        done.map(|event| &event["item"])
    };
    // None of this should be possible. A release that brings it back must not go unnoticed.
    let acted = items().find(|item| match item["type"].as_str().unwrap_or_default() {
        "command_execution" | "web_search" => true,
        "file_change" => item["status"] == "completed",
        "mcp_tool_call" => item["server"] != "files",
        _ => false,
    });
    if let Some(item) = acted {
        return Err(format!(
            "Codex가 허용하지 않은 일을 해서 답을 받지 않았습니다: {}",
            item["type"].as_str().unwrap_or_default()
        ));
    }
    let failed = events
        .iter()
        .rev()
        .find(|event| event["type"] == "turn.failed" || event["type"] == "error");
    let finished = events.iter().any(|event| event["type"] == "turn.completed");
    if !finished {
        let reason = failed
            .and_then(|event| {
                event["error"]["message"]
                    .as_str()
                    .or(event["message"].as_str())
            })
            .map_or_else(|| accounts::last_line(stderr), str::to_string);
        return Err(format!("Codex 오류: {reason}"));
    }
    items()
        .filter(|item| item["type"] == "agent_message")
        .last()
        .and_then(|item| serde_json::from_str(item["text"].as_str()?).ok())
        .filter(Value::is_object)
        .ok_or_else(|| "Codex가 정해진 형식으로 답하지 않았습니다.".into())
}

/// Claude Code calls a failed sign-in a "success" too, so `is_error` counts.
fn claude_answer(stdout: &str, stderr: &str) -> Result<Value, String> {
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
        assert_eq!(claude_answer(good, "").unwrap(), json!({ "reply": "a" }));
        let plain = r#"{"type":"result","subtype":"success","is_error":false,"result":"a"}"#;
        assert!(claude_answer(plain, "").is_err());
        let signed_out =
            r#"{"type":"result","subtype":"success","is_error":true,"result":"Not logged in"}"#;
        assert!(claude_answer(signed_out, "")
            .unwrap_err()
            .contains("Not logged in"));
        assert!(claude_answer("", "a\nboom\n").unwrap_err().contains("boom"));
    }

    #[test]
    fn an_answer_of_codex_counts_only_if_it_did_nothing_else() {
        // What Codex 0.180.0 prints, shortened.
        let item = |item: &str| format!(r#"{{"type":"item.completed","item":{item}}}"#);
        let said = item(r#"{"type":"agent_message","text":"{\"reply\":\"a\"}"}"#);
        let done = r#"{"type":"turn.completed","usage":{}}"#;
        let read = item(r#"{"type":"mcp_tool_call","server":"files","status":"completed"}"#);
        let refused = item(r#"{"type":"tool_call","tool":"apply_patch"}"#);
        let output = [&read, &refused, &said, done].map(str::to_string);
        assert_eq!(
            codex_answer(&output.join("\n"), "").unwrap(),
            json!({ "reply": "a" })
        );
        for acted in [
            r#"{"type":"command_execution","command":"ls"}"#,
            r#"{"type":"file_change","status":"completed"}"#,
            r#"{"type":"mcp_tool_call","server":"other"}"#,
        ] {
            let output = [item(acted), said.clone(), done.into()].join("\n");
            assert!(codex_answer(&output, "").is_err(), "{acted}");
        }
        let limit = r#"{"type":"turn.failed","error":{"message":"usage limit"}}"#;
        assert!(codex_answer(limit, "").unwrap_err().contains("usage limit"));
        assert!(codex_answer("", "a\nboom").unwrap_err().contains("boom"));
        let plain = item(r#"{"type":"agent_message","text":"a"}"#);
        assert!(codex_answer(&[plain.as_str(), done].join("\n"), "").is_err());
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
