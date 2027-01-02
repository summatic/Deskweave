use std::fs;
use std::path::PathBuf;

use deskweave_lib::desk::{Action, From, Pass, Records, Remark, Task, TaskState, Turn, TurnState};
use deskweave_lib::evoroute::Mode;
use deskweave_lib::history::{Attempt, BotRecord, Query, Question, Run, RunNode};
use deskweave_lib::lead::{Draft, Order, Plan, PlannedNode, Report, Status};
use deskweave_lib::learn;
use deskweave_lib::records::Store;
use deskweave_lib::space::{Space, SpaceDirs};
use deskweave_lib::workflows::Level;
use serde_json::json;

struct Home(PathBuf);

impl Home {
    fn new(name: &str) -> Self {
        Self(std::env::temp_dir().join(format!("dw-h-{name}-{}", std::process::id())))
    }

    fn open(&self, space: Space) -> Store {
        Store::open(&SpaceDirs::new(&self.0, space)).unwrap()
    }
}

impl Drop for Home {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn node(id: &str, status: &str, outputs: &[&str]) -> RunNode {
    let attempt = |(index, output): (usize, &&str)| Attempt {
        id: format!("{id}-{index}-{output}"),
        agent: "claude".into(),
        model: Some("opus".into()),
        effort: None,
        status: "succeeded".into(),
        failure: None,
        begun: Some(1),
        ended: Some(2),
        output: output.to_string(),
        checks: json!([]),
    };
    RunNode {
        id: id.into(),
        name: format!("노드 {id}"),
        prompt: "할 일".into(),
        after: vec![],
        status: status.into(),
        bot: None,
        review: None,
        begun: Some(1),
        ended: Some(2),
        attempts: outputs.iter().enumerate().map(attempt).collect(),
        questions: vec![],
    }
}

fn run(id: &str, workflow: Option<&str>, begun: i64, nodes: Vec<RunNode>) -> Run {
    Run {
        run: id.into(),
        part: id.into(),
        status: "succeeded".into(),
        workflow: workflow.map(str::to_string),
        name: "점검".into(),
        title: format!("점검 {id}"),
        request: "전체 요청".into(),
        folder: None,
        begun,
        ended: begun + 5,
        nodes,
    }
}

/// A task whose first pass was sent back and whose second one is under way.
fn hand_over(store: &Store) {
    let task = Task {
        id: "t1".into(),
        order: Order {
            title: "로그인 고치기".into(),
            instruction: "맡겨".into(),
            brief: String::new(),
            constraints: vec!["조심".into()],
            exclusions: vec![],
            folder: None,
            files: vec![],
        },
        state: TaskState::Waiting,
        stage: None,
        error: None,
        created: 1,
        updated: 1,
        passes: vec![Pass::default()],
    };
    let mut asked = Turn {
        id: "c1".into(),
        from: From::User,
        text: "맡겨".into(),
        at: 1,
        state: TurnState::Waiting,
        error: None,
        task: None,
        by: None,
        side: None,
        adopted: None,
        files: vec![],
    };
    store.say("r1", asked.clone()).unwrap();
    (asked.id, asked.from, asked.state) = ("c2".into(), From::Secretary, TurnState::Done);
    asked.task = Some("t1".into());
    store.reply("c1", &asked, Some(&task), &[]).unwrap();
    let mut task = task;
    let pass = &mut task.passes[0];
    pass.plan = Some(Plan {
        why: String::new(),
        saved: None,
        nodes: vec![PlannedNode {
            bot: None,
            id: "edit".into(),
            name: "수정".into(),
            prompt: "고치세요".into(),
            mode: Mode::Ask,
            level: Level::Med,
            after: vec![],
            check: String::new(),
            keep_files: false,
        }],
    });
    pass.workflow = Some("t1r1".into());
    pass.run = Some("m1".into());
    pass.report = Some(Report {
        addressed: vec![],
        status: Status::NeedsFeedback,
        conclusion: "바꿨습니다".into(),
        artifact: Draft {
            title: "보고".into(),
            body: "세션 만료".into(),
        },
        verification: vec![],
        feedback: None,
        next: "없음".into(),
        limits: vec![],
    });
    pass.remark = Some(Remark {
        action: Action::Revise,
        comment: "테스트도".into(),
        at: 2,
    });
    task.passes.push(Pass::default());
    task.state = TaskState::Running;
    store.save_task(&task).unwrap();
}

#[test]
fn past_work_is_found_by_workflow_node_time_and_words() {
    let home = Home::new("find");
    let store = home.open(Space::Personal);
    hand_over(&store);
    let runs = [
        run(
            "m1",
            Some("t1r1"),
            90,
            vec![node("edit", "succeeded", &["토큰 100%"])],
        ),
        run(
            "m2",
            Some("f1"),
            100,
            vec![
                node("a", "succeeded", &["사과"]),
                node("b", "succeeded", &["배"]),
            ],
        ),
        run(
            "m3",
            Some("f1"),
            200,
            vec![node("a", "failed", &["Apple", "포도"])],
        ),
        run("m4", None, 300, vec![node("ask", "succeeded", &["감"])]),
        run("m5", None, 400, vec![node("ask", "succeeded", &["귤"])]),
    ];
    for run in &runs {
        store.keep_run(run).unwrap();
        store.keep_run(run).unwrap();
        assert!(store.has_run(&run.run, &run.part, "succeeded").unwrap());
    }
    let ids = |query: Query| -> Vec<String> {
        let found = store.find(&query).unwrap();
        found.entries.into_iter().map(|entry| entry.id).collect()
    };
    let of = |work: &str| Query {
        work: work.into(),
        ..Query::default()
    };
    let words = |words: &str| Query {
        words: words.into(),
        ..Query::default()
    };

    // The lead's own run is part of its pass and not listed again.
    let all = store.find(&Query::default()).unwrap();
    let listed: Vec<_> = all.entries.iter().map(|entry| entry.id.as_str()).collect();
    assert_eq!(listed.len(), 6, "{listed:?}");
    assert_eq!(listed[2..], ["run:m5", "run:m4", "run:m3", "run:m2"]);
    let mut works: Vec<_> = all.works.iter().map(|work| work.id.as_str()).collect();
    works.sort();
    assert_eq!(works, ["mission:", "task:t1", "workflow:f1"]);
    assert!(all.nodes.is_empty());

    let task = store.find(&of("task:t1")).unwrap();
    let states: Vec<_> = task.entries.iter().map(|it| (it.pass, it.state)).collect();
    assert!(states.contains(&(Some(1), TaskState::Done)));
    assert!(states.contains(&(Some(2), TaskState::Running)));

    assert_eq!(ids(of("workflow:f1")), ["run:m3", "run:m2"]);
    assert_eq!(ids(of("mission:")), ["run:m5", "run:m4"]);
    let nodes = store.find(&of("workflow:f1")).unwrap().nodes;
    let nodes: Vec<_> = nodes.iter().map(|node| node.id.as_str()).collect();
    assert_eq!(nodes, ["a", "b"]);
    let of_node = |node: &str| {
        let query = Query {
            node: node.into(),
            ..of("workflow:f1")
        };
        store.find(&query).unwrap().entries
    };
    let states: Vec<_> = of_node("a").iter().map(|entry| entry.state).collect();
    assert_eq!(states.len(), 2);
    assert!(states.contains(&TaskState::Failed), "the node's own state");
    assert_eq!(of_node("b").len(), 1);

    let between = Query {
        since: Some(200),
        until: Some(300),
        ..Query::default()
    };
    assert_eq!(ids(between), ["run:m4", "run:m3"]);

    assert_eq!(ids(words("사과")), ["run:m2"]);
    // An earlier attempt counts too, and so does another case.
    assert_eq!(ids(words(" APPLE ")), ["run:m3"]);
    // Signs that mean something to the database are plain text.
    assert_eq!(ids(words("0%")), ["pass:t1:1"]);
    assert!(ids(words("사_")).is_empty());
    assert_eq!(ids(words("세션")), ["pass:t1:1"]);
    assert_eq!(ids(words("테스트도")), ["pass:t1:1"]);
    assert_eq!(ids(words("조심")).len(), 2);

    let past = store.past("pass:t1:1").unwrap();
    assert_eq!(past.run.unwrap(), runs[0]);
    assert_eq!(past.remark.unwrap().comment, "테스트도");
    assert_eq!(past.order.unwrap().title, "로그인 고치기");
    assert_eq!(store.past("run:m3").unwrap().run.unwrap(), runs[2]);
    assert!(store.past("run:m9").is_err());

    // The other window has none of it.
    let other = home.open(Space::Work);
    assert!(other.find(&Query::default()).unwrap().entries.is_empty());
    assert!(other.past("run:m3").is_err());
}

#[test]
fn a_run_that_was_carried_on_shows_its_newest_end() {
    let home = Home::new("carried");
    let store = home.open(Space::Personal);
    let mut first = run("m1", Some("f1"), 1, vec![node("a", "failed", &["하나"])]);
    first.status = "failed".into();
    first.nodes[0].questions.push(Question {
        id: "q1".into(),
        asked: 1,
        question: "어느 색?".into(),
        answered: Some(2),
        answer: Some("빨강".into()),
    });
    store.keep_run(&first).unwrap();
    let mut next = first.clone();
    (next.part, next.status) = ("m2".into(), "succeeded".into());
    next.nodes[0].status = "succeeded".into();
    next.nodes[0]
        .attempts
        .push(node("z", "succeeded", &["둘"]).attempts.remove(0));
    store.keep_run(&next).unwrap();

    let found = store.find(&Query::default()).unwrap();
    assert_eq!(found.entries.len(), 1);
    assert_eq!(found.entries[0].state, TaskState::Done);
    assert_eq!(store.past("run:m1").unwrap().run.unwrap(), next);

    let file = SpaceDirs::new(&home.0, Space::Personal)
        .records
        .join("records.db");
    let direct = rusqlite::Connection::open(file).unwrap();
    for table in ["runs", "run_nodes", "attempts", "questions"] {
        let count: i64 = direct
            .query_row(&format!("SELECT count(*) FROM {table}"), [], |row| {
                row.get(0)
            })
            .unwrap();
        assert!(count > 0, "{table}");
        assert!(direct.execute(&format!("DELETE FROM {table}"), []).is_err());
    }
    assert!(direct
        .execute("UPDATE attempts SET output = ''", [])
        .is_err());
}

#[test]
fn a_bot_is_counted_by_the_newest_end_of_each_run() {
    let home = Home::new("bots");
    let store = home.open(Space::Personal);
    let by = |bot: &str, status: &str, ended: i64| {
        let mut node = node(&format!("{bot}-{ended}"), status, &[]);
        (node.bot, node.ended) = (Some(bot.into()), Some(ended));
        node
    };
    let mut first = run("m1", Some("f1"), 1, vec![by("b1", "failed", 5)]);
    first.status = "failed".into();
    store.keep_run(&first).unwrap();
    let carried_on = vec![by("b1", "succeeded", 11), node("x", "succeeded", &[])];
    let mut second = run("m1", Some("f1"), 1, carried_on);
    second.part = "m2".into();
    store.keep_run(&second).unwrap();
    let mut never_begun = by("b2", "canceled", 50);
    never_begun.begun = None;
    let nodes = vec![
        by("b1", "succeeded", 21),
        by("b1", "failed", 40),
        never_begun,
    ];
    store.keep_run(&run("m3", None, 2, nodes)).unwrap();

    let record = BotRecord {
        bot: "b1".into(),
        done: 2,
        failed: 1,
        average_ms: Some(15),
        last: Some(40),
    };
    assert_eq!(store.bot_records().unwrap(), [record]);
    let other = home.open(Space::Work);
    assert!(other.bot_records().unwrap().is_empty());
}

#[test]
fn names_and_hidden_items_change_the_list_and_not_the_records() {
    let home = Home::new("listing");
    let store = home.open(Space::Personal);
    hand_over(&store);
    store.rename("task:t1", "  내 이름 ").unwrap();
    store.hide("task:t1", "내 이름").unwrap();
    store.hide("document:a.md", "a.md").unwrap();
    assert!(store.hide("else", "x").is_err());

    let listed = store.listing().unwrap();
    assert_eq!(listed.len(), 2);
    let task = listed.iter().find(|it| it.item == "task:t1").unwrap();
    assert_eq!(task.name.as_deref(), Some("내 이름"));
    assert!(task.hidden.is_some());
    // Hidden work is still found, under both names.
    for words in ["내 이름", "로그인"] {
        let query = Query {
            words: words.into(),
            ..Query::default()
        };
        let entries = store.find(&query).unwrap().entries;
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].title, "내 이름");
    }
    assert_eq!(store.tasks().unwrap()[0].order.title, "로그인 고치기");

    store.show("task:t1").unwrap();
    store.show("document:a.md").unwrap();
    store.rename("task:t1", " ").unwrap();
    assert!(store.listing().unwrap().is_empty());
}

#[test]
fn the_models_of_finished_nodes_are_told_with_how_they_went() {
    let home = Home::new("learn");
    let store = home.open(Space::Personal);
    hand_over(&store);
    let tasks = store.tasks().unwrap();
    let pass = &tasks[0].passes[0];
    assert_eq!(pass.remark.as_ref().unwrap().action, Action::Revise);
    let id = pass.run.clone().unwrap();
    let planned = &pass.plan.as_ref().unwrap().nodes[0];
    let mut done = node(&planned.id, "succeeded", &["a", "b"]);
    // Out of its plan first, which is not the model's fault, and another one did it then.
    done.attempts[0].model = Some("haiku".into());
    done.attempts[0].status = "failed".into();
    done.attempts[0].failure = Some("limited".into());
    let other = node("unplanned", "succeeded", &["c"]);
    let run = run(&id, pass.workflow.as_deref(), 100, vec![done, other]);
    store.keep_run(&run).unwrap();

    let went = learn::went(&store).unwrap();
    assert_eq!(went.len(), 1);
    assert_eq!(went[0].choice.model, "opus");
    assert_eq!(went[0].level, planned.level);
    assert!(!went[0].well, "the user sent it back");
}
