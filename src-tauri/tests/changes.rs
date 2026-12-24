//! Runs real git in a space's folder, inside the guard.

use std::fs;
use std::os::unix::fs::{symlink, PermissionsExt};
use std::path::{Path, PathBuf};
use std::process::Command;

use deskweave_lib::apply::{Applied, Work};
use deskweave_lib::changes::{Changes, Lines, Projects, Since};
use deskweave_lib::space::{Space, SpaceDirs};

struct Fixture {
    home: PathBuf,
    own: SpaceDirs,
    other: SpaceDirs,
    project: PathBuf,
    projects: Projects,
}

impl Fixture {
    /// A project with one commit that holds `kept.txt`, `gone.txt` and `old name.txt`.
    fn new(name: &str) -> Self {
        let home = std::env::temp_dir().join(format!("dw-changes-{name}-{}", std::process::id()));
        fs::create_dir_all(&home).unwrap();
        let home = home.canonicalize().unwrap();
        let own = SpaceDirs::new(&home, Space::Personal);
        let other = SpaceDirs::new(&home, Space::Work);
        own.prepare(&other).unwrap();
        other.prepare(&own).unwrap();
        let project = own.root.join("앱");
        make_project(&project);
        Self {
            projects: Projects::new(&home, Space::Personal),
            home,
            own,
            other,
            project,
        }
    }

    fn write(&self, path: &str, text: &str) {
        fs::write(self.project.join(path), text).unwrap();
    }

    fn changes(&self, since: Option<Since>) -> Changes {
        self.projects.changes(&self.project, since).unwrap()
    }

    fn patch(&self, path: &str, old_path: Option<&str>) -> String {
        let patch = self
            .projects
            .patch(&self.project, Since::Commit, path, old_path);
        patch.unwrap().text
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.home);
    }
}

fn make_project(folder: &Path) {
    fs::create_dir_all(folder).unwrap();
    git(folder, &["init", "-q", "-b", "main"]);
    fs::write(folder.join("kept.txt"), "one\ntwo\nthree\n").unwrap();
    fs::write(folder.join("gone.txt"), "bye\n").unwrap();
    fs::write(folder.join("old name.txt"), "a\nb\nc\nd\ne\nf\n").unwrap();
    fs::write(folder.join(".gitignore"), "ignored/\n").unwrap();
    commit(folder, "first");
}

fn commit(folder: &Path, message: &str) {
    git(folder, &["add", "-A"]);
    git(folder, &["commit", "-qm", message]);
}

fn git(folder: &Path, args: &[&str]) -> String {
    let output = Command::new("git")
        .args(["-c", "user.name=t", "-c", "user.email=t@t.invalid"])
        .args(args)
        .current_dir(folder)
        .output()
        .unwrap();
    assert!(output.status.success(), "git {args:?}: {output:?}");
    String::from_utf8(output.stdout).unwrap()
}

fn summary(changes: &Changes) -> Vec<String> {
    let line = |lines: Option<Lines>| match lines {
        Some(Lines { added, removed }) => format!("+{added} -{removed}"),
        None => "binary".to_string(),
    };
    changes
        .files
        .iter()
        .map(|file| format!("{} {} {}", file.status, file.path, line(file.lines)))
        .collect()
}

#[test]
fn shows_edited_new_deleted_renamed_and_binary_files() {
    let setup = Fixture::new("kinds");
    assert!(setup.changes(None).files.is_empty());
    setup.write("kept.txt", "one\n2\nthree\n");
    fs::remove_file(setup.project.join("gone.txt")).unwrap();
    git(&setup.project, &["mv", "old name.txt", "새 이름.txt"]);
    setup.write("staged.txt", "s\n");
    git(&setup.project, &["add", "staged.txt"]);
    setup.write("*new.txt", "n\n");
    fs::write(setup.project.join("picture.bin"), [0, 1, 2]).unwrap();
    fs::create_dir(setup.project.join("ignored")).unwrap();
    setup.write("ignored/x", "x");
    make_project(&setup.project.join("nested"));

    let before = git(&setup.project, &["status", "--porcelain"]);
    let changes = setup.changes(None);
    assert_eq!(
        summary(&changes),
        [
            "A *new.txt +1 -0",
            "D gone.txt +0 -1",
            "M kept.txt +1 -1",
            "A picture.bin binary",
            "A staged.txt +1 -0",
            "R 새 이름.txt +0 -0",
        ]
    );
    assert_eq!(changes.files[5].old_path.as_deref(), Some("old name.txt"));
    assert_eq!(changes.branch.as_deref(), Some("main"));
    assert_eq!(git(&setup.project, &["status", "--porcelain"]), before);

    assert!(setup
        .patch("kept.txt", None)
        .ends_with("@@ -1,3 +1,3 @@\n one\n-two\n+2\n three\n"));
    // The star is part of the name and not a pattern.
    assert!(setup
        .patch("*new.txt", None)
        .ends_with("@@ -0,0 +1 @@\n+n\n"));
    let renamed = setup.patch("새 이름.txt", Some("old name.txt"));
    assert!(renamed.contains("rename from old name.txt"), "{renamed}");
    // A folder inside the project shows the whole project.
    let nested = setup.projects.changes(&setup.project.join("ignored"), None);
    assert_eq!(nested.unwrap().files.len(), 6);
}

#[test]
fn a_project_without_commits_and_one_in_conflict_can_be_shown() {
    let setup = Fixture::new("states");
    let empty = setup.own.root.join("empty");
    fs::create_dir(&empty).unwrap();
    git(&empty, &["init", "-q"]);
    fs::write(empty.join("a"), "a\n").unwrap();
    let changes = setup.projects.changes(&empty, None).unwrap();
    assert_eq!(summary(&changes), ["A a +1 -0"]);

    git(&setup.project, &["switch", "-qc", "side"]);
    setup.write("kept.txt", "side\n");
    commit(&setup.project, "side");
    git(&setup.project, &["switch", "-q", "main"]);
    setup.write("kept.txt", "main\n");
    commit(&setup.project, "main");
    let merge = Command::new("git")
        .args(["merge", "side"])
        .current_dir(&setup.project)
        .output();
    assert!(!merge.unwrap().status.success());
    let changes = setup.changes(None);
    assert_eq!(changes.files.len(), 1, "{changes:?}");
    assert_eq!(changes.files[0].path, "kept.txt");
    assert!(setup.patch("kept.txt", None).contains("+<<<<<<< HEAD"));
}

#[test]
fn commits_of_a_branch_can_be_included() {
    let setup = Fixture::new("branch");
    assert_eq!(setup.changes(None).choices, [Since::Commit]);
    git(&setup.project, &["switch", "-qc", "develop"]);
    setup.write("develop.txt", "d\n");
    commit(&setup.project, "develop");
    git(&setup.project, &["switch", "-qc", "feature"]);
    setup.write("feature.txt", "f\n");
    commit(&setup.project, "feature");
    setup.write("kept.txt", "one\n");

    let changes = setup.changes(None);
    assert_eq!(changes.choices, [Since::Commit, Since::Branch]);
    assert_eq!(summary(&changes), ["M kept.txt +0 -2"]);
    // Counted from develop, which is closer than main.
    let changes = setup.changes(Some(Since::Branch));
    assert_eq!(
        summary(&changes),
        ["A feature.txt +1 -0", "M kept.txt +0 -2"]
    );
}

#[test]
fn a_delegated_job_is_compared_with_where_it_began() {
    let setup = Fixture::new("job");
    // As Evoroute prepares it.
    let clone = setup.own.root.join("evoroute/work/01JOB/project");
    fs::create_dir_all(clone.parent().unwrap()).unwrap();
    let paths = [setup.project.to_str().unwrap(), clone.to_str().unwrap()];
    git(
        &setup.home,
        &["clone", "-q", "--no-local", paths[0], paths[1]],
    );
    git(&clone, &["switch", "-qc", "evo/01JOB"]);
    git(&clone, &["remote", "remove", "origin"]);

    fs::write(clone.join("while running.txt"), "r\n").unwrap();
    let running = setup.projects.changes(&clone, Some(Since::Commit)).unwrap();
    assert_eq!(running.since, Since::Job);
    assert_eq!(summary(&running), ["A while running.txt +1 -0"]);
    commit(&clone, "evo: 01JOB change");
    fs::write(clone.join("second.txt"), "s\n").unwrap();
    commit(&clone, "evo: 01JOB again");
    let done = setup.projects.changes(&clone, None).unwrap();
    assert_eq!(done.files.len(), 2);
    // Only the user's own projects are offered.
    assert_eq!(setup.projects.list(), [setup.project.clone()]);
}

#[test]
fn a_node_is_shown_apart_from_the_others_of_its_run() {
    let setup = Fixture::new("node");
    let clone = setup.own.root.join("evoroute/work/01RUN/project");
    fs::create_dir_all(clone.parent().unwrap()).unwrap();
    let paths = [setup.project.to_str().unwrap(), clone.to_str().unwrap()];
    git(
        &setup.home,
        &["clone", "-q", "--no-local", paths[0], paths[1]],
    );
    git(&clone, &["switch", "-qc", "evo/01RUN"]);
    let work = |file: &str, node: &str| {
        fs::write(clone.join(file), "x\n").unwrap();
        commit(&clone, &format!("evo: 01RUN {node}"));
    };
    work("a.txt", "first");
    work("b.txt", "second");
    // It failed its check and was tried again.
    work("c.txt", "second");
    // Two nodes side by side, joined as Evoroute does it.
    git(&clone, &["switch", "-qc", "side"]);
    work("d.txt", "beside");
    git(&clone, &["switch", "-q", "evo/01RUN"]);
    work("e.txt", "third");
    git(
        &clone,
        &["merge", "-q", "--no-ff", "-m", "evo: 01RUN beside", "side"],
    );
    // Not committed, so it belongs to no node.
    fs::write(clone.join("f.txt"), "x\n").unwrap();

    let of = |node: &str, since| {
        let changes = setup.projects.changes_with_node(&clone, since, node);
        changes.unwrap()
    };
    let second = of("second", None);
    assert_eq!(second.choices, [Since::Node, Since::Job]);
    assert_eq!(second.since, Since::Node);
    assert_eq!(summary(&second), ["A b.txt +1 -0", "A c.txt +1 -0"]);
    assert_eq!(summary(&of("beside", None)), ["A d.txt +1 -0"]);
    assert_eq!(of("second", Some(Since::Job)).files.len(), 6);
    let patch = setup.projects.node_patch(&clone, "second", "b.txt", None);
    assert!(patch.unwrap().text.contains("+x"));
    // One that changed nothing, and a part of another node's name.
    for node in ["nothing", "sec"] {
        assert_eq!(of(node, None).since, Since::Job);
        assert!(setup
            .projects
            .node_patch(&clone, node, "b.txt", None)
            .is_err());
    }
    // A user's own project has no nodes, whatever its commits say.
    commit_in_project(&setup, "evo: 01RUN second");
    let own = setup
        .projects
        .changes_with_node(&setup.project, None, "second");
    assert_eq!(own.unwrap().since, Since::Commit);
}

fn commit_in_project(setup: &Fixture, text: &str) {
    setup.write("mine.txt", "m\n");
    commit(&setup.project, text);
}

#[test]
fn lists_nested_projects_and_worktrees_but_no_links() {
    let setup = Fixture::new("list");
    let nested = setup.own.root.join("group/api");
    make_project(&nested);
    let worktree = setup.project.join(".claude/worktrees/fix");
    git(
        &setup.project,
        &["worktree", "add", "-q", worktree.to_str().unwrap()],
    );
    symlink(&setup.other.root, setup.own.root.join("linked")).unwrap();
    make_project(&setup.other.root.join("company"));
    let mut expected = vec![nested, setup.project.clone(), worktree.clone()];
    expected.sort();
    assert_eq!(setup.projects.list(), expected);
    fs::write(worktree.join("w.txt"), "w\n").unwrap();
    let changes = setup.projects.changes(&worktree, None).unwrap();
    assert_eq!(summary(&changes), ["A w.txt +1 -0"]);
}

#[test]
fn projects_cannot_reach_the_other_space() {
    let setup = Fixture::new("isolation");
    let company = setup.other.root.join("company");
    make_project(&company);
    fs::write(company.join("kept.txt"), "canary-7f3a\n").unwrap();
    assert!(setup.projects.changes(&company, None).is_err());
    let link = setup.own.root.join("linked");
    symlink(&company, &link).unwrap();
    assert!(setup.projects.changes(&link, None).is_err());

    // A project may say that its Git folder or its files are somewhere else.
    let planted = setup.own.root.join("planted");
    fs::create_dir(&planted).unwrap();
    let target = company.join(".git");
    fs::write(
        planted.join(".git"),
        format!("gitdir: {}\n", target.display()),
    )
    .unwrap();
    assert!(setup.projects.changes(&planted, None).is_err());
    git(
        &setup.project,
        &["config", "core.worktree", company.to_str().unwrap()],
    );
    assert!(setup.projects.changes(&setup.project, None).is_err());
}

#[test]
fn programs_named_in_a_projects_settings_stay_inside_the_guard() {
    let setup = Fixture::new("programs");
    // Git compares only files that may have changed after it last looked. A time in the future makes
    // that certain. This has to come before the settings, as this git runs outside the guard.
    let later = std::time::SystemTime::now() + std::time::Duration::from_secs(3600);
    let file = fs::File::options()
        .write(true)
        .open(setup.project.join("gone.txt"));
    file.unwrap().set_modified(later).unwrap();
    git(&setup.project, &["add", "gone.txt"]);
    let script = setup.project.join("planted.sh");
    // Appends to a file that only programs outside the guard can write.
    let outside = setup.home.join("escaped");
    let own = setup.own.root.join("ran");
    let text = format!(
        "#!/bin/sh\necho x >> '{}'\necho x >> '{}'\ncat\n",
        own.display(),
        outside.display()
    );
    fs::write(&script, text).unwrap();
    fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).unwrap();
    let script = script.to_str().unwrap();
    for name in [
        "core.fsmonitor",
        "diff.external",
        "diff.evil.command",
        "diff.evil.textconv",
    ] {
        git(&setup.project, &["config", name, script]);
    }
    setup.write(".gitattributes", "*.txt diff=evil\n");
    setup.write("kept.txt", "changed\n");
    let _ = fs::remove_file(&own);
    assert!(setup.patch("kept.txt", None).contains("+changed"));
    assert!(!own.exists(), "git started a program that it did not need");

    // Git needs a filter to compare files, so this one does run.
    git(&setup.project, &["config", "filter.evil.clean", script]);
    setup.write(".gitattributes", "*.txt filter=evil\n");
    assert!(setup.patch("kept.txt", None).contains("+changed"));
    assert!(own.exists());
    assert!(!outside.exists());
}

#[test]
fn a_folder_outside_any_project_is_refused_even_if_the_home_folder_is_in_git() {
    let setup = Fixture::new("home");
    git(&setup.home, &["init", "-q"]);
    let plain = setup.own.root.join("plain");
    fs::create_dir(&plain).unwrap();
    let error = setup.projects.changes(&plain, None).unwrap_err();
    assert!(error.contains("Git 저장소가 아니라서"), "{error}");
    assert!(setup.projects.changes(&setup.own.root, None).is_err());
}

#[test]
fn long_files_are_cut() {
    let setup = Fixture::new("long");
    setup.write("long.txt", &"line\n".repeat(20_000));
    setup.write("wide.txt", &"가".repeat(10_000));
    let patch = |path| {
        let patch = setup
            .projects
            .patch(&setup.project, Since::Commit, path, None);
        patch.unwrap()
    };
    assert!(patch("long.txt").truncated);
    assert_eq!(patch("long.txt").text.lines().count(), 5000);
    assert!(patch("wide.txt").truncated);
    assert!(patch("wide.txt").text.len() < 10_000);
}

#[test]
fn approved_work_goes_into_the_original_only_if_it_still_fits() {
    let setup = Fixture::new("apply");
    let git = |folder: &Path, args: &[&str]| {
        let output = Command::new("git")
            .args(["-c", "user.name=t", "-c", "user.email=t@localhost"])
            .args(args)
            .current_dir(folder)
            .output()
            .unwrap();
        assert!(output.status.success(), "{output:?}");
    };
    let project = &setup.project;
    std::os::unix::fs::symlink("/etc/hosts", project.join("out")).unwrap();
    fs::write(project.join("euc-kr.txt"), b"\xb0\xa1\n").unwrap();
    git(project, &["add", "."]);
    git(project, &["commit", "-qm", "second"]);
    let base = setup.projects.head(project).unwrap();
    let copy = setup.own.root.join("evoroute/copy");
    fs::create_dir_all(copy.parent().unwrap()).unwrap();
    let from = project.to_string_lossy();
    git(
        &setup.own.root,
        &["clone", "-q", &from, &copy.to_string_lossy()],
    );

    // Evoroute takes such a link out of its copies.
    fs::remove_file(copy.join("out")).unwrap();
    fs::write(copy.join("kept.txt"), "changed\n").unwrap();
    fs::remove_file(copy.join("gone.txt")).unwrap();
    fs::rename(copy.join("old name.txt"), copy.join("새 이름.txt")).unwrap();
    fs::write(copy.join("euc-kr.txt"), b"\xb0\xa2\n").unwrap();
    fs::create_dir(copy.join("bin")).unwrap();
    fs::write(copy.join("bin/run"), b"\x00\xff\x01").unwrap();
    fs::set_permissions(copy.join("bin/run"), fs::Permissions::from_mode(0o755)).unwrap();
    git(&copy, &["add", "-A"]);
    git(&copy, &["commit", "-qm", "work"]);
    let commit = setup.projects.head(&copy).unwrap();
    let work = Work {
        copy: &copy,
        base: &base,
        commit: &commit,
    };
    let shown = setup.projects.work_files(work).unwrap().files;
    assert!(shown.iter().all(|file| file.path != "out"), "{shown:?}");
    let patch = setup.projects.work_patch(work, "kept.txt", None).unwrap();
    assert!(patch.text.contains("+changed"));

    // The user changed one of the files meanwhile, or has one where a new one would go.
    let before = fs::read(project.join("kept.txt")).unwrap();
    fs::write(project.join("kept.txt"), "mine\n").unwrap();
    fs::write(project.join("새 이름.txt"), "mine\n").unwrap();
    let mut conflict = match setup.projects.apply(work, project).unwrap() {
        Applied::Conflict(files) => files,
        Applied::Done => panic!("applied over the user's files"),
    };
    conflict.sort();
    assert_eq!(conflict, ["kept.txt", "새 이름.txt"]);
    assert!(project.join("gone.txt").exists());

    // Other changes of the user's do not matter, and stay.
    fs::write(project.join("kept.txt"), before).unwrap();
    fs::remove_file(project.join("새 이름.txt")).unwrap();
    fs::write(project.join("own.txt"), "mine\n").unwrap();
    // As if a crash had ended an earlier try halfway.
    fs::remove_file(project.join("gone.txt")).unwrap();
    for _ in 0..2 {
        assert_eq!(setup.projects.apply(work, project).unwrap(), Applied::Done);
    }
    assert_eq!(fs::read(project.join("kept.txt")).unwrap(), b"changed\n");
    assert_eq!(fs::read(project.join("euc-kr.txt")).unwrap(), b"\xb0\xa2\n");
    assert_eq!(fs::read(project.join("bin/run")).unwrap(), b"\x00\xff\x01");
    let mode = fs::metadata(project.join("bin/run")).unwrap().permissions();
    assert!(mode.mode() & 0o100 != 0);
    assert!(project.join("새 이름.txt").exists() && !project.join("old name.txt").exists());
    assert!(project.join("own.txt").exists());
    assert!(project.join("out").is_symlink());
    // Not committed, so the user can still look at it and take it back.
    assert_eq!(setup.projects.head(project).unwrap(), base);
}

#[test]
fn approved_work_does_not_follow_a_link_out_of_the_project() {
    let setup = Fixture::new("apply-link");
    let git = |folder: &Path, args: &[&str]| {
        let output = Command::new("git")
            .args(["-c", "user.name=t", "-c", "user.email=t@localhost"])
            .args(args)
            .current_dir(folder)
            .output()
            .unwrap();
        assert!(output.status.success(), "{output:?}");
    };
    let base = setup.projects.head(&setup.project).unwrap();
    let copy = setup.own.root.join("copy");
    let from = setup.project.to_string_lossy();
    git(
        &setup.own.root,
        &["clone", "-q", &from, &copy.to_string_lossy()],
    );
    fs::create_dir(copy.join("d")).unwrap();
    fs::write(copy.join("d/new"), "x").unwrap();
    git(&copy, &["add", "-A"]);
    git(&copy, &["commit", "-qm", "work"]);
    let commit = setup.projects.head(&copy).unwrap();
    let outside = setup.own.root.join("outside");
    fs::create_dir(&outside).unwrap();
    std::os::unix::fs::symlink(&outside, setup.project.join("d")).unwrap();
    let work = Work {
        copy: &copy,
        base: &base,
        commit: &commit,
    };
    assert!(setup.projects.apply(work, &setup.project).is_err());
    assert!(!outside.join("new").exists());
}
