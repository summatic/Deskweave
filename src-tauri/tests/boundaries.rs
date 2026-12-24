//! Keeps `src/core` free of everything around it, so that what the app decides can be read, tested
//! and changed without a program, a file or the network.

use std::fs;
use std::path::{Path, PathBuf};

/// What a rule may use of the standard library. The clock is not here: the time is handed in.
const STD: &[&str] = &[
    "collections",
    "fmt",
    "marker",
    "ops",
    "path",
    "slice",
    "sync",
    "time::Duration",
];
/// A path may be compared and shown, but not looked up on the disk.
const LOOKS: &[&str] = &[
    ".canonicalize(",
    ".exists(",
    ".is_dir(",
    ".is_file(",
    ".is_symlink(",
    ".metadata(",
    ".read_dir(",
    ".read_link(",
    ".symlink_metadata(",
    ".try_exists(",
];
const CRATES: &[&str] = &["serde", "serde_json"];

fn sources(folder: &Path) -> Vec<PathBuf> {
    let entries = fs::read_dir(folder).unwrap().map(|it| it.unwrap().path());
    entries
        .flat_map(|path| {
            if path.is_dir() {
                sources(&path)
            } else {
                vec![path]
            }
        })
        .collect()
}

/// The crates that the app is built with, as code names them.
fn crates() -> Vec<String> {
    let manifest = fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/Cargo.toml")).unwrap();
    let mut listed = false;
    let mut names = Vec::new();
    for line in manifest.lines() {
        if line.starts_with('[') {
            listed = line.contains("dependencies");
        } else if let Some((name, _)) = line.split_once('=').filter(|_| listed) {
            names.push(name.trim().replace('-', "_"));
        }
    }
    names
}

/// The paths in `code` that lead out of the core, not only those of a `use`.
fn ways_out(code: &str, crates: &[String]) -> Vec<String> {
    let code: String = code
        .lines()
        .map(|line| line.split("//").next().unwrap_or_default())
        .collect::<Vec<_>>()
        .join("\n");
    let looks = LOOKS.iter().filter(|look| code.contains(*look));
    let mut found: Vec<String> = looks.map(|look| look.to_string()).collect();
    for (at, _) in code.match_indices("::") {
        let is_name = |c: char| c.is_alphanumeric() || c == '_';
        let before = &code[..at];
        let name = &before[before.trim_end_matches(is_name).len()..];
        let rest = &code[at + 2..];
        let begins = |path: &str| {
            rest.strip_prefix(path)
                .is_some_and(|after| !after.starts_with(is_name))
        };
        let allowed = match name {
            "crate" => begins("core"),
            "super" => !begins("super"),
            "std" => STD.iter().any(|path| begins(path)),
            other => CRATES.contains(&other) || !crates.iter().any(|it| it == other),
        };
        if !allowed {
            let end = rest.find(['\n', ';', '(']).unwrap_or(rest.len());
            found.push(format!("{name}::{}", &rest[..end]));
        }
    }
    found
}

#[test]
fn the_core_uses_nothing_around_it() {
    let crates = crates();
    assert!(crates.iter().any(|name| name == "tauri"));
    let files = sources(Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/src/core")));
    assert!(files.len() > 1);
    for file in files {
        let found = ways_out(&fs::read_to_string(&file).unwrap(), &crates);
        assert!(found.is_empty(), "{}: {found:?}", file.display());
    }
}

#[test]
fn a_way_out_is_found_wherever_it_is_written() {
    let crates = crates();
    for code in [
        "use crate::call::Caller;",
        "use crate::{call, core};",
        "fn f() { crate::accounts::status(&own) }",
        "use super::super::desk;",
        "use std::{fs, io};",
        "let text = std::fs::read(path);",
        "std::env::var(\"HOME\")",
        "std::time::SystemTime::now()",
        "use tauri::State;",
        "rusqlite::params![]",
        "path.is_dir()",
    ] {
        assert_eq!(ways_out(code, &crates).len(), 1, "{code}");
    }
    for code in [
        "use super::agent::Choice;",
        "use crate::core::agent::Choice;",
        "use std::collections::{HashMap, HashSet};",
        "serde_json::json!({})",
        "Agent::Claude // not crate::call",
    ] {
        assert!(ways_out(code, &crates).is_empty(), "{code}");
    }
}
