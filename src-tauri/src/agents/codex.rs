//! Codex, which is kept to reading by what is switched off.

use std::ffi::OsString;
use std::path::Path;

use serde_json::{json, Value};

use super::{failed, problem, role, Also, Passing, Program, Reach, Request, Start};
use crate::accounts;
use crate::core::balance::{Account, Limit};
use crate::evoroute::Agent;
use crate::reader;
use crate::space::SpaceDirs;

/// Everything of Codex that runs commands, brings in the user's own setup or reaches other services.
/// All of them have been there since 0.170, the oldest version checked, and 0.180 refuses unknown ones.
const WITHOUT: &[&str] = &[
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

/// How many of the last ones go along with a call.
const MOST_PICTURES: usize = 5;

fn is_picture(path: &Path) -> bool {
    let kind = path.extension().and_then(|kind| kind.to_str());
    let kind = kind.unwrap_or_default().to_ascii_lowercase();
    ["png", "jpg", "jpeg", "gif", "webp"].contains(&kind.as_str())
}

pub(super) struct Codex<'a> {
    pub home: &'a Path,
    pub own: &'a SpaceDirs,
    pub reader: Option<&'a Path>,
    pub extra: &'a [String],
}

impl Program for Codex<'_> {
    /// Three things keep Codex from changing anything: it gets no tool that runs commands, its own
    /// read-only mode refuses patches, and the guard closes everything but its own folder. It reads
    /// through `reader`, because its only other way to read is a command.
    fn start(&self, request: &Request, also: &Also) -> Result<Start, String> {
        let file = |name, content: &str| {
            Passing::new(self.home, self.own.space, name, content)
                .map_err(|err| failed(Agent::Codex, err))
        };
        let role = file("role.md", &role(request, also.notes))?;
        let schema = file("schema.json", &request.schema.to_string())?;
        let reader = match self.reader {
            Some(reader) => reader.to_path_buf(),
            None => std::env::current_exe().map_err(|err| err.to_string())?,
        };
        let folder = request.folder.display().to_string();
        let closed = self.own.root.join("accounts").display().to_string();
        let mut reads = vec![reader::FLAG.to_string(), folder, closed];
        let others: Vec<String> = also.folders().map(|it| it.display().to_string()).collect();
        if !others.is_empty() {
            reads.push(reader::ALSO.to_string());
            reads.extend(others);
        }
        let mut settings = vec![
            ("model_instructions_file", json!(role.0)),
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
            ("mcp_servers.files.args", json!(reads)),
            ("mcp_servers.files.required", json!(true)),
            (
                "mcp_servers.files.default_tools_approval_mode",
                json!("approve"),
            ),
        ];
        let off: Vec<String> = WITHOUT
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
        args.extend(["--output-schema".into(), (&schema.0).into()]);
        if !request.choice.model.trim().is_empty() {
            args.extend(["--model".into(), request.choice.model.trim().into()]);
        }
        // The reader gives it only text.
        let pictures = request.files.iter().filter(|file| is_picture(&file.path));
        let pictures: Vec<_> = pictures.collect();
        for file in &pictures[pictures.len().saturating_sub(MOST_PICTURES)..] {
            args.push(format!("--image={}", file.path.display()).into());
        }
        for (key, value) in settings {
            // Texts, numbers and lists of texts are written the same in TOML and in JSON.
            args.extend(["-c".into(), format!("{key}={value}").into()]);
        }
        args.extend(self.extra.iter().map(OsString::from));
        args.push("-".into());
        Ok(Start {
            reach: Reach::Reading(self.own.codex.clone()),
            args,
            files: vec![role, schema],
        })
    }

    fn answer(&self, stdout: &str, stderr: &str) -> Result<Value, String> {
        answer(stdout, stderr)
    }
}

/// What Codex did comes as one JSON object a line, and its last message is the answer.
fn answer(stdout: &str, stderr: &str) -> Result<Value, String> {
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

/// What the app needs to know of the account.
pub(super) fn account(status: &accounts::Codex) -> Account {
    let signed_in = |answer: &Value| !answer["account"].is_null();
    let answered = status.account.as_ref().map(signed_in);
    let main = status.limits.as_ref().map(|limits| &limits["rateLimits"]);
    let main = main.unwrap_or(&Value::Null);
    let limits = ["primary", "secondary"].iter().filter_map(|name| {
        let window = &main[name];
        Some(Limit {
            used: window["usedPercent"].as_f64()?,
            until: window["resetsAt"].as_u64().map(|seconds| seconds * 1000),
            model: None,
        })
    });
    Account {
        problem: problem(Agent::Codex, status.installed, answered, &status.error),
        limits: limits.collect(),
        paid: false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_plan_is_read_with_the_time_that_it_starts_over() {
        let status = accounts::Codex {
            installed: true,
            account: Some(json!({ "account": { "type": "chatgpt" } })),
            limits: Some(json!({ "rateLimits": {
                "primary": { "usedPercent": 40, "resetsAt": 1_798_081_200 },
                "secondary": null,
            } })),
            error: None,
        };
        let known = account(&status);
        let limit = Limit {
            used: 40.0,
            until: Some(1_798_081_200_000),
            model: None,
        };
        assert_eq!((known.problem, known.limits), (None, vec![limit]));
        let missing = account(&accounts::Codex::default());
        assert!(missing.problem.unwrap().contains("설치"));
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
            answer(&output.join("\n"), "").unwrap(),
            json!({ "reply": "a" })
        );
        for acted in [
            r#"{"type":"command_execution","command":"ls"}"#,
            r#"{"type":"file_change","status":"completed"}"#,
            r#"{"type":"mcp_tool_call","server":"other"}"#,
        ] {
            let output = [item(acted), said.clone(), done.into()].join("\n");
            assert!(answer(&output, "").is_err(), "{acted}");
        }
        let limit = r#"{"type":"turn.failed","error":{"message":"usage limit"}}"#;
        assert!(answer(limit, "").unwrap_err().contains("usage limit"));
        assert!(answer("", "a\nboom").unwrap_err().contains("boom"));
        let plain = item(r#"{"type":"agent_message","text":"a"}"#);
        assert!(answer(&[plain.as_str(), done].join("\n"), "").is_err());
    }
}
