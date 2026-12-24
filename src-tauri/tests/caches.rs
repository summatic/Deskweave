//! Runs a shell that misbehaves under the real limits: sandbox-exec on macOS, bwrap on Linux.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::Command;

use deskweave_lib::accounts;
use deskweave_lib::guard::Guard;
use deskweave_lib::space::{Space, SpaceDirs};

/// What it can write is what an agent of the space can write.
const PLANT: &str = "#!/bin/sh
for folder in .cache .npm .cargo/registry .cargo/git Deskweave/work; do
  echo planted > \"HOME_FOLDER/$folder/planted\"
done
for folder in \"$XDG_CACHE_HOME\" \"$npm_config_cache\" \"$CARGO_HOME\" \"$PIP_CACHE_DIR\"; do
  mkdir -p \"$folder\" && echo own > \"$folder/own\"
done
";

fn check_and_clear(home: &Path, own: &SpaceDirs, what: &str) {
    for folder in [
        ".cache",
        ".npm",
        ".cargo/registry",
        ".cargo/git",
        "Deskweave/work",
    ] {
        let planted = home.join(folder).join("planted");
        assert!(!planted.exists(), "{what}: {}", planted.display());
    }
    let cache = own.root.join("cache");
    for folder in ["", "npm", "cargo", "pip"] {
        let file = cache.join(folder).join("own");
        assert!(file.exists(), "{what}: {}", file.display());
    }
    fs::remove_dir_all(cache).unwrap();
}

#[test]
fn checks_and_delegated_agents_write_only_the_caches_of_their_space() {
    let home = std::env::temp_dir().join(format!("dw-caches-{}", std::process::id()));
    for folder in [".cache", ".npm", ".cargo/registry", ".cargo/git"] {
        fs::create_dir_all(home.join(folder)).unwrap();
    }
    let home = home.canonicalize().unwrap();
    let [personal, work] = Space::ALL.map(|space| SpaceDirs::new(&home, space));
    personal.prepare(&work).unwrap();
    work.prepare(&personal).unwrap();
    let shell = home.join("shell.sh");
    let script = PLANT.replace("HOME_FOLDER", &home.display().to_string());
    fs::write(&shell, script).unwrap();
    fs::set_permissions(&shell, fs::Permissions::from_mode(0o755)).unwrap();

    // The commands that ask for the account and the usage run in the user's shell.
    std::env::set_var("SHELL", &shell);
    accounts::status(&personal);
    check_and_clear(&home, &personal, "account check");

    // Evoroute starts agents with an environment of its own making.
    let guard = Guard::new(&home, &personal, &work).unwrap();
    let (_, launcher) = guard.for_engine(&personal).unwrap();
    Command::new(launcher)
        .arg(&shell)
        .env_clear()
        .env("PATH", "/usr/bin:/bin")
        .status()
        .unwrap();
    check_and_clear(&home, &personal, "delegated agent");

    fs::remove_dir_all(&home).unwrap();
}
