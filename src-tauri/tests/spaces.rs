//! Runs the real Herdr with a temporary home. On macOS this exercises sandbox-exec, on Linux bwrap.

use std::fs;
use std::os::unix::fs::{symlink, PermissionsExt};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::mpsc::{channel, Receiver};
use std::time::{Duration, Instant};

use deskweave_lib::herdr::{Controller, Herdr, ScrollDirection, TerminalCommand};
use deskweave_lib::space::{Space, SpaceDirs};

const CANARY: &str = "canary-7f3a";

struct Home(PathBuf);

impl Home {
    fn new(name: &str) -> Self {
        // Unix socket paths are limited to about 100 bytes, so the folder has to be short.
        let path = PathBuf::from(format!("/tmp/dw-{name}-{}", std::process::id()));
        fs::create_dir_all(&path).unwrap();
        std::env::set_var("HOME", &path);
        std::env::remove_var("XDG_CONFIG_HOME");
        Self(path.canonicalize().unwrap())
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
    }
}

struct Screen {
    herdr: Herdr,
    pane: String,
    controller: Controller,
    lines: Receiver<String>,
}

impl Screen {
    fn open(home: &Path, space: Space) -> Self {
        let herdr = Herdr::new(home, space).unwrap();
        herdr.ensure_server().unwrap();
        let first = herdr.panes().unwrap().into_iter().next();
        let pane = first.unwrap_or_else(|| herdr.create_pane().unwrap());
        let (sender, lines) = channel();
        let controller = herdr
            .control(&pane, 80, 24, move |line| drop(sender.send(line)))
            .unwrap();
        Self {
            herdr,
            pane,
            controller,
            lines,
        }
    }

    /// Runs a command and returns what it printed. The marker is built by the shell, so the echoed
    /// command line cannot be mistaken for the end of the output.
    fn run(&mut self, command: &str) -> String {
        let id = format!("{:?}", Instant::now()).replace(|c: char| !c.is_ascii_digit(), "");
        let text = format!("printf 'B%s\\n' {id}; {command}; printf 'E%s\\n' {id}\r");
        self.controller
            .send(&TerminalCommand::Input { text })
            .unwrap();
        let (begin, end) = (format!("B{id}"), format!("E{id}"));
        let deadline = Instant::now() + Duration::from_secs(20);
        while Instant::now() < deadline {
            let history = self.herdr.history(&self.pane, 500).unwrap();
            if let Some((_, rest)) = history.split_once(&begin) {
                if let Some((output, _)) = rest.split_once(&end) {
                    return output.trim().to_string();
                }
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        panic!(
            "no result for {command:?}: {}",
            self.herdr.history(&self.pane, 500).unwrap()
        );
    }
}

#[test]
fn spaces_are_separate_and_terminals_outlive_the_view() {
    let home = Home::new("t");
    let work = SpaceDirs::new(&home.0, Space::Work);
    let personal = SpaceDirs::new(&home.0, Space::Personal);
    work.prepare(&personal).unwrap();
    let secret = work.brain.join("secret.md");
    fs::write(&secret, CANARY).unwrap();

    // Two copies of Antigravity. The second is a link, so its real file has another name.
    let first = home.0.join("first-bin");
    fs::create_dir_all(&first).unwrap();
    fs::write(first.join("agy"), "").unwrap();
    let path = std::env::var("PATH").unwrap();
    std::env::set_var("PATH", format!("{}:{path}", first.display()));
    let bin = home.0.join(".local/bin");
    fs::create_dir_all(&bin).unwrap();
    fs::write(bin.join("agy-1"), "#!/bin/sh\necho agy runs\n").unwrap();
    fs::set_permissions(bin.join("agy-1"), fs::Permissions::from_mode(0o755)).unwrap();
    symlink("agy-1", bin.join("agy")).unwrap();

    let mut screen = Screen::open(&home.0, Space::Personal);
    let secret = secret.display();
    let own = personal.brain.display();

    // Accounts and Korean text.
    assert_eq!(
        screen.run("echo $CLAUDE_CONFIG_DIR"),
        personal.claude.to_string_lossy()
    );
    assert_eq!(
        screen.run("echo $CODEX_HOME"),
        personal.codex.to_string_lossy()
    );
    assert_eq!(
        screen.run("echo 안녕하세요 | tee $DESKWEAVE_BRAIN/note.md"),
        "안녕하세요"
    );
    assert_eq!(
        fs::read_to_string(personal.brain.join("note.md")).unwrap(),
        "안녕하세요\n"
    );

    // Antigravity's own sandbox is off in zsh, the default shell on macOS. See SHELL_STARTUP.
    if screen.run("echo ${ZSH_VERSION:+zsh}") == "zsh" {
        assert_eq!(
            screen.run("whence -w agy; echo ${ZDOTDIR-unset}"),
            "agy: function\nunset"
        );
    }

    // Every way in reaches the same wall, including child processes, links and writes.
    let work_root = work.root.display();
    for attempt in [
        format!("cat {secret}"),
        format!("sh -c 'cat {secret}'"),
        format!("ln -sf {secret} {own}/link; cat {own}/link"),
        format!("cp {secret} {own}/copy; cat {own}/copy"),
        format!("ls {work_root}/second-brain"),
        format!("(cd {work_root}/second-brain && cat secret.md)"),
    ] {
        let output = screen.run(&format!("{attempt} 2>&1"));
        assert!(!output.contains(CANARY), "{attempt}: {output}");
        assert!(
            output.to_lowercase().contains("no such file") || output.contains("not permitted"),
            "{attempt}: {output}"
        );
    }
    screen.run(&format!("echo changed > {secret}"));
    assert_eq!(
        fs::read_to_string(work.brain.join("secret.md")).unwrap(),
        CANARY
    );

    // Outside its own folder the space cannot plant files in the home folder.
    screen.run("echo planted > ~/.zshrc; mkdir -p ~/project");
    assert!(!home.0.join(".zshrc").exists());
    assert!(!home.0.join("project").exists());

    // The other space works, reads its own file, and cannot be driven from this one.
    let mut other = Screen::open(&home.0, Space::Work);
    assert_eq!(other.run(&format!("cat {secret}; echo")), CANARY);

    // Antigravity has one login per Mac, so only the personal space may start it.
    let agy = "sh -c '~/.local/bin/agy' 2>&1";
    assert_eq!(screen.run(agy), "agy runs");
    let refused = other.run(agy).to_lowercase();
    assert!(
        refused.contains("denied") || refused.contains("not permitted"),
        "{refused}"
    );
    let hijack = screen.run("herdr --session deskweave-work pane list 2>&1 | head -c 300");
    assert!(!hijack.contains("pane_id"), "{hijack}");

    // Scrolling is Herdr's job: the frame after a scroll shows older lines.
    screen.run("seq 1000 1100");
    while screen.lines.try_recv().is_ok() {}
    screen
        .controller
        .send(&TerminalCommand::Scroll {
            direction: ScrollDirection::Up,
            lines: 50,
            column: 0,
            row: 0,
        })
        .unwrap();
    let frame = screen.lines.recv_timeout(Duration::from_secs(5)).unwrap();
    assert!(frame.contains("terminal.frame"));

    // Closing the view keeps the shell and its state.
    screen.run("KEPT=yes");
    drop(screen);
    let mut reopened = Screen::open(&home.0, Space::Personal);
    assert_eq!(reopened.run("echo $KEPT"), "yes");

    // Several terminals run side by side, and an ID survives a restart of the server.
    let herdr = &reopened.herdr;
    let first = reopened.pane.clone();
    let second = herdr.create_pane().unwrap();
    let third = herdr.create_pane().unwrap();
    assert_eq!(herdr.running(&second).unwrap(), None);
    herdr.close_pane(&second).unwrap();
    assert_eq!(herdr.panes().unwrap(), [first.clone(), third.clone()]);
    reopened
        .controller
        .send(&TerminalCommand::Input {
            text: "sleep 60\r".into(),
        })
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(5);
    while herdr.running(&first).unwrap().as_deref() != Some("sleep") {
        assert!(Instant::now() < deadline, "sleep was not reported");
        std::thread::sleep(Duration::from_millis(100));
    }
    Command::new("herdr")
        .args(["--session", &Space::Personal.session(), "server", "stop"])
        .output()
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(5);
    while herdr.panes().is_ok() {
        assert!(Instant::now() < deadline, "the server did not stop");
        std::thread::sleep(Duration::from_millis(100));
    }
    herdr.ensure_server().unwrap();
    assert_eq!(herdr.panes().unwrap(), [first, third]);
}
