//! Signs in with stand-ins for the agents, because a real sign-in needs a person in a browser.
//! tests/accounts.rs starts the real ones as far as the sign-in page.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver};
use std::time::Duration;

use deskweave_lib::login::{logout, Agent, LoginEvent, Logins};
use deskweave_lib::space::{Space, SpaceDirs};

const CLAUDE: &str = r#"#!/bin/sh
case "$1 $2" in
"auth login")
  [ -n "$FAKE_NO_BROWSER" ] || "$BROWSER" "https://claude.test/auto"
  echo "If the browser didn't open, visit:"
  echo "https://claude.test/manual"
  printf 'Paste code here if prompted > '
  read -r code || exit 1
  [ "$code" = good ] || { echo "Couldn't log in: wrong code"; exit 1; }
  echo "$code" > "$CLAUDE_CONFIG_DIR/login"
  ;;
"auth logout") rm "$CLAUDE_CONFIG_DIR/login" ;;
esac
"#;

const CODEX: &str = r#"#!/bin/sh
[ "$1" = logout ] && { echo "Not logged in" >&2; exit 1; }
read -r _; read -r _; read -r request
case "$request" in *account/login/start*) ;; *) exit 1 ;; esac
echo '{"id":1,"result":{"type":"chatgpt","authUrl":"https://codex.test/"}}'
echo '{"method":"account/login/completed","params":{"success":true,"error":null}}'
read -r _
"#;

const AGY: &str = "#!/bin/sh\n[ \"$*\" = login ] || exit 1\n";

fn install(bin: &Path, name: &str, script: &str) {
    fs::write(bin.join(name), script).unwrap();
    fs::set_permissions(bin.join(name), fs::Permissions::from_mode(0o755)).unwrap();
}

fn next(events: &Receiver<LoginEvent>) -> LoginEvent {
    events.recv_timeout(Duration::from_secs(20)).unwrap()
}

fn failed(message: &str) -> LoginEvent {
    LoginEvent::Failed {
        message: message.to_string(),
    }
}

/// One test, because the environment belongs to the whole process.
#[test]
fn signs_in_and_out_from_outside_a_terminal() {
    let home = PathBuf::from(format!("/tmp/dw-login-{}", std::process::id()));
    let bin = home.join("bin");
    fs::create_dir_all(&bin).unwrap();
    let home = home.canonicalize().unwrap();
    install(&bin, "claude", CLAUDE);
    install(&bin, "codex", CODEX);
    install(&bin, "agy", AGY);
    std::env::set_var("HOME", &home);
    std::env::set_var("SHELL", "/bin/zsh");
    std::env::remove_var("XDG_CONFIG_HOME");
    // Shell files may print something and choose another browser.
    fs::write(
        home.join(".zshrc"),
        "echo https://motd.test; export BROWSER=/bin/false; path=(~/bin $path)\n",
    )
    .unwrap();

    let [personal, work] = Space::ALL.map(|space| SpaceDirs::new(&home, space));
    personal.prepare(&work).unwrap();
    work.prepare(&personal).unwrap();

    let logins = Logins::default();
    let start = |space, agent| {
        let (sender, events) = channel();
        let on_event = move |event| drop(sender.send(event));
        logins.start(&home, space, agent, on_event).map(|()| events)
    };
    let login_file = |space| SpaceDirs::new(&home, space).claude.join("login");

    let events = start(Space::Personal, Agent::Claude).unwrap();
    let link = |url: &str, needs_code| LoginEvent::Link {
        url: url.to_string(),
        needs_code,
    };
    assert_eq!(next(&events), link("https://claude.test/auto", false));
    let send = |code| logins.send_code(Space::Personal, Agent::Claude, code);
    assert!(send("two words").is_err());
    send(" good\n").unwrap();
    assert_eq!(next(&events), LoginEvent::Done);
    assert!(login_file(Space::Personal).exists());
    assert!(!login_file(Space::Work).exists());

    std::env::set_var("FAKE_NO_BROWSER", "1");
    let events = start(Space::Work, Agent::Claude).unwrap();
    assert_eq!(next(&events), link("https://claude.test/manual", true));
    logins.send_code(Space::Work, Agent::Claude, "bad").unwrap();
    assert_eq!(next(&events), failed("Couldn't log in: wrong code"));

    let events = start(Space::Work, Agent::Claude).unwrap();
    next(&events);
    logins.cancel(Space::Work, Agent::Claude);
    assert!(events.recv_timeout(Duration::from_secs(5)).is_err());

    let events = start(Space::Personal, Agent::Codex).unwrap();
    assert_eq!(next(&events), link("https://codex.test/", false));
    assert_eq!(next(&events), LoginEvent::Done);

    let events = start(Space::Personal, Agent::Antigravity).unwrap();
    assert_eq!(next(&events), LoginEvent::Browser);
    assert_eq!(next(&events), LoginEvent::Done);
    assert!(start(Space::Work, Agent::Antigravity).is_err());

    logout(&home, Space::Personal, Agent::Claude).unwrap();
    assert!(!login_file(Space::Personal).exists());
    assert!(logout(&home, Space::Personal, Agent::Codex).is_err());

    drop(logins);
    fs::remove_dir_all(&home).unwrap();
}
