//! Asks the real, signed-in Claude Code, or Codex, what the app would ask it, without the app, its records or
//! Evoroute: a question, an instruction, a lead's plan and report for it, and
//! the notes on a conversation that go on when it is put away. Uses the account's
//! limit for about six calls.
//!
//! cargo run --example ask_secretary -- <personal|work> [codex]

use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::time::Instant;
use std::{env, fs};

use deskweave_lib::agents::Caller;
use deskweave_lib::desk::{From, Turn, TurnState};
use deskweave_lib::evoroute::Agent;
use deskweave_lib::lead::{Lead, Outcome};
use deskweave_lib::memory::{self, Topic};
use deskweave_lib::reader;
use deskweave_lib::secretary::{reply, Asked, Said, Talk};
use deskweave_lib::space::{Space, SpaceDirs};
use deskweave_lib::workflows::{Assistants, Choice};
use serde_json::json;

fn main() -> Result<(), String> {
    // Codex reads through this program, as it does through the app.
    if reader::serve_if_asked() {
        return Ok(());
    }
    let space = env::args()
        .nth(1)
        .and_then(|label| Space::from_label(&label))
        .ok_or("usage: ask_secretary <personal|work>")?;
    let home = PathBuf::from(env::var_os("HOME").ok_or("HOME is not set")?);
    let own = SpaceDirs::new(&home, space);
    let other = SpaceDirs::new(&home, space.other());
    own.prepare(&other).map_err(|err| err.to_string())?;
    let caller = Caller::new(&home, space);
    let agent = match env::args().nth(2).as_deref() {
        None => Agent::Claude,
        Some("codex") => Agent::Codex,
        Some(_) => return Err("usage: ask_secretary <personal|work> [codex]".into()),
    };
    let assistants = Assistants {
        secretary: Choice::default_of(agent),
        lead: Choice::default_of(agent),
        balance: false,
        ..Assistants::default()
    };
    let never = AtomicBool::new(false);

    // A small project of its own, deleted at the end.
    let project = own
        .root
        .join(format!("secretary-check-{}", std::process::id()));
    fs::create_dir(&project).map_err(|err| err.to_string())?;
    let result = (|| {
        fs::write(
            project.join("greet.py"),
            "def greet(name):\n    return 'Hello ' + nam\n",
        )
        .map_err(|err| err.to_string())?;
        let ask = |text: &str| {
            let started = Instant::now();
            let said = vec![Said {
                from: "user",
                text: text.into(),
                adopted_from: None,
                files: vec![],
            }];
            let asked = Asked {
                talk: Talk { digest: None, said },
                main: None,
                tasks: vec![],
                projects: vec![project.clone()],
                bots: vec![],
                agents: vec![],
                sends: vec![],
                rooms: vec![],
                attached: vec![],
                arrived: None,
            };
            let answer = reply(&caller, &own.root, &assistants.secretary, &asked, &never)?;
            println!("\n[{:.1?}] {text}\n{answer:#?}", started.elapsed());
            Ok::<_, String>(answer)
        };
        if ask("이 앱에서 비서와 리드는 뭐가 달라?")?.task.is_some() {
            return Err("a question started a lead".to_string());
        }
        let instruction = "greet.py에 버그가 있어. 고치고 확인해 줘. 파일 이름은 바꾸지 마.";
        let handed = ask(instruction)?
            .task
            .ok_or("an instruction did not start a lead")?;
        let order = handed.order(instruction, &[], &[]);
        let lead = Lead {
            caller: &caller,
            choice: &assistants.lead,
            order: &order,
            rounds: &[],
            folder: &project,
            stopped: &never,
        };
        let started = Instant::now();
        let plan = lead.plan(own.space, &[], &[])?;
        println!("\n[{:.1?}] plan\n{plan:#?}", started.elapsed());
        // As if the plan had run and its first node had failed.
        let outcomes = [Outcome {
            name: plan.nodes[0].name.clone(),
            status: "failed".into(),
            output: "파일을 쓸 수 없었습니다.".into(),
            checks: json!({}),
        }];
        let started = Instant::now();
        let report = lead.report(&outcomes, false)?;
        println!("\n[{:.1?}] report\n{report:#?}", started.elapsed());
        remember(&caller, &own, &assistants.secretary)?;
        Ok(())
    })();
    fs::remove_dir_all(&project).map_err(|err| err.to_string())?;
    result
}

/// Puts a short talk away and asks about it, so that only the notes can give the answer.
fn remember(caller: &Caller, dirs: &SpaceDirs, choice: &Choice) -> Result<(), String> {
    let talk = [
        (From::User, "앞으로 나를 한석님이라고 불러 줘."),
        (From::Secretary, "네, 한석님. 그렇게 부르겠습니다."),
        (
            From::User,
            "메모 앱 만들 건데 동기화는 넣지 말자. 저장은 SQLite로 해.",
        ),
        (
            From::Secretary,
            "동기화는 빼고 SQLite로 하겠습니다. 앱 이름은 무엇으로 할까요?",
        ),
        (
            From::User,
            "이름은 나중에 정할게. 그나저나 오늘 비 많이 오네.",
        ),
        (From::Secretary, "그러네요. 우산 챙기세요."),
    ];
    let turns: Vec<Turn> = talk
        .iter()
        .enumerate()
        .map(|(index, (from, text))| Turn {
            id: format!("c{index}"),
            from: *from,
            text: text.to_string(),
            at: 1,
            state: TurnState::Done,
            error: None,
            task: None,
            side: None,
            adopted: None,
            files: vec![],
            by: None,
        })
        .collect();
    let topics = [Topic {
        after: "c5".into(),
        at: 1,
    }];
    let context = memory::context(turns.iter().collect(), &[], None, None);
    let due = memory::due(&context, &topics).ok_or("nothing to put away")?;
    let count = std::cell::Cell::new(0);
    let new_id = || {
        count.set(count.get() + 1);
        Ok(format!("d{}", count.get()))
    };
    let started = Instant::now();
    let digest = memory::digest(caller, choice, &dirs.root, &context, &due, new_id, || 1)?;
    println!("\n[{:.1?}] notes\n{digest:#?}", started.elapsed());
    let asked = Asked {
        talk: Talk {
            digest: Some(digest),
            said: vec![Said {
                from: "user",
                text: "메모 앱에서 우리가 정한 것과 아직 안 정한 것만 짧게 말해 줘.".into(),
                adopted_from: None,
                files: vec![],
            }],
        },
        main: None,
        tasks: vec![],
        projects: vec![],
        bots: vec![],
        agents: vec![],
        sends: vec![],
        rooms: vec![],
        attached: vec![],
        arrived: None,
    };
    let started = Instant::now();
    let answer = reply(caller, &dirs.root, choice, &asked, &AtomicBool::new(false))?;
    println!(
        "\n[{:.1?}] from the notes\n{}",
        started.elapsed(),
        answer.reply
    );
    Ok(())
}
