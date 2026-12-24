//! Claude Code, which has a format for its answer and can be left with only its reading tools.

use std::ffi::OsString;

use serde_json::{json, Value};

use super::{Program, Reach, Request, Start};
use crate::accounts;
use crate::space::SpaceDirs;

pub(super) struct Claude<'a> {
    pub own: &'a SpaceDirs,
}

impl Program for Claude<'_> {
    fn start(&self, request: &Request) -> Result<Start, String> {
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
        add("--settings", &settings(self.own).to_string());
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
        Ok(Start {
            reach: Reach::Accounts,
            args,
            files: Vec::new(),
        })
    }

    fn answer(&self, stdout: &str, stderr: &str) -> Result<Value, String> {
        answer(stdout, stderr)
    }
}

/// The accounts' folder can hold logins, and no answer needs them.
fn settings(own: &SpaceDirs) -> Value {
    let accounts = own.root.join("accounts");
    // `//` marks an absolute path in Claude Code permission rules.
    json!({ "permissions": { "deny": [
        format!("Read(/{}/**)", accounts.display()),
        format!("Read(/{}/.token)", own.evoroute.display()),
    ] } })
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
}
