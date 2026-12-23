//! Lets the real Herdr recognise an agent. The agent is a script that draws Claude Code's screens.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::process::Command;
use std::time::{Duration, Instant};

use deskweave_lib::attention::{terminals, Item, Turn};
use deskweave_lib::herdr::Herdr;
use deskweave_lib::space::{Space, SpaceDirs};

const AGENT: &str = r#"#!/bin/bash
printf '\033]0;✳ Fix login\007'
clear
printf 'Bash command\n  rm -rf build\n\nDo you want to proceed?\n❯ 1. Yes\n  2. No\n\nEsc to cancel · Tab to amend\n'
read -r
clear
printf '\033]0;⠋ Fix login\007'
printf '✽ Thinking…\n'
sleep 6
clear
printf '\033]0;✳ Fix login\007'
rule=────────────────────────────────────────
printf 'Done.\n\n%s\n❯ \n%s\n  ? for shortcuts\n' $rule $rule
read -r
"#;

struct Home(PathBuf);

impl Drop for Home {
    fn drop(&mut self) {
        for space in Space::ALL {
            let _ = herdr(space, &["server", "stop"]);
        }
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn herdr(space: Space, args: &[&str]) -> std::process::Output {
    Command::new("herdr")
        .args(["--session", &space.session()])
        .args(args)
        .output()
        .unwrap()
}

fn wait_for(home: &Home, turn: Turn) -> Item {
    let deadline = Instant::now() + Duration::from_secs(20);
    let mut last = Vec::new();
    while Instant::now() < deadline {
        last = terminals(&home.0, Space::Personal).unwrap();
        if let Some(item) = last.iter().find(|item| item.turn == turn) {
            return item.clone();
        }
        std::thread::sleep(Duration::from_millis(200));
    }
    panic!("no {turn:?} among {last:?}");
}

#[test]
fn an_agent_started_by_hand_is_seen_in_its_own_space_only() {
    // Unix socket paths are limited to about 100 bytes, so the folder has to be short.
    let home = Home(PathBuf::from(format!("/tmp/dw-a-{}", std::process::id())));
    fs::create_dir_all(&home.0).unwrap();
    std::env::set_var("HOME", &home.0);
    std::env::remove_var("XDG_CONFIG_HOME");

    // Before any terminal was opened, nothing waits. That is not an error.
    assert_eq!(terminals(&home.0, Space::Personal), Ok(vec![]));

    for space in Space::ALL {
        let herdr = Herdr::new(&home.0, space).unwrap();
        herdr.ensure_server().unwrap();
        herdr.create_pane().unwrap();
    }
    let script = SpaceDirs::new(&home.0, Space::Personal).root.join("claude");
    fs::write(&script, AGENT).unwrap();
    fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).unwrap();
    herdr(
        Space::Personal,
        &["pane", "run", "w1:p1", script.to_str().unwrap()],
    );

    let question = wait_for(&home, Turn::Answer);
    assert_eq!(question.agent, "Claude Code");
    assert_eq!(question.title, "Fix login");
    assert_eq!(question.open.params["terminal"], "w1:p1");
    let detail = question.detail.unwrap();
    assert!(detail.contains("Do you want to proceed?"), "{detail}");
    assert_eq!(terminals(&home.0, Space::Work), Ok(vec![]));

    herdr(Space::Personal, &["pane", "send-keys", "w1:p1", "enter"]);
    wait_for(&home, Turn::Working);
    let done = wait_for(&home, Turn::Done);
    assert_ne!(done.id, question.id);
}
