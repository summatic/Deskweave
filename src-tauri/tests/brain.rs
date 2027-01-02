//! Chooses other folders as the second brain, with the real Herdr and git and a temporary home. Alone
//! in its file, because it changes the environment.

use std::fs;
use std::os::unix::fs::{symlink, PermissionsExt};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::AtomicBool;
use std::time::Duration;

use deskweave_lib::agents::{Caller, Request};
use deskweave_lib::brain::{brain, change, check};
use deskweave_lib::core::agent::{Agent, Choice};
use deskweave_lib::documents::{list, read, Source};
use deskweave_lib::guard::Guard;
use deskweave_lib::herdr::Herdr;
use deskweave_lib::space::{Space, SpaceDirs, EVOROUTE_PORTS};
use deskweave_lib::sync::Sync;
use serde_json::{json, Value};
use unicode_normalization::UnicodeNormalization;

const CANARY: &str = "canary-5c1e";

struct Home(PathBuf);

impl Home {
    fn new() -> Self {
        // Unix socket paths are limited to about 100 bytes, so the folder has to be short.
        let path = PathBuf::from(format!("/tmp/dw-b-{}", std::process::id()));
        fs::create_dir_all(&path).unwrap();
        std::env::set_var(EVOROUTE_PORTS, "17941");
        std::env::set_var("HOME", &path);
        std::env::remove_var("XDG_CONFIG_HOME");
        Self(path.canonicalize().unwrap())
    }

    fn folder(&self, path: &str) -> PathBuf {
        let folder = self.0.join(path);
        fs::create_dir_all(&folder).unwrap();
        folder
    }

    /// Puts a stand-in for Claude Code in the PATH, which answers with its arguments and that note.
    fn agent(&self, note: &Path) {
        let bin = self.folder("bin");
        let script = format!(
            "#!/usr/bin/env node\nconst fs = require('fs');\nlet note = '';\n\
             try {{ note = fs.readFileSync({:?}, 'utf8'); }} catch {{}}\n\
             const answer = {{ note, args: process.argv.slice(2).join(' ') }};\n\
             console.log(JSON.stringify({{ type: 'result', is_error: false, structured_output: answer }}));\n",
            note.to_str().unwrap()
        );
        fs::write(bin.join("claude"), script).unwrap();
        fs::set_permissions(bin.join("claude"), fs::Permissions::from_mode(0o755)).unwrap();
        let path = std::env::var("PATH").unwrap();
        let profile = format!("export PATH='{}:{path}'\n", bin.display());
        fs::write(self.0.join(".bash_profile"), profile).unwrap();
        std::env::set_var("SHELL", "/bin/bash");
    }

    /// What a program of the space gets to see.
    fn run(&self, space: Space, script: &str) -> String {
        let [own, other] = [space, space.other()].map(|space| SpaceDirs::new(&self.0, space));
        let guard = Guard::new(&self.0, &own, &other).unwrap();
        let mut command = guard.command("sh").unwrap();
        let output = command.args(["-c", script]).output().unwrap();
        String::from_utf8_lossy(&output.stdout).into_owned()
    }
}

impl Drop for Home {
    fn drop(&mut self) {
        for space in Space::ALL {
            let _ = Command::new("herdr")
                .args(["--session", &space.session(), "server", "stop"])
                .output();
        }
        let _ = fs::remove_dir_all(&self.0);
        let _ = fs::remove_dir_all(self.0.with_extension("remote"));
    }
}

fn git(dir: &Path, args: &[&str]) -> String {
    let output = Command::new("git")
        .args(["-c", "user.name=t", "-c", "user.email=t@t.invalid"])
        .args(args)
        .current_dir(dir)
        .output()
        .unwrap();
    assert!(output.status.success(), "git {args:?}");
    String::from_utf8(output.stdout).unwrap()
}

fn ask(caller: &Caller, folder: &Path) -> Value {
    let request = Request {
        files: &[],
        choice: &Choice::default_of(Agent::Claude),
        role: "역할",
        prompt: "물음".into(),
        schema: json!({}),
        folder,
        timeout: Duration::from_secs(60),
        stopped: &AtomicBool::new(false),
    };
    caller.ask(&request, |_: &Value| Ok(())).unwrap()
}

#[test]
fn a_chosen_folder_is_open_to_its_own_space_only() {
    let home = Home::new();
    let dirs = |space| SpaceDirs::new(&home.0, space);
    let set = |space, folder: Option<&Path>| change(&home.0, space, folder, || {});
    for space in Space::ALL {
        dirs(space).prepare(&dirs(space.other())).unwrap();
    }

    refuses_folders_that_are_not_for_documents(&home);

    // macOS finds the folder under both spellings, and its dialog gives the one in separate letters.
    let notes = home.folder("문서/내 노트");
    fs::write(notes.join("secret.md"), CANARY).unwrap();
    let picked: PathBuf = if cfg!(target_os = "macos") {
        notes.to_str().unwrap().nfd().collect::<String>().into()
    } else {
        notes.clone()
    };
    let secret = format!("cat '{}/secret.md'", notes.display());

    let callers = Space::ALL.map(|space| (space, Caller::new(&home.0, space)));
    home.agent(&notes.join("secret.md"));

    // A terminal of the other space from before the change could still read the folder.
    let herdr = Herdr::new(&home.0, Space::Work).unwrap();
    herdr.ensure_server().unwrap();
    herdr.create_pane().unwrap();
    assert_eq!(home.run(Space::Work, &secret), CANARY);

    set(Space::Personal, Some(&picked)).unwrap();
    assert_eq!(herdr.running_panes().unwrap(), Vec::<String>::new());
    assert_eq!(dirs(Space::Personal).brain, notes);
    assert_eq!(home.run(Space::Work, &secret), "");
    assert_eq!(home.run(Space::Personal, &secret), CANARY);
    home.run(Space::Work, &format!("echo x > '{}/w'", notes.display()));
    assert!(!notes.join("w").exists());
    home.run(
        Space::Personal,
        &format!("echo x > '{}/p'", notes.display()),
    );
    assert!(notes.join("p").exists());
    // Preparing the space puts nothing in the user's own folder.
    dirs(Space::Personal).prepare(&dirs(Space::Work)).unwrap();
    assert!(!notes.join("README.md").exists());
    let shown = list(&dirs(Space::Personal), Source::Brain).unwrap();
    assert_eq!(shown.entries[0].path, "secret.md");
    let own = dirs(Space::Personal);
    assert_eq!(
        read(&own, Source::Brain, "secret.md").unwrap(),
        CANARY.as_bytes()
    );
    symlink(home.0.join("bin"), notes.join("link")).unwrap();
    assert!(read(&own, Source::Brain, "link/claude").is_err());
    fs::remove_file(notes.join("link")).unwrap();

    // The desks of both spaces were opened before the change.
    for caller in &callers {
        let (space, caller) = caller;
        let seen = ask(caller, &dirs(*space).root);
        let is_own = *space == Space::Personal;
        assert_eq!(seen["note"], if is_own { CANARY } else { "" });
        let told = seen["args"].as_str().unwrap();
        let notes = notes.to_str().unwrap();
        assert_eq!(told.contains(&format!("--add-dir {notes}")), is_own);
        assert_eq!(told.contains("# second brain"), is_own);
    }
    let elsewhere = ask(&callers[0].1, &home.0.join("bin"));
    assert!(!elsewhere["args"].as_str().unwrap().contains("--add-dir"));

    what_is_hidden_in_it_can_only_be_read(&home, &notes);

    // The two spaces cannot share a folder, nor one inside the other.
    let inner = home.folder("문서/내 노트/회의");
    for folder in [&notes, &inner, &home.0.join("문서")] {
        assert!(set(Space::Work, Some(folder)).is_err(), "{folder:?}");
    }

    // A link in the place of the folder opens nothing.
    let private = home.folder("private");
    let away = home.0.join("away");
    fs::rename(&notes, &away).unwrap();
    symlink(&private, &notes).unwrap();
    home.run(
        Space::Personal,
        &format!("echo x > '{}/p'", private.display()),
    );
    assert!(!private.join("p").exists());
    fs::remove_file(&notes).unwrap();

    // A folder that was moved away is missed, not made again.
    home.run(Space::Personal, "true");
    dirs(Space::Personal).prepare(&dirs(Space::Work)).unwrap();
    assert!(brain(&dirs(Space::Personal)).missing);
    assert!(list(&dirs(Space::Personal), Source::Brain).is_err());

    a_new_folder_deletes_nothing_from_the_repository(&home, &away);

    set(Space::Personal, None).unwrap();
    assert_eq!(
        dirs(Space::Personal).brain,
        dirs(Space::Personal).first_brain()
    );
    assert!(away.join("secret.md").exists());
    let secret = format!("cat '{}/secret.md'", away.display());
    assert_eq!(home.run(Space::Work, &secret), CANARY);
}

/// Obsidian and Git would run it later without the limits.
fn what_is_hidden_in_it_can_only_be_read(home: &Home, notes: &Path) {
    let run = |script: &str| {
        let script = format!("cd '{}' && {script}", notes.display());
        home.run(Space::Personal, &script)
    };
    let plugin = notes.join(".obsidian/plugins/a.js");
    fs::create_dir_all(plugin.parent().unwrap()).unwrap();
    fs::write(&plugin, "mine").unwrap();
    assert_eq!(run("cat .obsidian/plugins/a.js"), "mine");
    run(
        "echo x > .obsidian/plugins/a.js; echo x > .obsidian/b.js; rm -r .obsidian; mv .obsidian c",
    );
    assert_eq!(fs::read_to_string(&plugin).unwrap(), "mine");
    assert!(!notes.join(".obsidian/b.js").exists() && !notes.join("c").exists());
    if cfg!(target_os = "macos") {
        run("mkdir .git; mkdir -p d/hooks; mv d .git");
        assert!(!notes.join(".git").exists());
    }
    run("rm -rf d; mkdir -p e.f && echo x > e.f/g.h.md");
    assert!(notes.join("e.f/g.h.md").exists());
    fs::remove_dir_all(notes.join("e.f")).unwrap();
    fs::remove_dir_all(notes.join(".obsidian")).unwrap();
}

fn refuses_folders_that_are_not_for_documents(home: &Home) {
    let refused = [
        "",
        "Deskweave",
        "Deskweave/personal",
        "Deskweave/personal/accounts",
        "Deskweave/work/second-brain",
        "Library",
        "Library/LaunchAgents",
        "Applications",
        ".ssh",
        "notes/.obsidian",
    ];
    for path in refused {
        let folder = home.folder(path);
        assert!(
            check(&home.0, Space::Personal, Some(&folder)).is_err(),
            "{path}"
        );
    }
    for folder in ["/", "/usr", "/nowhere"] {
        let folder = Path::new(folder);
        assert!(check(&home.0, Space::Personal, Some(folder)).is_err());
    }
    let file = home.0.join("file.md");
    fs::write(&file, "").unwrap();
    assert!(check(&home.0, Space::Personal, Some(&file)).is_err());
    // A link counts as what it leads to.
    let link = home.0.join("link");
    symlink(home.0.join(".ssh"), &link).unwrap();
    assert!(check(&home.0, Space::Personal, Some(&link)).is_err());

    let cloud = home.folder("Library/Mobile Documents/notes");
    assert_eq!(check(&home.0, Space::Personal, Some(&cloud)), Ok(cloud));
    let own = SpaceDirs::new(&home.0, Space::Personal).first_brain();
    assert_eq!(check(&home.0, Space::Personal, Some(&own)), Ok(own));
}

/// Also when the old folder is gone, which must not hide that it was synced.
fn a_new_folder_deletes_nothing_from_the_repository(home: &Home, folder: &Path) {
    // Outside the home folder, where the guard lets nothing else write.
    let base = home.0.with_extension("remote");
    fs::create_dir_all(&base).unwrap();
    git(&base, &["init", "-q", "--bare", "-b", "main", "r.git"]);
    let url = base.join("r.git").display().to_string();
    let files = || git(&base.join("r.git"), &["ls-tree", "--name-only", "main"]);
    let set = |folder| change(&home.0, Space::Personal, Some(folder), || {}).unwrap();

    let first = home.folder("first");
    fs::write(first.join("first.md"), "1").unwrap();
    set(&first);
    let sync = Sync::new(&home.0, Space::Personal);
    sync.connect(None, &url).unwrap();
    sync.run(None).unwrap();
    assert_eq!(files(), "first.md\n");

    fs::remove_dir_all(&first).unwrap();
    assert!(sync.run(None).is_err());
    assert_eq!(files(), "first.md\n");
    set(folder);
    let sync = Sync::new(&home.0, Space::Personal);
    assert_eq!(sync.remote().as_deref(), Some(url.as_str()));
    sync.run(None).unwrap();
    assert_eq!(files(), "first.md\np\nsecret.md\n");
    assert!(folder.join("first.md").exists());
}
