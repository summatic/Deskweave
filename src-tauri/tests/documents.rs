use std::fs;
use std::os::unix::fs::symlink;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};

use deskweave_lib::documents::{list, read, respond, Source};
use deskweave_lib::space::{Space, SpaceDirs};

const SECRET: &str = "canary-7f3a";

struct Fixture {
    home: PathBuf,
    own: SpaceDirs,
    other: SpaceDirs,
}

impl Fixture {
    fn new() -> Self {
        static COUNT: AtomicU32 = AtomicU32::new(0);
        let name = format!(
            "dw-docs-{}-{}",
            std::process::id(),
            COUNT.fetch_add(1, Ordering::Relaxed)
        );
        let home = std::env::temp_dir().join(name);
        fs::create_dir_all(&home).unwrap();
        let own = SpaceDirs::new(&home, Space::Personal);
        let other = SpaceDirs::new(&home, Space::Work);
        own.prepare(&other).unwrap();
        other.prepare(&own).unwrap();
        fs::write(other.brain.join("secret.md"), SECRET).unwrap();
        Self { home, own, other }
    }

    fn paths(&self, source: Source) -> Vec<String> {
        let mut paths: Vec<_> = list(&self.own, source)
            .unwrap()
            .entries
            .into_iter()
            .map(|entry| entry.path)
            .collect();
        paths.sort();
        paths
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.home);
    }
}

#[test]
fn lists_and_reads_only_this_spaces_documents() {
    let space = Fixture::new();
    fs::create_dir_all(space.own.brain.join("회의/.git")).unwrap();
    fs::write(space.own.brain.join("회의/첫 메모.md"), "# 안녕").unwrap();
    fs::write(space.own.brain.join("회의/.git/x.md"), "").unwrap();
    fs::write(space.own.brain.join("page.html"), "").unwrap();
    fs::write(space.own.artifacts.join("page.html"), "<p>").unwrap();

    assert_eq!(space.paths(Source::Brain), ["README.md", "회의/첫 메모.md"]);
    assert_eq!(space.paths(Source::Artifacts), ["page.html"]);
    assert_eq!(
        read(&space.own, Source::Brain, "회의/첫 메모.md").unwrap(),
        "# 안녕".as_bytes()
    );
}

#[test]
fn names_every_folder_but_hidden_ones_and_links() {
    let space = Fixture::new();
    let brain = &space.own.brain;
    fs::create_dir_all(brain.join("요리/찌개")).unwrap();
    fs::create_dir_all(brain.join(".obsidian/plugins")).unwrap();
    fs::create_dir_all(brain.join("node_modules/x")).unwrap();
    symlink(&space.other.brain, brain.join("link")).unwrap();

    let listing = list(&space.own, Source::Brain).unwrap();
    let mut folders = listing.folders;
    folders.sort();
    assert_eq!(folders, ["요리", "요리/찌개"]);
    assert_eq!(&listing.root, brain);
}

#[test]
fn a_missing_folder_is_empty() {
    let space = Fixture::new();
    fs::remove_dir_all(&space.own.artifacts).unwrap();
    assert!(space.paths(Source::Artifacts).is_empty());
}

#[test]
fn links_and_odd_paths_never_reach_the_other_space() {
    let space = Fixture::new();
    let brain = &space.own.brain;
    symlink(space.other.brain.join("secret.md"), brain.join("file.md")).unwrap();
    symlink(&space.other.brain, brain.join("folder")).unwrap();
    assert_eq!(space.paths(Source::Brain), ["README.md"]);

    let absolute = space.other.brain.join("secret.md");
    for path in [
        "file.md",
        "folder/secret.md",
        "../../work/second-brain/secret.md",
        absolute.to_str().unwrap(),
        ".git/config",
        "",
    ] {
        assert!(read(&space.own, Source::Brain, path).is_err(), "{path}");
    }
    for path in [
        "/..%2F..%2Fwork%2Fsecond-brain%2Fsecret.md",
        "/%2e%2e/%2e%2e/work/second-brain/secret.md",
        "/folder/secret.md",
    ] {
        let response = respond(&space.own, Source::Brain, path);
        assert_eq!(response.status(), 404, "{path}");
    }

    // The whole folder swapped for a link to the other space.
    fs::remove_dir_all(brain).unwrap();
    symlink(&space.other.brain, brain).unwrap();
    assert!(list(&space.own, Source::Brain).is_err());
    assert!(read(&space.own, Source::Brain, "secret.md").is_err());
}

#[test]
fn a_named_pipe_does_not_hang_the_app() {
    let space = Fixture::new();
    let pipe = space.own.brain.join("pipe.md");
    let status = std::process::Command::new("mkfifo").arg(&pipe).status();
    assert!(status.unwrap().success());
    assert!(read(&space.own, Source::Brain, "pipe.md").is_err());
}

#[test]
fn pages_are_served_sandboxed() {
    let space = Fixture::new();
    fs::write(space.own.artifacts.join("보고서 1.html"), "<p>ok").unwrap();
    let response = respond(
        &space.own,
        Source::Artifacts,
        "/%EB%B3%B4%EA%B3%A0%EC%84%9C%201.html",
    );
    assert_eq!(response.status(), 200);
    assert_eq!(response.body(), b"<p>ok");
    let policy = response.headers()["Content-Security-Policy"]
        .to_str()
        .unwrap();
    assert!(policy.starts_with("sandbox allow-scripts;"));
    assert!(!policy.contains("allow-same-origin"));
}
