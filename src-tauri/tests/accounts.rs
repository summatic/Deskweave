//! Asks the real Claude Code and Codex, signed out, so that a change in their interfaces shows up.

use deskweave_lib::accounts;
use deskweave_lib::space::{Space, SpaceDirs};

fn installed(program: &str) -> bool {
    std::env::split_paths(&std::env::var_os("PATH").unwrap()).any(|dir| dir.join(program).is_file())
}

#[test]
fn signed_out_agents_say_so() {
    let home = std::env::temp_dir().join(format!("dw-accounts-{}", std::process::id()));
    let dirs = SpaceDirs::new(&home, Space::Work);
    dirs.prepare(&SpaceDirs::new(&home, Space::Personal))
        .unwrap();
    let status = accounts::status(&dirs);
    std::fs::remove_dir_all(&home).unwrap();

    assert_eq!(status.warnings, [] as [&str; 0]);
    if installed("claude") {
        assert_eq!(status.claude.error, None);
        assert_eq!(status.claude.auth.unwrap()["loggedIn"], false);
        assert_eq!(status.claude.usage.unwrap()["rate_limits_available"], false);
    }
    if installed("codex") {
        assert_eq!(status.codex.error, None);
        let account = status.codex.account.unwrap();
        assert!(account
            .get("account")
            .is_some_and(|account| account.is_null()));
        assert_eq!(status.codex.limits, None);
    }
}
