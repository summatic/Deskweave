//! Uses the login keychain, so it is ignored by default: on a Mac in use it shows a dialog when
//! another program tries to read the test item. Run with `cargo test --test keychain -- --ignored`.
#![cfg(target_os = "macos")]

use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use deskweave_lib::secrets;
use deskweave_lib::space::Space;

const NAME: &str = "deskweave-test";
const VALUE: &str = "canary-51c2";

/// What a terminal in any window could try. Gives up after a while, because macOS may ask first.
fn read_with_security_tool(service: &str) -> String {
    let mut child = Command::new("/usr/bin/security")
        .args(["find-generic-password", "-w", "-s", service, "-a", NAME])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(10);
    while child.try_wait().unwrap().is_none() && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(100));
    }
    let _ = child.kill();
    String::from_utf8(child.wait_with_output().unwrap().stdout).unwrap()
}

#[test]
#[ignore]
fn tokens_are_separate_and_other_programs_cannot_read_them() {
    secrets::set(Space::Personal, NAME, "old").unwrap();
    secrets::set(Space::Personal, NAME, VALUE).unwrap();
    assert_eq!(
        secrets::get(Space::Personal, NAME).unwrap().as_deref(),
        Some(VALUE)
    );
    assert_eq!(secrets::get(Space::Work, NAME).unwrap(), None);

    let stolen = read_with_security_tool("app.deskweave.personal");
    secrets::delete(Space::Personal, NAME).unwrap();
    secrets::delete(Space::Personal, NAME).unwrap();
    assert_eq!(secrets::get(Space::Personal, NAME).unwrap(), None);
    assert!(!stolen.contains(VALUE));

    // The same read works on an item that `security` created, so the check above means something.
    let control = "app.deskweave.control";
    let add = [
        "add-generic-password",
        "-U",
        "-s",
        control,
        "-a",
        NAME,
        "-w",
        VALUE,
    ];
    assert!(Command::new("/usr/bin/security")
        .args(add)
        .status()
        .unwrap()
        .success());
    let readable = read_with_security_tool(control);
    let delete = ["delete-generic-password", "-s", control, "-a", NAME];
    Command::new("/usr/bin/security")
        .args(delete)
        .output()
        .unwrap();
    assert_eq!(readable.trim(), VALUE);
}
