//! Asks the real Claude Code and Codex, signed out, so that a change in their interfaces shows up.

use std::path::PathBuf;
use std::sync::mpsc::channel;
use std::time::Duration;

use deskweave_lib::accounts::{self, Antigravity};
use deskweave_lib::login::{Agent, LoginEvent, Logins};
use deskweave_lib::models;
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

#[test]
fn the_real_agents_list_their_models() {
    let home = std::env::temp_dir().join(format!("dw-models-{}", std::process::id()));
    let [personal, work] = Space::ALL.map(|space| SpaceDirs::new(&home, space));
    personal.prepare(&work).unwrap();
    work.prepare(&personal).unwrap();
    let models = [&personal, &work].map(models::models);
    std::fs::remove_dir_all(&home).unwrap();

    for list in &models {
        let has_opus = list.claude.iter().any(|model| model.name == "opus");
        assert_eq!(has_opus, installed("claude"), "{list:?}");
    }
    let [personal, work] = &models;
    assert_eq!(!personal.codex.is_empty(), installed("codex"));
    assert!(work.codex.is_empty() && work.agy.is_empty());
}

/// Neither page may ask for a code, which is how it looks when an agent no longer hands over the
/// address it would give a browser.
#[test]
fn the_real_agents_hand_over_a_page_that_leads_back_to_them() {
    let home = PathBuf::from(format!("/tmp/dw-page-{}", std::process::id()));
    let [personal, work] = Space::ALL.map(|space| SpaceDirs::new(&home, space));
    personal.prepare(&work).unwrap();
    work.prepare(&personal).unwrap();
    let logins = Logins::default();
    for (program, agent) in [("claude", Agent::Claude), ("codex", Agent::Codex)] {
        if !installed(program) {
            continue;
        }
        let (sender, events) = channel();
        logins
            .start(&home, Space::Work, agent, move |event| {
                drop(sender.send(event));
            })
            .unwrap();
        let event = events.recv_timeout(Duration::from_secs(30)).unwrap();
        let LoginEvent::Link { url, needs_code } = event else {
            panic!("{program}: {event:?}");
        };
        assert!(!needs_code, "{program}: {url}");
        assert!(
            url.contains("localhost") || url.contains("127.0.0.1"),
            "{program}: {url}"
        );
    }
    drop(logins);
    std::fs::remove_dir_all(&home).unwrap();
}

#[test]
fn signed_out_windows_share_no_account() {
    let home = std::env::temp_dir().join(format!("dw-shared-{}", std::process::id()));
    let [personal, work] = Space::ALL.map(|space| SpaceDirs::new(&home, space));
    personal.prepare(&work).unwrap();
    work.prepare(&personal).unwrap();
    let connections = accounts::connections(&work, &personal);
    std::fs::remove_dir_all(&home).unwrap();
    assert_eq!(connections.antigravity, Antigravity::Blocked);
    assert_eq!(connections.shared, []);
}
