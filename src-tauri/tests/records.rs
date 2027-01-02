use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::{fs, thread};

use deskweave_lib::desk::{
    Action, From, Pass, Records, Remark, Stage, Task, TaskState, Turn, TurnState,
};
use deskweave_lib::evoroute::Agent;
use deskweave_lib::lead::{Draft, Order, Plan, Report, Status};
use deskweave_lib::memory::Side;
use deskweave_lib::records::{Span, Store};
use deskweave_lib::space::{Space, SpaceDirs};
use deskweave_lib::workflows::Choice;
use serde_json::json;

struct Home(PathBuf);

impl Home {
    fn new(name: &str) -> Self {
        Self(std::env::temp_dir().join(format!("dw-r-{name}-{}", std::process::id())))
    }

    fn dirs(&self, space: Space) -> SpaceDirs {
        SpaceDirs::new(&self.0, space)
    }

    fn open(&self, space: Space) -> Store {
        Store::open(&self.dirs(space)).unwrap()
    }
}

impl Drop for Home {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn turn(id: &str, from: From, text: &str, task: Option<&str>) -> Turn {
    Turn {
        id: id.into(),
        from,
        text: text.into(),
        at: 1,
        state: match from {
            From::User => TurnState::Waiting,
            From::Secretary => TurnState::Done,
        },
        error: None,
        task: task.map(str::to_string),
        by: None,
        side: None,
        adopted: None,
        files: vec![],
    }
}

fn task(id: &str) -> Task {
    Task {
        id: id.into(),
        order: Order {
            title: "고치기".into(),
            instruction: "맡겨".into(),
            brief: "배경".into(),
            constraints: vec!["조심".into()],
            exclusions: vec!["삭제".into()],
            folder: None,
            files: vec![],
        },
        state: TaskState::Waiting,
        stage: None,
        error: None,
        created: 1,
        updated: 1,
        passes: vec![Pass::default()],
    }
}

fn report(body: &str) -> Report {
    Report {
        status: Status::NeedsFeedback,
        conclusion: "바꿨습니다".into(),
        artifact: Draft {
            title: "보고".into(),
            body: body.into(),
        },
        verification: vec![],
        feedback: None,
        next: "없음".into(),
        limits: vec![],
        addressed: vec![],
    }
}

#[test]
fn a_task_and_its_history_survive_a_restart() {
    let home = Home::new("life");
    let store = home.open(Space::Personal);
    let asked = turn("c1", From::User, "맡겨", None);
    assert!(store.say("r1", asked.clone()).unwrap().1);
    // Sent again after a lost answer, with an id of its own.
    let again = turn("c9", From::User, "맡겨", None);
    assert_eq!(store.say("r1", again).unwrap(), (asked, false));
    assert!(store
        .say("r1", turn("c9", From::User, "다른 말", None))
        .is_err());

    store
        .set_turn("c1", TurnState::Failed, Some("로그인"))
        .unwrap();
    assert_eq!(store.turns().unwrap()[0].error.as_deref(), Some("로그인"));
    store.set_turn("c1", TurnState::Waiting, None).unwrap();

    let mut work = task("t1");
    let mut answer = turn("c2", From::Secretary, "맡겼습니다.", Some("t1"));
    answer.by = Some(Choice::default_of(Agent::Codex));
    store.reply("c1", &answer, Some(&work), &[]).unwrap();
    // A second answer to the same words would start the work twice.
    let second = turn("c3", From::Secretary, "맡겼습니다.", Some("t2"));
    assert!(store.reply("c1", &second, Some(&task("t2")), &[]).is_err());

    work.state = TaskState::Running;
    work.stage = Some(Stage::Planning);
    work.passes[0].plan = Some(Plan {
        why: String::new(),
        saved: None,
        nodes: vec![],
    });
    work.passes[0].workflow = Some("t1r1".into());
    work.passes[0].run = Some("m_1".into());
    store.save_task(&work).unwrap();
    // The commit that the work starts from may be found again, and is not an outcome.
    for base in ["aaa", "bbb"] {
        work.passes[0].base = Some(base.into());
        store.save_task(&work).unwrap();
    }
    work.state = TaskState::Feedback;
    work.stage = None;
    work.passes[0].report = Some(report("본문"));
    store.save_task(&work).unwrap();
    work.passes[0].remark = Some(Remark {
        action: Action::Revise,
        comment: "더".into(),
        at: 2,
    });
    work.passes.push(Pass::default());
    work.state = TaskState::Waiting;
    work.updated = 2;
    store.save_task(&work).unwrap();
    store.save_task(&work).unwrap();

    drop(store);
    let store = home.open(Space::Personal);
    assert_eq!(store.tasks().unwrap(), [work]);
    let turns = store.turns().unwrap();
    assert_eq!(turns.len(), 2);
    assert_eq!(turns[0].state, TurnState::Done);
    assert_eq!(turns[1], answer);

    let events = store.events(&Span::default()).unwrap();
    let kinds: Vec<&str> = events.iter().map(|event| event.kind.as_str()).collect();
    assert_eq!(
        kinds,
        [
            "turn.said",
            "turn.state",
            "turn.state",
            "turn.state",
            "task.begun",
            "pass.begun",
            "turn.answered",
            "pass.plan",
            "pass.run",
            "pass.workflow",
            "task.state",
            "pass.base",
            "pass.base",
            "pass.report",
            "task.state",
            "pass.remark",
            "pass.begun",
            "task.state",
        ]
    );
    let page = |span| store.events(&span).unwrap().len();
    assert_eq!(
        page(Span {
            task: Some("t1"),
            ..Span::default()
        }),
        14
    );
    assert_eq!(
        page(Span {
            after: events[15].seq,
            ..Span::default()
        }),
        2
    );
    assert_eq!(
        page(Span {
            until: Some(events[0].at - 1),
            ..Span::default()
        }),
        0
    );
    assert_eq!(
        page(Span {
            since: Some(events[0].at),
            ..Span::default()
        }),
        18
    );
}

#[test]
fn what_was_written_stays_and_a_correction_names_it() {
    let home = Home::new("stay");
    let store = home.open(Space::Work);
    store
        .say("r1", turn("c1", From::User, "맡겨", None))
        .unwrap();
    let mut work = task("t1");
    work.passes[0].report = Some(report("처음"));
    let answer = turn("c2", From::Secretary, "네", Some("t1"));
    store.reply("c1", &answer, Some(&work), &[]).unwrap();

    let refused = |change: &dyn Fn(&mut Task)| {
        let mut changed = work.clone();
        changed.error = Some("새 상태".into());
        change(&mut changed);
        store.save_task(&changed).unwrap_err()
    };
    refused(&|task| task.order.instruction = "다른 지시".into());
    refused(&|task| task.passes[0].report = Some(report("나중")));
    refused(&|task| task.passes[0].report = None);
    refused(&|task| task.passes.clear());
    refused(&|task| task.id = "t9".into());
    // Nothing of a refused change was saved.
    assert_eq!(store.tasks().unwrap(), [work]);

    let events = store.events(&Span::default()).unwrap();
    let first = &events[0];
    let correction = store
        .correct(first.seq, &json!({"note": "잘못 들음"}))
        .unwrap();
    assert!(store.correct(first.seq, &json!({})).is_err());
    assert!(store.correct(999, &json!({})).is_err());
    let after = store.events(&Span::default()).unwrap();
    assert_eq!(after[..events.len()], events);
    let added = after.last().unwrap();
    assert_eq!((added.seq, added.corrects), (correction, Some(first.seq)));
    assert_eq!((&added.kind, &added.turn), (&first.kind, &first.turn));

    // The database refuses by itself, whoever asks.
    let file = home.dirs(Space::Work).records.join("records.db");
    let direct = rusqlite::Connection::open(file).unwrap();
    for change in [
        "UPDATE events SET body = '{}'",
        "DELETE FROM events",
        "UPDATE turns SET text = 'x'",
        "DELETE FROM turns",
        r#"UPDATE tasks SET "order" = '{}'"#,
        "DELETE FROM tasks",
        "UPDATE outcomes SET value = '{}'",
        "DELETE FROM outcomes",
        "UPDATE passes SET number = 9",
        "DELETE FROM passes",
    ] {
        assert!(direct.execute(change, []).is_err(), "{change}");
    }
}

#[test]
fn each_window_has_a_private_file_of_its_own() {
    let home = Home::new("own");
    let personal = home.open(Space::Personal);
    let work = home.open(Space::Work);
    personal
        .say("r1", turn("c1", From::User, "개인", None))
        .unwrap();
    assert!(work.turns().unwrap().is_empty());

    let folder = home.dirs(Space::Personal).records;
    let mode = |path: &PathBuf| fs::metadata(path).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode(&folder), 0o700);
    let files: Vec<_> = fs::read_dir(&folder)
        .unwrap()
        .map(|file| file.unwrap().path())
        .collect();
    assert!(files.len() > 1, "{files:?}");
    for file in &files {
        assert_eq!(mode(file), 0o600, "{file:?}");
    }

    // Records of a later version are left alone.
    drop(work);
    let file = home.dirs(Space::Work).records.join("records.db");
    let direct = rusqlite::Connection::open(file).unwrap();
    direct.pragma_update(None, "user_version", 99).unwrap();
    assert!(Store::open(&home.dirs(Space::Work)).is_err());
}

#[test]
fn the_same_request_from_several_threads_counts_once() {
    let home = Home::new("race");
    let stores = [home.open(Space::Personal), home.open(Space::Personal)];
    let new = thread::scope(|scope| {
        let threads: Vec<_> = (0..8)
            .map(|index| {
                let store = &stores[index % 2];
                scope.spawn(move || {
                    let said = turn(&format!("c{index}"), From::User, "말", None);
                    store.say("r1", said).unwrap().1
                })
            })
            .collect();
        threads
            .into_iter()
            .map(|t| t.join().unwrap())
            .filter(|new| *new)
            .count()
    });
    assert_eq!(new, 1);
    assert_eq!(stores[0].turns().unwrap().len(), 1);
}

#[test]
fn records_of_an_older_version_take_in_side_chats_and_refuse_to_change_them() {
    let home = Home::new("older");
    let dirs = home.dirs(Space::Personal);
    fs::create_dir_all(&dirs.records).unwrap();
    let raw = rusqlite::Connection::open(dirs.records.join("records.db")).unwrap();
    raw.execute_batch(include_str!("../src/records.sql"))
        .unwrap();
    raw.execute_batch(
        "INSERT INTO turns (id, request, speaker, text, at, state)
         VALUES ('c1', 'r1', 'user', '옛말', 1, 'done');
         PRAGMA user_version = 1;",
    )
    .unwrap();
    let store = home.open(Space::Personal);
    assert_eq!(store.turns().unwrap()[0].side, None);

    let side = Side {
        id: "s1".into(),
        title: "곁".into(),
        after: Some("c1".into()),
        at: 2,
        closed: false,
    };
    let first = Turn {
        side: Some("s1".into()),
        ..turn("c2", From::User, "곁말", None)
    };
    assert!(store.begin_side(&side, "r2", first.clone()).unwrap().1);
    assert!(!store.begin_side(&side, "r2", first.clone()).unwrap().1);
    store.close_side("s1", true).unwrap();
    assert!(store.sides().unwrap()[0].closed);
    assert_eq!(store.turns().unwrap()[1], first);
    // Neither the words nor where they were said can change.
    for sql in [
        "UPDATE turns SET side = NULL WHERE id = 'c2'",
        "UPDATE sides SET title = 'x'",
        "DELETE FROM sides",
    ] {
        assert!(raw.execute_batch(sql).is_err(), "{sql}");
    }
}
