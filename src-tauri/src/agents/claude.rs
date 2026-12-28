//! Claude Code, which has a format for its answer and can be left with only its reading tools.

use std::ffi::OsString;
use std::path::Path;

use serde_json::{json, Value};

use super::{problem, role, Program, Reach, Request, Start};
use crate::accounts;
use crate::core::agent::Agent;
use crate::core::balance::{Account, Limit};
use crate::space::SpaceDirs;

pub(super) struct Claude<'a> {
    pub own: &'a SpaceDirs,
}

impl Program for Claude<'_> {
    fn start(&self, request: &Request, notes: Option<&Path>) -> Result<Start, String> {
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
        add("--system-prompt", &role(request, notes));
        add("--json-schema", &request.schema.to_string());
        for (option, value) in [
            ("--model", request.choice.model.trim()),
            ("--effort", request.choice.effort.trim()),
        ] {
            if !value.is_empty() {
                add(option, value);
            }
        }
        if let Some(notes) = notes {
            args.extend(["--add-dir".into(), notes.into()]);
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

/// What the app needs to know of the account.
pub(super) fn account(status: &accounts::Claude) -> Account {
    let signed_in = |auth: &Value| auth["loggedIn"] == true;
    let answered = status.auth.as_ref().map(signed_in);
    let limits = status.usage.as_ref().map(|usage| &usage["rate_limits"]);
    let limits = limits.unwrap_or(&Value::Null);
    let limit = |window: &Value, model: Option<&str>| {
        Some(Limit {
            used: window["utilization"].as_f64()?,
            until: window["resets_at"].as_str().and_then(unix_ms),
            model: model.map(str::to_string),
        })
    };
    let all = ["five_hour", "seven_day"].map(|name| limit(&limits[name], None));
    let scoped = limits["model_scoped"].as_array().into_iter().flatten();
    let scoped = scoped.map(|window| {
        // A limit without a name counts for no model.
        let name = window["display_name"].as_str().unwrap_or_default();
        limit(window, Some(name))
    });
    let extra = &limits["extra_usage"];
    Account {
        problem: problem(Agent::Claude, status.installed, answered, &status.error),
        limits: all.into_iter().chain(scoped).flatten().collect(),
        paid: extra["is_enabled"] == true
            && extra["utilization"]
                .as_f64()
                .is_some_and(|used| used < 100.0),
    }
}

/// Reads "2026-12-24T03:00:00.123+00:00", the only form that Claude Code uses.
fn unix_ms(text: &str) -> Option<u64> {
    let number = |range: std::ops::Range<usize>| text.get(range)?.parse::<i64>().ok();
    let (year, month, day) = (number(0..4)?, number(5..7)?, number(8..10)?);
    let (hour, minute, second) = (number(11..13)?, number(14..16)?, number(17..19)?);
    let zone = text.get(19..)?.trim_start_matches(['.']);
    let zone = zone.trim_start_matches(|c: char| c.is_ascii_digit());
    let offset = match zone.chars().next()? {
        'Z' => 0,
        sign @ ('+' | '-') => {
            let minutes = zone.get(1..3)?.parse::<i64>().ok()? * 60
                + zone.get(zone.len() - 2..)?.parse::<i64>().ok()?;
            minutes * if sign == '-' { -1 } else { 1 }
        }
        _ => return None,
    };
    // Days since 1970, counted in years that begin in March so that a leap day comes last.
    let (year, month) = if month > 2 {
        (year, month - 3)
    } else {
        (year - 1, month + 9)
    };
    let days = year * 365 + year / 4 - year / 100 + year / 400 + (month * 153 + 2) / 5 + day;
    let minutes = (days - 719_469) * 24 * 60 + hour * 60 + minute - offset;
    u64::try_from((minutes * 60 + second) * 1000).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    const RESET: &str = "2026-12-24T03:00:00.5+00:00";
    const RESET_MS: u64 = 1_798_081_200_000;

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
    fn what_is_not_said_is_not_taken_for_used_up() {
        let status = |rate_limits: Value| accounts::Claude {
            installed: true,
            auth: Some(json!({ "loggedIn": true })),
            usage: Some(json!({ "rate_limits": rate_limits })),
            error: None,
        };
        let limit = |used, until, model: Option<&str>| Limit {
            used,
            until,
            model: model.map(str::to_string),
        };
        let mut limits = json!({
            "five_hour": { "utilization": 100, "resets_at": RESET },
            "seven_day": null,
            "model_scoped": [{ "display_name": "Opus", "utilization": 95, "resets_at": null }],
            "extra_usage": { "is_enabled": true, "utilization": 20 },
        });
        let known = account(&status(limits.clone()));
        let expected = [
            limit(100.0, Some(RESET_MS), None),
            limit(95.0, None, Some("Opus")),
        ];
        assert_eq!(known.limits, expected);
        assert!(known.paid && known.problem.is_none());
        for extra in [
            json!({ "is_enabled": false, "utilization": 20 }),
            json!({ "is_enabled": true, "utilization": 100 }),
            Value::Null,
        ] {
            limits["extra_usage"] = extra;
            assert!(!account(&status(limits.clone())).paid);
        }

        let silent = account(&accounts::Claude {
            usage: None,
            ..status(Value::Null)
        });
        assert_eq!(silent, Account::default());
        let out = account(&accounts::Claude {
            auth: Some(json!({ "loggedIn": false })),
            ..status(Value::Null)
        });
        assert!(out.problem.unwrap().contains("연결"));
    }

    #[test]
    fn times_are_read_with_their_zone() {
        assert_eq!(unix_ms("1970-01-01T00:00:00Z"), Some(0));
        assert_eq!(unix_ms(RESET), Some(RESET_MS));
        assert_eq!(unix_ms("2026-12-24T12:00:00+09:00"), Some(RESET_MS));
        assert_eq!(unix_ms("2024-02-29T00:00:00Z"), Some(1_709_164_800_000));
        assert_eq!(unix_ms("soon"), None);
    }
}
