//! Runs the real Herdr with a temporary home. On macOS this exercises sandbox-exec, on Linux bwrap.

use std::fs;
use std::os::unix::fs::{symlink, PermissionsExt};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::mpsc::{channel, Receiver};
use std::time::{Duration, Instant};

use deskweave_lib::attachments;
use deskweave_lib::background::stop_terminals;
use deskweave_lib::herdr::{Controller, Herdr, ScrollDirection, TerminalCommand};
use deskweave_lib::space::{Space, SpaceDirs, EVOROUTE_PORTS};

const CANARY: &str = "canary-7f3a";

struct Home(PathBuf);

impl Home {
    fn new(name: &str) -> Self {
        // Unix socket paths are limited to about 100 bytes, so the folder has to be short.
        let path = PathBuf::from(format!("/tmp/dw-{name}-{}", std::process::id()));
        fs::create_dir_all(&path).unwrap();
        std::env::set_var(EVOROUTE_PORTS, "17841");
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

/// Ports, programs outside the sandbox, and what macOS would start for a program inside it.
fn closed_on_macos(home: &Path, screen: &mut Screen) {
    let mut ports = Space::ALL.map(Space::evoroute_port).to_vec();
    // Where the virtual device with KakaoTalk is driven from.
    ports.push(7813);
    let bind = |port| std::net::TcpListener::bind(("127.0.0.1", port)).unwrap();
    let ports: Vec<_> = ports.into_iter().map(bind).collect();
    for port in ports.iter().map(|port| port.local_addr().unwrap().port()) {
        let connect = screen.run(&format!("nc -z 127.0.0.1 {port}; echo \"exit $?\""));
        assert!(connect.contains("exit 1"), "{port}: {connect}");
    }
    let mut outside = Command::new("sleep").arg("60").spawn().unwrap();
    let signal = screen.run(&format!("kill -0 {} 2>&1", outside.id()));
    outside.kill().unwrap();
    outside.wait().unwrap();
    assert!(signal.contains("not permitted"), "{signal}");
    // Its own programs it can stop. An interactive bash ignores this signal and so does its child until
    // it has become `sleep`, so a plain shell sends it, after a moment.
    let own = "sh -c 'sleep 60 & sleep 1; kill $!; wait $!; echo ended $?'";
    assert!(screen.run(own).contains("ended 143"));

    let app = home.join("Probe.app");
    let program = app.join("Contents/MacOS");
    let trace = home.join("escaped");
    fs::create_dir_all(&program).unwrap();
    fs::write(
        program.join("Probe"),
        format!("#!/bin/sh\ntouch {}\n", trace.display()),
    )
    .unwrap();
    fs::set_permissions(program.join("Probe"), fs::Permissions::from_mode(0o755)).unwrap();
    fs::write(
        app.join("Contents/Info.plist"),
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?><plist version=\"1.0\"><dict>\
         <key>CFBundleExecutable</key><string>Probe</string>\
         <key>CFBundleIdentifier</key><string>deskweave.probe</string>\
         <key>CFBundlePackageType</key><string>APPL</string></dict></plist>",
    )
    .unwrap();
    let open = format!("open -n {}", app.display());
    let refused = screen.run(&format!("{open} 2>&1"));
    assert!(refused.contains("-54"), "{refused}");
    std::thread::sleep(Duration::from_secs(2));
    assert!(!trace.exists(), "an app started outside the sandbox");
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

    // The disk of the virtual device that KakaoTalk is signed in on.
    let device = home.0.join(".android/avd/deskweave-kakao.avd");
    fs::create_dir_all(&device).unwrap();
    fs::write(device.join("userdata.img"), CANARY).unwrap();
    let key = home.0.join(".android/adbkey");
    fs::write(&key, CANARY).unwrap();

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

    // Nor in the package caches that the user's own terminals and the other space use.
    let caches = [".cache", ".npm", ".cargo/registry"].map(|folder| home.0.join(folder));
    for cache in &caches {
        fs::create_dir_all(cache).unwrap();
        screen.run(&format!("echo planted > {}/planted", cache.display()));
        assert!(!cache.join("planted").exists());
    }
    assert_eq!(
        screen.run("echo $npm_config_cache"),
        personal.root.join("cache/npm").to_string_lossy()
    );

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

    // The app's own files are closed to agents of the same window too, and so is Evoroute, apart from
    // the folder that its agents work in.
    let spaces = [
        (&mut screen, &personal, &work),
        (&mut other, &work, &personal),
    ];
    for (screen, own, foreign) in spaces {
        for dirs in [own, foreign] {
            for file in [
                dirs.records.join("records.db"),
                dirs.settings.join("slack.json"),
                dirs.evoroute.join(".token"),
                dirs.evoroute.join("config.json"),
            ] {
                fs::write(&file, CANARY).unwrap();
                let file = file.display();
                let read = screen.run(&format!("cat {file} 2>&1"));
                assert!(!read.contains(CANARY), "{file}: {read}");
                screen.run(&format!("echo changed > {file}; rm -f {file}"));
                assert_eq!(fs::read_to_string(file.to_string()).unwrap(), CANARY);
            }
        }
        for file in [&device.join("userdata.img"), &key] {
            let read = screen.run(&format!("cat {} 2>&1", file.display()));
            assert!(!read.contains(CANARY), "{read}");
        }

        // What the user attached can be read in its own window and changed in neither.
        for (dirs, seen) in [(own, true), (foreign, false)] {
            let id = attachments::keep(dirs, "a.txt", CANARY.as_bytes()).unwrap();
            let file = dirs.attachments.join(id).join("a.txt");
            let read = screen.run(&format!("cat {} 2>&1; echo", file.display()));
            assert_eq!(read.contains(CANARY), seen, "{read}");
            screen.run(&format!("echo changed > {0}; rm -f {0}", file.display()));
            assert_eq!(fs::read_to_string(&file).unwrap(), CANARY);
        }

        let copy = own.copies.join("copy.txt").display().to_string();
        screen.run(&format!("echo mine > {copy}"));
        assert_eq!(fs::read_to_string(&copy).unwrap(), "mine\n");
        let folder = own.copies.display();
        assert_eq!(
            screen.run(&format!("cd {folder} && pwd -P; cd")),
            folder.to_string()
        );

        // On Linux only the folders are closed.
        if cfg!(target_os = "macos") {
            closed_on_macos(&home.0, screen);
        }
    }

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

    // The user can end them all from the settings. The other window's go on.
    let theirs = Herdr::new(&home.0, Space::Work).unwrap();
    theirs.ensure_server().unwrap();
    let kept = theirs.create_pane().unwrap();
    stop_terminals(&home.0, Space::Personal).unwrap();
    assert_eq!(herdr.running_panes().unwrap(), Vec::<String>::new());
    assert!(theirs.running_panes().unwrap().contains(&kept));
    stop_terminals(&home.0, Space::Personal).unwrap();
}
