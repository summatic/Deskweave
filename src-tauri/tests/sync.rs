//! Runs real git against a local bare repository that stands in for GitHub.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use deskweave_lib::guard::Guard;
use deskweave_lib::space::{Space, SpaceDirs};
use deskweave_lib::sync::Sync;

struct Setup {
    base: PathBuf,
    home: PathBuf,
    own: SpaceDirs,
    sync: Sync,
}

impl Setup {
    fn new(name: &str) -> Self {
        let base = std::env::temp_dir().join(format!("dw-sync-{name}-{}", std::process::id()));
        let home = base.join("home");
        fs::create_dir_all(&home).unwrap();
        let home = home.canonicalize().unwrap();
        let (own, other) = (
            SpaceDirs::new(&home, Space::Personal),
            SpaceDirs::new(&home, Space::Work),
        );
        own.prepare(&other).unwrap();
        git(
            &base,
            &["init", "-q", "--bare", "-b", "trunk", "remote.git"],
        );
        git(&base, &["clone", "-q", "remote.git", "elsewhere"]);
        let sync = Sync::new(&home, Space::Personal);
        Self {
            base,
            home,
            own,
            sync,
        }
    }

    fn connect(&self) {
        let remote = self.base.join("remote.git");
        self.sync.connect(None, remote.to_str().unwrap()).unwrap();
    }

    fn sync(&self) -> Vec<String> {
        self.sync.run(None).unwrap().replaced
    }

    /// Another computer changes the repository.
    fn push_elsewhere(&self, change: impl Fn(&Path)) {
        let clone = self.base.join("elsewhere");
        let _ = Command::new("git")
            .args(["pull", "-q", "origin", "trunk"])
            .current_dir(&clone)
            .output();
        change(&clone);
        git(&clone, &["add", "-A"]);
        git(&clone, &["commit", "-qm", "elsewhere"]);
        git(&clone, &["push", "-q", "origin", "HEAD:trunk"]);
    }

    fn remote_file(&self, path: &str) -> Option<String> {
        let output = Command::new("git")
            .args(["show", &format!("trunk:{path}")])
            .current_dir(self.base.join("remote.git"))
            .output()
            .unwrap();
        output
            .status
            .success()
            .then(|| String::from_utf8(output.stdout).unwrap())
    }

    fn write(&self, path: &str, text: &str) {
        fs::write(self.own.brain.join(path), text).unwrap();
    }

    fn read(&self, path: &str) -> String {
        fs::read_to_string(self.own.brain.join(path)).unwrap()
    }
}

impl Drop for Setup {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.base);
    }
}

fn git(dir: &Path, args: &[&str]) {
    let status = Command::new("git")
        .args(["-c", "user.name=t", "-c", "user.email=t@t.invalid"])
        .args(args)
        .current_dir(dir)
        .status();
    assert!(status.unwrap().success(), "git {args:?}");
}

#[test]
fn both_sides_end_up_the_same_and_the_repository_wins_conflicts() {
    let setup = Setup::new("merge");
    setup.push_elsewhere(|clone| {
        fs::write(clone.join("README.md"), "repository\n").unwrap();
        fs::write(clone.join("old.md"), "old\n").unwrap();
    });
    setup.write("메모.md", "local\n");
    setup.connect();

    // The starter README differs from the repository's.
    assert_eq!(setup.sync(), ["README.md"]);
    assert_eq!(setup.read("README.md"), "repository\n");
    assert_eq!(setup.read("old.md"), "old\n");
    assert_eq!(setup.remote_file("메모.md").as_deref(), Some("local\n"));

    // Separate changes merge, including a deletion.
    setup.push_elsewhere(|clone| fs::write(clone.join("new.md"), "new\n").unwrap());
    fs::remove_file(setup.own.brain.join("old.md")).unwrap();
    assert!(setup.sync().is_empty());
    assert_eq!(setup.read("new.md"), "new\n");
    assert_eq!(setup.remote_file("old.md"), None);

    // The same file changed on one side and was deleted on the other.
    setup.push_elsewhere(|clone| {
        fs::remove_file(clone.join("메모.md")).unwrap();
        fs::write(clone.join("new.md"), "theirs\n").unwrap();
    });
    setup.write("메모.md", "local 2\n");
    setup.write("new.md", "ours\n");
    let mut replaced = setup.sync();
    replaced.sort();
    assert_eq!(replaced, ["new.md", "메모.md"]);
    assert_eq!(setup.read("new.md"), "theirs\n");
    assert!(!setup.own.brain.join("메모.md").exists());
    assert!(setup.sync().is_empty());
}

#[test]
fn an_empty_repository_receives_the_folder() {
    let setup = Setup::new("empty");
    setup.connect();
    setup.sync();
    let branches = Command::new("git")
        .args(["ls-tree", "--name-only", "main"])
        .current_dir(setup.base.join("remote.git"))
        .output()
        .unwrap();
    assert_eq!(String::from_utf8(branches.stdout).unwrap(), "README.md\n");
}

#[test]
fn agents_can_neither_change_nor_cross_read_the_git_directory() {
    let setup = Setup::new("guard");
    setup.connect();
    setup.sync();
    let config = setup.own.sync.join("config");
    let before = fs::read_to_string(&config).unwrap();
    let run = |space: Space, script: String| {
        let own = SpaceDirs::new(&setup.home, space);
        let other = SpaceDirs::new(&setup.home, space.other());
        let guard = Guard::new(&setup.home, &own, &other).unwrap();
        let mut command = guard.command("sh").unwrap();
        command.args(["-c", &script]).output().unwrap()
    };
    run(Space::Personal, format!("echo x >> '{}'", config.display()));
    assert_eq!(fs::read_to_string(&config).unwrap(), before);
    let output = run(Space::Work, format!("cat '{}'", config.display()));
    assert!(output.stdout.is_empty() && !output.status.success());
}

#[test]
fn a_second_brain_that_is_a_link_is_not_uploaded() {
    let setup = Setup::new("link");
    setup.connect();
    let private = setup.home.join("private");
    fs::create_dir(&private).unwrap();
    fs::remove_dir_all(&setup.own.brain).unwrap();
    std::os::unix::fs::symlink(&private, &setup.own.brain).unwrap();
    assert!(setup.sync.run(None).is_err());
}

#[test]
fn another_repository_takes_over_only_if_it_works() {
    let setup = Setup::new("replace");
    setup.connect();
    setup.sync();
    let first = setup.sync.remote();
    git(
        &setup.base,
        &["init", "-q", "--bare", "-b", "main", "b.git"],
    );
    let second = setup.base.join("b.git").display().to_string();

    let failed = setup.sync.replace(|| {
        setup.sync.connect(None, &second)?;
        Err::<(), _>("no right to write".to_string())
    });
    assert!(failed.is_err());
    assert_eq!(setup.sync.remote(), first);
    setup.write("메모.md", "still synced\n");
    assert!(setup.sync().is_empty());

    setup
        .sync
        .replace(|| {
            setup.sync.connect(None, &second)?;
            setup.sync.run(None)
        })
        .unwrap();
    assert_eq!(setup.sync.remote(), Some(second));
    assert_eq!(setup.read("메모.md"), "still synced\n");
    assert!(!setup.own.settings.join("sync-before").exists());
}

#[test]
fn a_repository_inside_is_named_because_git_leaves_out_its_files() {
    let setup = Setup::new("nested");
    setup.connect();
    let inner = setup.own.brain.join("안쪽");
    fs::create_dir(&inner).unwrap();
    fs::write(inner.join("a.md"), "a").unwrap();
    git(&inner, &["init", "-q"]);
    git(&inner, &["add", "-A"]);
    git(&inner, &["commit", "-qm", "inner"]);
    let outcome = setup.sync.run(None).unwrap();
    assert_eq!(outcome.left_out, ["안쪽"]);
    assert_eq!(setup.remote_file("안쪽/a.md"), None);
}
