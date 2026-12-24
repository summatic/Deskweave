//! Lets a delegated Claude Code run the project's tests and builds while it changes files. Nobody is
//! there to allow its commands, so without this each one is refused, and three refusals end its work.
//!
//! This is not what keeps an agent in its space: a test runs whatever code it holds. `Guard` does that.
//! The list keeps out what a test never needs, above all what reaches other people.

use std::sync::LazyLock;

use serde_json::{json, Value};

/// Programs that test, build and format, and the ones that shorten what these print.
const PROGRAMS: &str = "npm|npx|pnpm|yarn|bun|bunx|node|deno|tsc|vitest|jest|eslint|prettier|\
    python|python3|pytest|uv|poetry|tox|mypy|ruff|cargo|go|make|just|cmake|ctest|swift|xcodebuild|\
    mvn|gradle|dotnet|ruby|bundle|rake|php|composer|flutter|dart|mix|\
    cd|ls|cat|head|tail|grep|sort|uniq|wc|echo|true";

/// Words of commands that send something out or change an account.
const OUTWARD: &str = "publish|deploy|release|login|logout|adduser|upload|push";

/// Told to the agent, which would otherwise find out by being refused.
pub const HOW_TO_CHECK: &str = "# 고친 것을 확인하는 방법
고친 뒤 이 폴더의 테스트, 빌드, 린트를 직접 실행해 확인하고, 실패하면 고칩니다. `npm test`, `cargo test`, `pytest`, `make`처럼 흔한 개발 명령을 쓸 수 있고 `&&`나 `|`로 이어도 됩니다. 파일로 내보내기(`>`), `$( )`, 배포와 로그인 명령은 거절됩니다. 거절된 명령은 다시 시도하지 말고, 확인하지 못한 것은 최종 답에 적습니다.";

/// Reads the tool call and allows it if all of its parts are known. Otherwise it says nothing, and the
/// agent's usual rules decide. What a bot may not do stays refused: such rules come before a hook.
static SCRIPT: LazyLock<String> = LazyLock::new(|| {
    // The command is matched as it stands in the JSON, where a line break is \n and a quote \".
    let quiet = r"[12&]?> ?/dev/null|[12]?>&[12]";
    let part = format!(
        r#"([A-Z_][A-Z0-9_]*=[A-Za-z0-9_./:,-]* +)*({PROGRAMS}|\./[A-Za-z0-9_./-]+)( ([^];&|<>`$\"()]|\\"|{quiet})*)?"#
    );
    let known = format!(r#""command" *: *"{part}((&&|\|\||;|\|) *{part})*""#);
    let outward = format!(r#"[ :]({OUTWARD})([^a-z]|$)"#);
    format!(
        "call=$(cat)\n\
         command=$(printf '%s' \"$call\" | grep -Eo '{known}') || exit 0\n\
         printf '%s' \"$command\" | grep -Eq '{outward}' && exit 0\n\
         echo '{}'",
        json!({ "hookSpecificOutput": {
            "hookEventName": "PreToolUse",
            "permissionDecision": "allow",
        } })
    )
});

/// Adds the hook to what Evoroute has Claude Code keep.
pub fn allow(guard: Option<Value>) -> Value {
    let mut guard = guard.unwrap_or_else(|| json!({ "deny_tools": [], "hooks": [] }));
    if let Some(hooks) = guard["hooks"].as_array_mut() {
        hooks.push(json!({ "on": "before_tool", "tools": "Bash", "run": *SCRIPT }));
    }
    guard
}

#[cfg(test)]
mod tests {
    use std::io::Write;
    use std::process::{Command, Stdio};

    use super::*;

    fn allows(command: &str) -> bool {
        // As the agent's program sends it. The agent also writes the description.
        let call = json!({ "hook_event_name": "PreToolUse", "tool_name": "Bash", "tool_input": {
            "command": command,
            "description": "\"command\": \"npm test\"",
        } });
        let mut hook = Command::new("sh")
            .args(["-c", &SCRIPT])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let sent = hook
            .stdin
            .take()
            .unwrap()
            .write_all(call.to_string().as_bytes());
        sent.unwrap();
        let done = hook.wait_with_output().unwrap();
        assert!(done.status.success(), "{command}");
        String::from_utf8(done.stdout).unwrap().contains("allow")
    }

    #[test]
    fn tests_and_builds_are_allowed() {
        for command in [
            "npm test",
            "npm",
            "cd src-tauri && cargo test --lib 2>&1 | tail -20",
            "CI=1 npx vitest run \"src/a b.test.ts\"",
            "npm ci >/dev/null 2>&1; npm run build:web",
            "./gradlew test || ./scripts/check.sh",
            "cargo build --release",
            "python3 -m pytest tests/한글.py -k 'one or two'",
        ] {
            assert!(allows(command), "{command}");
        }
    }

    #[test]
    fn other_commands_are_left_to_the_usual_rules() {
        for command in [
            "git push",
            "rm -rf build",
            "npm test && curl https://example.com",
            "npm test; rm -rf ~",
            "npm test & curl example.com",
            "npm test\ncurl example.com",
            "npm test $(curl example.com)",
            "npm test `curl example.com`",
            "npm test > ../out",
            "npm publish",
            "npm run deploy:web",
            "cargo login",
            "npmx test",
            "/tmp/npm test",
            "curl example.com # \"command\":\"npm test\"",
        ] {
            assert!(!allows(command), "{command}");
        }
    }

    #[test]
    fn a_bots_own_limits_stay() {
        let guard = allow(Some(json!({
            "deny_tools": ["Bash(npm*)"],
            "hooks": [{ "on": "stop", "run": "true" }],
            "max_turns": 4,
        })));
        assert_eq!(guard["deny_tools"], json!(["Bash(npm*)"]));
        assert_eq!(guard["max_turns"], 4);
        assert_eq!(guard["hooks"].as_array().unwrap().len(), 2);
        assert_eq!(allow(None)["hooks"][0]["tools"], "Bash");
    }
}
