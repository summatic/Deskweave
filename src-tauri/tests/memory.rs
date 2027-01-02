//! Long conversations with a stand-in for Claude Code, which tells what it was given.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use deskweave_lib::desk::{Desk, Records, TurnState};
use deskweave_lib::memory::Kind;
use deskweave_lib::records::Store;
use deskweave_lib::space::{Space, SpaceDirs};

/// Answers with the whole prompt. Puts away a talk with one note per turn that says "빼자", and
/// closes a note when the user says "다시 넣자". `broken` makes it quote what nobody said.
const AGENT: &str = r###"#!/usr/bin/env node
const fs = require("node:fs");
const args = process.argv.slice(2);
const out = (result) => { console.log(JSON.stringify({ type: "result", subtype: "success", is_error: false, ...result })); process.exit(0); };
if (args[0] === "auth") { console.log(JSON.stringify({ loggedIn: true }, null, 2)); process.exit(0); }
const prompt = fs.readFileSync(0, "utf8");
const role = args[args.indexOf("--system-prompt") + 1];
const answer = (structured_output) => out({ result: "", structured_output });
if (role.includes("긴 대화를 정리합니다")) {
  const broken = fs.existsSync(process.env.DESKWEAVE_ARTIFACTS + "/../broken");
  const [, notes, talk] = prompt.split(/# 남아 있는 항목\n|\n\n# 대화\n/);
  const lines = (text) => text.split("\n").filter((line) => line.startsWith("{")).map((line) => JSON.parse(line));
  const users = lines(talk).filter((turn) => turn.from === "user");
  answer({
    gist: "요약한 말 " + lines(talk).length + "개",
    notes: users.filter((turn) => turn.text.includes("빼자")).map((turn) => ({ kind: "exclusion", text: "정리: " + turn.text.slice(0, 20), quote: broken ? "없는 말" : turn.text.slice(0, 10), turn: turn.id })),
    closed: lines(notes).flatMap((note) => users.filter((turn) => turn.text.includes("다시 넣자")).slice(0, 1).map((turn) => ({ id: note.id, turn: turn.id, reason: "바뀜" }))),
  });
}
answer({ reply: "받은 것:" + prompt.slice(0, 2000), task: null });
"###;

struct Home(PathBuf);

impl Home {
    fn new() -> Self {
        let path = PathBuf::from(format!("/tmp/dw-m-{}", std::process::id()));
        let bin = path.join("bin");
        fs::create_dir_all(&bin).unwrap();
        let path = path.canonicalize().unwrap();
        let agent = bin.join("claude");
        fs::write(&agent, AGENT).unwrap();
        fs::set_permissions(&agent, fs::Permissions::from_mode(0o755)).unwrap();
        let inherited = std::env::var("PATH").unwrap();
        fs::write(
            path.join(".bash_profile"),
            format!("export PATH='{}:{inherited}'\n", bin.display()),
        )
        .unwrap();
        std::env::set_var("SHELL", "/bin/bash");
        std::env::set_var("HOME", &path);
        std::env::remove_var("XDG_CONFIG_HOME");
        Self(path)
    }
}

impl Drop for Home {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn until<T>(what: impl Fn() -> Option<T>) -> T {
    let deadline = Instant::now() + Duration::from_secs(60);
    loop {
        if let Some(found) = what() {
            return found;
        }
        assert!(Instant::now() < deadline, "waited too long");
        thread::sleep(Duration::from_millis(50));
    }
}

#[test]
fn a_long_conversation_goes_on_from_its_notes_and_keeps_every_word() {
    let home = Home::new();
    let dirs = SpaceDirs::new(&home.0, Space::Personal);
    dirs.prepare(&SpaceDirs::new(&home.0, Space::Work)).unwrap();
    let records = Arc::new(Store::open(&dirs).unwrap());
    let open = || Desk::open(&home.0, Space::Personal, records.clone(), || {}).unwrap();
    let desk = open();
    // The answer to the last thing said, which holds what the secretary was given.
    let answered = || {
        until(|| {
            let turns = desk.chat().unwrap().turns;
            let waits = turns.iter().any(|turn| turn.state == TurnState::Waiting);
            assert!(turns.iter().all(|turn| turn.state != TurnState::Failed));
            (!waits).then(|| turns.last().unwrap().text.clone())
        })
    };

    // A new topic: the talk is gone from what the secretary gets, and what was ruled out stays.
    assert!(desk.begin_topic().is_err());
    desk.say("r1", "잡담 하나. 로그인은 빼자").unwrap();
    answered();
    desk.begin_topic().unwrap();
    assert!(desk.begin_topic().is_err());
    // At once, before the talk can have been put away.
    desk.say("r2", "새 이야기").unwrap();
    let given = answered();
    assert!(
        given.contains("# 대화의 기억") && given.contains("정리: 잡담 하나"),
        "{given}"
    );
    assert!(
        !given.contains("앞부분 요약") && !given.contains(r#""from":"user","text":"잡담"#),
        "{given}"
    );
    let memory = desk.memory(None).unwrap();
    let digest = memory.digest.unwrap();
    assert_eq!((memory.summarised, memory.verbatim), (2, 2));
    assert_eq!(digest.gist, "");
    assert_eq!(digest.notes[0].kind, Kind::Exclusion);
    assert_eq!(
        digest.notes[0].quote,
        "잡담 하나. 로그인은".chars().take(10).collect::<String>()
    );

    // A side chat knows the main one, and the main one hears only of what was taken over.
    let side = desk
        .begin_side("s1", "곁가지   이야기", vec![])
        .unwrap()
        .side
        .unwrap();
    assert_eq!(
        desk.begin_side("s1", "곁가지   이야기", vec![])
            .unwrap()
            .side,
        Some(side.clone())
    );
    let given = answered();
    assert!(
        given.contains("# 본 대화의 기억") && given.contains("새 이야기"),
        "{given}"
    );
    let chat = desk.chat().unwrap();
    assert_eq!(chat.sides.len(), 1);
    assert_eq!(chat.sides[0].title, "곁가지 이야기");
    assert_eq!(chat.turns.last().unwrap().side, Some(side.clone()));
    desk.adopt(&side, "a1", "결론은 파랑").unwrap();
    desk.adopt(&side, "a1", "결론은 파랑").unwrap();
    desk.close_side(&side).unwrap();
    assert!(desk.chat().unwrap().sides[0].closed);
    desk.say("r3", "이어서").unwrap();
    let given = answered();
    assert!(
        given.contains(r#"{"adopted_from":"곁가지 이야기","from":"user","text":"결론은 파랑"}"#),
        "{given}"
    );
    assert_eq!(given.matches("결론은 파랑").count(), 1);
    assert!(!given.contains("곁가지   이야기") && !given.contains("# 본 대화"));
    desk.say_in(Some(&side), "s2", "다시", vec![]).unwrap();
    assert!(!desk.chat().unwrap().sides[0].closed);
    answered();

    // A summary that quotes what nobody said is not taken. The talk then goes along as it is.
    fs::write(dirs.root.join("broken"), "").unwrap();
    for index in 0..6 {
        let text = format!("긴 말 {index} 빼자 {}", "가".repeat(6_000));
        desk.say(&format!("l{index}"), &text).unwrap();
        answered();
    }
    until(|| desk.memory(None).unwrap().problem);
    let memory = desk.memory(None).unwrap();
    assert_eq!(memory.digest.unwrap(), digest);
    assert!((memory.verbatim, memory.left_out) == (17, 0));

    // It is tried again after the next answer. The end stays word for word.
    fs::remove_file(dirs.root.join("broken")).unwrap();
    desk.say("m1", "짧게").unwrap();
    answered();
    let memory = until(|| {
        let memory = desk.memory(None).unwrap();
        (memory.digest.as_ref() != Some(&digest)).then_some(memory)
    });
    until(|| desk.memory(None).unwrap().problem.is_none().then_some(()));
    let long = memory.digest.unwrap();
    assert!(long.gist.starts_with("요약한 말"));
    assert!(long.notes.len() > 3 && long.notes[0] == digest.notes[0]);
    let first = memory.verbatim_from.unwrap();
    let turns = records.turns().unwrap();
    let first = turns.iter().find(|turn| turn.id == first).unwrap();
    assert!(first.text.starts_with("긴 말") || first.text.starts_with("받은 것"));
    desk.say("m2", "기억해?").unwrap();
    let given = answered();
    assert!(given.contains("앞부분 요약") && !given.contains(r#""user","text":"긴 말 0"#));

    // The user takes one note out, and says that the rest no longer holds.
    desk.forget(None, &long.notes[0].id).unwrap();
    let left = desk.memory(None).unwrap().digest.unwrap();
    assert_eq!(left.notes.len(), long.notes.len() - 1);
    assert_eq!(left.closed[0].turn, None);
    desk.say("m3", "모두 다시 넣자").unwrap();
    answered();
    desk.begin_topic().unwrap();
    let last = until(|| {
        let digest = desk.memory(None).unwrap().digest.unwrap();
        (digest.gist.is_empty() && digest.id != left.id).then_some(digest)
    });
    // Those that came up in the same step are new, so only the earlier ones could be closed.
    assert_eq!(last.closed.len(), left.notes.len());

    // Every word is still there, and the state survives a restart.
    let said = records.turns().unwrap();
    assert_eq!(said[0].text, "잡담 하나. 로그인은 빼자");
    assert!(said
        .iter()
        .any(|turn| turn.text.starts_with("긴 말 0") && turn.text.len() > 18_000));
    assert_eq!(open().memory(None).unwrap().digest, Some(last));
}
