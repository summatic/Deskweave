//! Reports which account each agent uses, as seen from a shell in the space's terminal.

use std::fs;
use std::io::Read;
use std::path::Path;
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use serde::Serialize;
use serde_json::Value;

use crate::space::SpaceDirs;

const TIMEOUT: Duration = Duration::from_secs(20);
const MARK: &str = "__deskweave__";

#[derive(Debug, Serialize)]
pub struct AccountStatus {
    claude: String,
    codex: String,
    warnings: Vec<String>,
}

/// Uses an interactive login shell because the user's shell files can override the space's
/// environment. That is exactly the mistake this check has to catch.
pub fn status(dirs: &SpaceDirs) -> Result<AccountStatus, String> {
    let script = format!(
        "printf '\\n{MARK}%s\\n' \"$CLAUDE_CONFIG_DIR\" \"$CODEX_HOME\" \
         \"${{ANTHROPIC_API_KEY:+set}}${{ANTHROPIC_AUTH_TOKEN:+set}}\" \"${{OPENAI_API_KEY:+set}}\"; \
         printf '{MARK}'; claude auth status --text 2>&1 </dev/null; \
         printf '\\n{MARK}'; codex login status 2>&1 </dev/null"
    );
    let shell = std::env::var("SHELL").unwrap_or_else(|_| "/bin/zsh".to_string());
    let mut command = Command::new(shell);
    dirs.apply_env(&mut command);
    command.args(["-l", "-i", "-c", &script]);
    let output = run(command)?;
    let mut status =
        parse(&output, dirs).ok_or_else(|| "계정 상태를 읽지 못했습니다.".to_string())?;
    if let Some(account) = codex_account(&dirs.codex) {
        status.codex = format!("{} ({account})", status.codex);
    }
    Ok(status)
}

/// `codex login status` says only that someone is signed in, so the account comes from the sign-in
/// file. Its ID token is shown, not trusted, so the signature is not checked.
fn codex_account(codex_home: &Path) -> Option<String> {
    let auth: Value = serde_json::from_slice(&fs::read(codex_home.join("auth.json")).ok()?).ok()?;
    let payload = auth["tokens"]["id_token"].as_str()?.split('.').nth(1)?;
    let claims: Value = serde_json::from_slice(&URL_SAFE_NO_PAD.decode(payload).ok()?).ok()?;
    let email = claims["email"].as_str()?;
    match claims["https://api.openai.com/auth"]["chatgpt_plan_type"].as_str() {
        Some(plan) => Some(format!("{email}, {plan}")),
        None => Some(email.to_string()),
    }
}

fn parse(output: &str, dirs: &SpaceDirs) -> Option<AccountStatus> {
    let mut parts = output.split(MARK).skip(1).map(str::trim);
    let claude_dir = parts.next()?;
    let codex_dir = parts.next()?;
    let anthropic_key = parts.next()?;
    let openai_key = parts.next()?;
    let claude = parts.next()?.to_string();
    let codex = parts.next()?.to_string();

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
    Some(AccountStatus {
        claude,
        codex,
        warnings,
    })
}

fn run(mut command: Command) -> Result<String, String> {
    let mut child = command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|err| format!("셸 실행 실패: {err}"))?;
    let mut stdout = child.stdout.take().expect("stdout is piped");
    let reader = thread::spawn(move || {
        let mut bytes = Vec::new();
        let _ = stdout.read_to_end(&mut bytes);
        String::from_utf8_lossy(&bytes).into_owned()
    });
    let deadline = Instant::now() + TIMEOUT;
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) if Instant::now() < deadline => thread::sleep(Duration::from_millis(50)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return Err("계정 확인이 20초 안에 끝나지 않았습니다.".to_string());
            }
        }
    }
    reader
        .join()
        .map_err(|_| "계정 확인 출력을 읽지 못했습니다.".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::space::Space;

    #[test]
    fn names_the_codex_account_from_its_sign_in_file() {
        let home = std::env::temp_dir().join(format!("dw-codex-{}", std::process::id()));
        fs::create_dir_all(&home).unwrap();
        assert_eq!(codex_account(&home), None);
        let claims = r#"{"email":"a@example.com","https://api.openai.com/auth":{"chatgpt_plan_type":"plus"}}"#;
        let token = format!("x.{}.x", URL_SAFE_NO_PAD.encode(claims));
        let auth = serde_json::json!({ "tokens": { "id_token": token } });
        fs::write(home.join("auth.json"), auth.to_string()).unwrap();
        assert_eq!(codex_account(&home).as_deref(), Some("a@example.com, plus"));
        fs::remove_dir_all(&home).unwrap();
    }

    #[test]
    fn warns_when_shell_files_override_the_space() {
        let dirs = SpaceDirs::new(Path::new("/h"), Space::Work);
        let output = format!(
            "motd\n{MARK}/other\n\n{MARK}{}\n\n{MARK}set\n\n{MARK}\n{MARK}Logged in\n\n{MARK}Not logged in",
            dirs.codex.display()
        );
        let status = parse(&output, &dirs).unwrap();
        assert_eq!(status.claude, "Logged in");
        assert_eq!(status.codex, "Not logged in");
        assert_eq!(status.warnings.len(), 2);
    }
}
