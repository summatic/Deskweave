//! A desk with made-up tools behind it. No agent, shell or Evoroute starts here.

use std::fs;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use deskweave_lib::balance::{Account, Accounts, Limit};
use deskweave_lib::core::ports::{Allowances, Assistant, Request};
use deskweave_lib::desk::{Desk, Ports, TurnState};
use deskweave_lib::evoroute::Agent;
use deskweave_lib::records::Store;
use deskweave_lib::space::{Space, SpaceDirs};
use serde_json::{json, Value};

/// How much Claude Code and Codex have used, in percent.
#[derive(Clone)]
struct Plans(Arc<Mutex<[f64; 2]>>);

impl Allowances for Plans {
    fn read(&self) -> Accounts {
        let [claude, codex] = self.0.lock().unwrap().map(|used| Account {
            limits: vec![Limit {
                used,
                until: None,
                model: None,
            }],
            ..Account::default()
        });
        Accounts { claude, codex }
    }
}

/// Says who it is, and refuses once the plan is used up.
struct Echo(Plans);

impl Assistant for Echo {
    fn answer(&self, request: &Request, _: &str) -> Result<Value, String> {
        let agent = request.choice.agent;
        let used = self.0 .0.lock().unwrap()[usize::from(agent == Agent::Codex)];
        if used >= 100.0 {
            return Err("limit reached".into());
        }
        Ok(json!({ "reply": agent.id(), "task": null, "messages": [] }))
    }
}

struct Home(PathBuf);

impl Drop for Home {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn eventually<T>(what: &str, mut look: impl FnMut() -> Option<T>) -> T {
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        if let Some(found) = look() {
            return found;
        }
        assert!(Instant::now() < deadline, "{what}");
        thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn the_secretary_changes_and_waits_with_what_the_plans_have_left() {
    let home = Home(std::env::temp_dir().join(format!("deskweave-ports-{}", std::process::id())));
    fs::create_dir_all(&home.0).unwrap();
    let [dirs, other] = Space::ALL.map(|space| SpaceDirs::new(&home.0, space));
    dirs.prepare(&other).unwrap();
    let plans = Plans(Arc::new(Mutex::new([0.0, 0.0])));
    let uses = |claude, codex| *plans.0.lock().unwrap() = [claude, codex];
    let ports = Ports {
        assistant: Box::new(Echo(plans.clone())),
        allowances: Box::new(plans.clone()),
    };
    let store = Arc::new(Store::open(&dirs).unwrap());
    let desk = Desk::open_with(&home.0, Space::Personal, store, ports, || {}).unwrap();
    let answer = |count: usize| {
        eventually("an answer", || {
            let turns = desk.chat().unwrap().turns;
            assert!(turns.iter().all(|turn| turn.state != TurnState::Failed));
            let last = turns.last()?.clone();
            (turns.len() == 2 * count).then_some(last.text)
        })
    };

    desk.say("r1", "안녕").unwrap();
    assert_eq!(answer(1), "claude");

    // What is known is not old yet, so it shows only when Claude Code refuses.
    uses(100.0, 0.0);
    desk.say("r2", "안녕").unwrap();
    assert_eq!(answer(2), "codex");

    uses(100.0, 100.0);
    desk.say("r3", "안녕").unwrap();
    let hold = eventually("a hold", || desk.chat().unwrap().secretary.hold);
    assert!(hold.reason.contains("Claude Code와 Codex"));
    uses(0.0, 100.0);
    desk.look_again();
    assert_eq!(answer(3), "claude");
    assert!(desk.chat().unwrap().secretary.hold.is_none());
}
