//! Reads from the agents themselves which models they offer. The lists depend on the account and
//! change with every release. No model is called.

use std::thread;

use serde::Serialize;
use serde_json::{json, Value};

use crate::accounts::{ask, shell, READY};
use crate::space::{Space, SpaceDirs};

#[derive(Debug, PartialEq, Serialize)]
pub struct Model {
    /// What the agent's command line takes.
    pub name: String,
    pub label: String,
}

/// A list is empty if the agent is missing, signed out or did not answer.
#[derive(Debug, Serialize)]
pub struct Models {
    pub claude: Vec<Model>,
    pub codex: Vec<Model>,
    pub agy: Vec<Model>,
}

/// The space has to be prepared, as for `accounts::status`.
pub fn models(dirs: &SpaceDirs) -> Models {
    // Codex and Antigravity are for the personal space only.
    let personal = dirs.space == Space::Personal;
    thread::scope(|scope| {
        let codex = scope.spawn(|| if personal { codex(dirs) } else { Vec::new() });
        let agy = scope.spawn(|| if personal { agy(dirs) } else { Vec::new() });
        Models {
            claude: claude(dirs),
            codex: codex.join().expect("no panic"),
            agy: agy.join().expect("no panic"),
        }
    })
}

/// The answer also describes the account, so only the models are taken out of it.
fn claude(dirs: &SpaceDirs) -> Vec<Model> {
    let script = format!(
        "command -v claude >/dev/null || exit 0; printf '\\n{READY}\\n'; \
         claude -p --input-format stream-json --output-format stream-json --verbose \
         --no-session-persistence --strict-mcp-config --setting-sources '' 2>/dev/null"
    );
    let request = json!({
        "type": "control_request",
        "request_id": "models",
        "request": { "subtype": "initialize" },
    });
    let talk = ask(shell(dirs, &script), &[request], |line| {
        line["type"] == "control_response"
    });
    let answer = talk.answers.last();
    answer.map_or_else(Vec::new, |answer| {
        claude_models(&answer["response"]["response"]["models"])
    })
}

fn claude_models(models: &Value) -> Vec<Model> {
    let rows = models.as_array().into_iter().flatten();
    rows.filter_map(|row| {
        let name = row["value"].as_str()?;
        // "Opus 5.6 · For complex work" has the version, which the name "Opus" lacks.
        let versioned = row["description"]
            .as_str()
            .and_then(|text| text.split(" · ").next())
            .filter(|text| text.len() < 30 && text.contains(|c: char| c.is_ascii_digit()));
        let label = versioned.or(row["displayName"].as_str()).unwrap_or(name);
        // The app offers the default by itself.
        (name != "default").then(|| Model {
            name: name.to_string(),
            label: label.to_string(),
        })
    })
    .collect()
}

fn codex(dirs: &SpaceDirs) -> Vec<Model> {
    let script = "command -v codex >/dev/null || exit 0; echo; \
                  codex debug models 2>/dev/null </dev/null";
    codex_models(&ask(shell(dirs, script), &[], |_| false).before)
}

fn codex_models(lines: &[String]) -> Vec<Model> {
    // Shell files may print something of their own first.
    let Some(start) = lines.iter().position(|line| line.starts_with('{')) else {
        return Vec::new();
    };
    let answer: Value = serde_json::from_str(&lines[start..].join("\n")).unwrap_or_default();
    let rows = answer["models"].as_array().into_iter().flatten();
    rows.filter(|row| row["visibility"] == "list")
        .filter_map(|row| {
            let name = row["slug"].as_str()?;
            Some(Model {
                name: name.to_string(),
                label: row["display_name"].as_str().unwrap_or(name).to_string(),
            })
        })
        .collect()
}

fn agy(dirs: &SpaceDirs) -> Vec<Model> {
    // The terminals' `agy` is a shell function, which would hide that the program is missing.
    // Signed out, it is not asked, so that it cannot start a sign-in.
    let script = "unset -f agy 2>/dev/null; command -v agy >/dev/null || exit 0; \
                  agy login --status >/dev/null 2>&1 </dev/null || exit 0; echo; \
                  agy models 2>/dev/null </dev/null";
    agy_models(&ask(shell(dirs, script), &[], |_| false).before)
}

/// "gemini-4-neon-high<TAB>Gemini Neon (High)"
fn agy_models(lines: &[String]) -> Vec<Model> {
    let rows = lines.iter().filter_map(|line| line.split_once('\t'));
    rows.filter(|(name, _)| !name.is_empty() && !name.contains(char::is_whitespace))
        .map(|(name, label)| Model {
            name: name.to_string(),
            label: label.trim().to_string(),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pairs(models: Vec<Model>) -> Vec<(String, String)> {
        let pair = |model: Model| (model.name, model.label);
        models.into_iter().map(pair).collect()
    }

    fn lines(text: &str) -> Vec<String> {
        text.lines().map(str::to_string).collect()
    }

    fn expected(name: &str, label: &str) -> Vec<(String, String)> {
        vec![(name.to_string(), label.to_string())]
    }

    #[test]
    fn claude_models_show_their_version() {
        let models = json!([
            { "value": "default", "displayName": "Default", "description": "Use the default model" },
            { "value": "opus", "displayName": "Opus", "description": "Opus 5.6 · For complex work" },
        ]);
        assert_eq!(pairs(claude_models(&models)), expected("opus", "Opus 5.6"));
        let bare = json!([{ "value": "x", "displayName": "X", "description": "For work" }]);
        assert_eq!(pairs(claude_models(&bare)), expected("x", "X"));
        assert!(claude_models(&Value::Null).is_empty());
    }

    #[test]
    fn codex_models_that_are_hidden_stay_hidden() {
        let output = "welcome\n{\"models\":[\n{\"slug\":\"a\",\"display_name\":\"A\",\"visibility\":\"list\"},\n{\"slug\":\"b\",\"display_name\":\"B\",\"visibility\":\"hide\"}]}";
        assert_eq!(pairs(codex_models(&lines(output))), expected("a", "A"));
        assert!(codex_models(&lines("error")).is_empty());
    }

    #[test]
    fn only_rows_of_agy_with_a_name_are_models() {
        let output = "Fetching available models...\ngemini-4-neon-high\tGemini Neon (High)";
        assert_eq!(
            pairs(agy_models(&lines(output))),
            expected("gemini-4-neon-high", "Gemini Neon (High)")
        );
    }
}
