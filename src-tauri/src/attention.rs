//! Collects what the agents of each space are doing, so that everything waiting for the user is in
//! one place. The core watches, because the timers of a hidden page are slowed down.

use std::collections::HashMap;
use std::path::Path;
use std::sync::{LazyLock, Mutex};
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::Serialize;
use serde_json::{json, Value};
use tauri::{AppHandle, Emitter, EventTarget, Manager, State, WebviewWindow};

use crate::awake::Awake;
use crate::browser;
pub(crate) use crate::core::agent::agent_name;
use crate::desk::{Desks, News};
use crate::herdr::{AgentStatus, Herdr, TerminalAgent};
use crate::language;
use crate::machine::Machine;
use crate::notify::{self, Notice};
use crate::preferences::{minute_of_day, General, KeepAwake, Preferences};
use crate::runs::runs;
use crate::schedules;
use crate::space::{Space, SpaceDirs};

const INTERVAL: Duration = Duration::from_secs(2);
const DETAIL_LINES: usize = 10;
/// Older than this is not new, even if it was not seen before, such as after Evoroute was started.
const NEWS_FOR_MS: u64 = 60_000;

/// Lists what one kind of agent work is doing in one space.
type Source = fn(home: &Path, space: Space) -> Result<Vec<Item>, String>;

/// Everything that the window knows to wait, run or be finished. Another kind of agent work needs only its function here.
const SOURCES: &[Source] = &[terminals, far_terminals, runs, browser::waiting];

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Turn {
    /// Stopped until the user answers.
    Answer,
    /// Finished. The page hides it once the user has looked at it.
    Done,
    /// Its turn came, but it could not start, and it is not tried again by itself. `detail` says why.
    NotStarted,
    Working,
    /// Waits for something other than the user. `detail` says for what.
    Waiting,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Item {
    /// Has to change with every new question or result, because the user is notified once per ID.
    pub id: String,
    pub turn: Turn,
    pub agent: String,
    pub title: String,
    pub detail: Option<String>,
    /// When this began, in Unix milliseconds. Sources may leave it out.
    pub since: Option<u64>,
    pub open: Open,
}

/// The pane that shows the item. `kind` is its file name in src/panes, or "task" for a lead's task,
/// which the page shows from its own list.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Open {
    pub kind: &'static str,
    pub params: Value,
}

/// A source that fails is reported, so that an empty list always means that nothing waits.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Snapshot {
    pub items: Vec<Item>,
    pub errors: Vec<String>,
}

fn collect(home: &Path, space: Space) -> Snapshot {
    let mut snapshot = Snapshot::default();
    for source in SOURCES {
        match source(home, space) {
            Ok(items) => snapshot.items.extend(items),
            Err(error) => snapshot.errors.push(error),
        }
    }
    snapshot
}

/// Adds the tasks. The end of a run that belongs to one is not news, because the lead reports then.
fn add_tasks(snapshot: &mut Snapshot, news: Result<News, String>) {
    match news {
        Ok(news) => {
            snapshot.items.retain(|item| {
                let workflow = item.open.params["workflow"].as_str();
                item.turn != Turn::Done || !workflow.is_some_and(|id| news.workflows.contains(id))
            });
            snapshot.items.extend(news.items);
        }
        Err(error) => snapshot.errors.push(error),
    }
}

pub fn terminals(home: &Path, space: Space) -> Result<Vec<Item>, String> {
    let herdr = Herdr::new(home, space)?;
    let agents = herdr.agents()?;
    Ok(items_of(&herdr, agents))
}

fn items_of(herdr: &Herdr, agents: Vec<TerminalAgent>) -> Vec<Item> {
    agents
        .into_iter()
        .filter_map(|agent| {
            let named = TerminalAgent {
                pane: herdr.name(&agent.pane),
                terminal: herdr.name(&agent.terminal),
                ..agent
            };
            terminal_item(&named, || herdr.screen_end(&agent.pane).ok())
        })
        .collect()
}

/// While the machine cannot be reached, what it said last. Otherwise its agents would be news again
/// after every break of the connection.
pub fn far_terminals(home: &Path, space: Space) -> Result<Vec<Item>, String> {
    type Items = Vec<Item>;
    static LAST: LazyLock<Mutex<HashMap<(Space, String), Items>>> = LazyLock::new(Mutex::default);
    let Some(machine) = Machine::of(&SpaceDirs::new(home, space)) else {
        return Ok(Vec::new());
    };
    let mut last = LAST.lock().unwrap_or_else(|err| err.into_inner());
    let known = last.entry((space, machine.host.clone())).or_default();
    let agents = |herdr: &Herdr| herdr.agents().map(|agents| items_of(herdr, agents));
    if let Ok(items) = Herdr::far(home, space, &machine).and_then(|herdr| agents(&herdr)) {
        *known = items;
    }
    Ok(known.clone())
}

fn terminal_item(agent: &TerminalAgent, screen: impl Fn() -> Option<String>) -> Option<Item> {
    let (turn, detail) = match agent.status {
        AgentStatus::Blocked => (Turn::Answer, screen().and_then(|text| question(&text))),
        AgentStatus::Working => (Turn::Working, None),
        AgentStatus::Idle | AgentStatus::Done if agent.completed => (Turn::Done, None),
        // Started, but not asked to do anything yet.
        AgentStatus::Idle | AgentStatus::Done => return None,
        AgentStatus::Unknown => (
            Turn::Working,
            Some("무엇을 하는지 알 수 없습니다.".to_string()),
        ),
    };
    Some(Item {
        id: format!("{}:{}", agent.terminal, agent.change),
        turn,
        agent: agent_name(&agent.name).to_string(),
        title: agent.title.clone().unwrap_or_default(),
        detail,
        since: None,
        open: Open {
            kind: "terminal",
            params: json!({ "terminal": agent.pane }),
        },
    })
}

/// The end of the screen, from the last line drawn across it. That is where agents ask.
fn question(screen: &str) -> Option<String> {
    let is_frame = |c: char| ('\u{2500}'..='\u{259f}').contains(&c) || c.is_whitespace();
    let mut lines: Vec<&str> = Vec::new();
    for line in screen.lines() {
        let text = line.trim_matches(is_frame);
        if !text.is_empty() {
            // Keeps the indentation, which menus use.
            lines.push(line.trim_end_matches(is_frame).trim_start_matches('│'));
        } else if line.contains("───") {
            lines.push("");
        }
    }
    let last_block = lines
        .split(|line| line.is_empty())
        .rfind(|block| block.len() > 1)?;
    let start = last_block.len().saturating_sub(DETAIL_LINES);
    Some(last_block[start..].join("\n"))
}

/// What was already there, to tell what is new.
#[derive(Default)]
struct Watch {
    started: bool,
    known: HashMap<String, Known>,
}

struct Known {
    since: Option<u64>,
    /// What an agent asks and answers by itself is gone at the next look, so that is waited for.
    settled: bool,
}

#[derive(Debug, Default, PartialEq)]
struct Changes {
    /// Just started to need the user.
    fresh: Vec<Item>,
    /// IDs that are over.
    gone: Vec<String>,
}

impl Watch {
    fn update(&mut self, snapshot: &mut Snapshot, now: u64) -> Changes {
        let mut changes = Changes::default();
        for item in &mut snapshot.items {
            let is_new = !self.known.contains_key(&item.id);
            let known = self.known.entry(item.id.clone()).or_insert(Known {
                // Whatever was there before the app started began at an unknown time.
                since: self.started.then_some(now),
                settled: !self.started
                    || item
                        .since
                        .is_some_and(|since| now.saturating_sub(since) > NEWS_FOR_MS),
            });
            item.since = item.since.or(known.since);
            if !is_new && !known.settled {
                known.settled = true;
                // A run waits for the one before it all the time, but a task only for the account's limit.
                let stands = item.turn == Turn::Waiting && item.open.kind == "task";
                if stands || matches!(item.turn, Turn::Answer | Turn::Done | Turn::NotStarted) {
                    changes.fresh.push(item.clone());
                }
            }
        }
        // A source that failed says nothing about its items, so they are not taken as over.
        if snapshot.errors.is_empty() {
            self.started = true;
            self.known.retain(|id, _| {
                let stays = snapshot.items.iter().any(|item| &item.id == id);
                if !stays {
                    changes.gone.push(id.clone());
                }
                stays
            });
        }
        changes
    }
}

#[derive(Default)]
pub struct Attention(Mutex<HashMap<Space, Snapshot>>);

/// The page asks for its own list instead of getting it with the event, so that no window can
/// receive the other one's.
#[tauri::command]
pub fn attention(
    window: WebviewWindow,
    attention: State<'_, Attention>,
) -> Result<Snapshot, String> {
    let space = Space::from_label(window.label()).ok_or("알 수 없는 창입니다.")?;
    let latest = attention.0.lock().unwrap();
    Ok(latest.get(&space).cloned().unwrap_or_default())
}

pub fn start(app: &AppHandle) -> Result<(), String> {
    let home = app.path().home_dir().map_err(|err| err.to_string())?;
    let clicked = app.clone();
    notify::start(move |space, id| open(&clicked, space, id));
    let app = app.clone();
    thread::spawn(move || {
        let mut watches: HashMap<Space, Watch> = HashMap::new();
        let mut badge = 0;
        let mut awake = Awake::default();
        loop {
            let mut leads = false;
            for space in Space::ALL {
                let Some(window) = app.get_webview_window(space.id()) else {
                    continue;
                };
                let mut snapshot = collect(&home, space);
                let news = app.state::<Desks>().news(space);
                leads |= news.as_ref().is_ok_and(|news| news.leads);
                add_tasks(&mut snapshot, news);
                let changes = watches
                    .entry(space)
                    .or_default()
                    .update(&mut snapshot, now());
                notify::remove(space, &changes.gone);
                // In the window that the user is working in, its own counter is enough.
                if !changes.fresh.is_empty() && !window.is_focused().unwrap_or(false) {
                    let dirs = SpaceDirs::new(&home, space);
                    let wanted = Preferences::of(&dirs).notices;
                    let minute = minute_of_day();
                    for item in changes
                        .fresh
                        .iter()
                        .filter(|it| wanted.allows(it.turn, minute))
                    {
                        notify::show(&notice(space, &dirs.name(), item, wanted.sound));
                    }
                }
                publish(&app, space, snapshot);
            }
            awake.keep(needs_awake(&app, &home, leads));
            let waiting = count_answers(&app);
            if waiting != badge {
                badge = waiting;
                set_badge(&app, waiting);
            }
            thread::sleep(INTERVAL);
        }
    });
    Ok(())
}

fn publish(app: &AppHandle, space: Space, snapshot: Snapshot) {
    let attention = app.state::<Attention>();
    let before = attention.0.lock().unwrap().insert(space, snapshot.clone());
    if before.as_ref() != Some(&snapshot) {
        let _ = app.emit_to(EventTarget::webview_window(space.id()), "attention", ());
    }
}

fn count_answers(app: &AppHandle) -> usize {
    let attention = app.state::<Attention>();
    let latest = attention.0.lock().unwrap();
    latest
        .values()
        .flat_map(|snapshot| &snapshot.items)
        .filter(|item| item.turn == Turn::Answer)
        .count()
}

/// Whether the Mac should not fall asleep by itself now.
fn needs_awake(app: &AppHandle, home: &Path, leads: bool) -> bool {
    let wish = General::of(home).awake;
    if wish == KeepAwake::Off {
        return false;
    }
    let attention = app.state::<Attention>();
    let latest = attention.0.lock().unwrap();
    let works = latest.values().flat_map(|it| &it.items).any(is_at_work);
    let scheduled = || Space::ALL.iter().any(|it| schedules::waits(home, *it));
    leads || works || (wish == KeepAwake::Scheduled && scheduled())
}

/// A terminal with something to add is one that Herdr could not read, which may do nothing for days.
fn is_at_work(item: &Item) -> bool {
    item.turn == Turn::Working && !(item.open.kind == "terminal" && item.detail.is_some())
}

/// The number on the Dock icon, which both windows share.
fn set_badge(app: &AppHandle, waiting: usize) {
    if let Some(window) = app.webview_windows().values().next() {
        let _ = window.set_badge_count((waiting > 0).then_some(waiting as i64));
    }
}

fn open(app: &AppHandle, space: Space, id: String) {
    let Some(window) = app.get_webview_window(space.id()) else {
        return;
    };
    let _ = window.unminimize();
    let _ = window.set_focus();
    let _ = app.emit_to(
        EventTarget::webview_window(space.id()),
        "attention-open",
        id,
    );
}

/// Leaves the question itself out: notifications also show on a locked screen.
fn notice(space: Space, name: &str, item: &Item, sound: bool) -> Notice {
    let state = match item.turn {
        Turn::Answer => "답을 기다립니다",
        Turn::NotStarted => "시작하지 못했습니다",
        Turn::Waiting => "사용량이 회복되기를 기다립니다",
        _ => "작업이 끝났습니다",
    };
    Notice {
        space,
        id: item.id.clone(),
        title: format!("{} · {}", item.agent, language::say(state, &[])),
        body: match item.title.as_str() {
            "" => language::say("{0} 창", &[name]),
            title => language::say("{0} 창 · {1}", &[name, title]),
        },
        sound,
    }
}

pub(crate) fn now() -> u64 {
    let elapsed = SystemTime::now().duration_since(UNIX_EPOCH);
    elapsed.unwrap_or_default().as_millis() as u64
}

#[cfg(test)]
mod tests {
    use super::*;

    fn agent(status: AgentStatus, completed: bool) -> TerminalAgent {
        TerminalAgent {
            pane: "w1:p2".into(),
            terminal: "term_1".into(),
            name: "claude".into(),
            title: Some("Fix login".into()),
            status,
            completed,
            change: 3,
        }
    }

    fn snapshot(items: &[(&str, Turn)]) -> Snapshot {
        let mut item = terminal_item(&agent(AgentStatus::Working, false), || None).unwrap();
        let items = items.iter().map(|(id, turn)| {
            item.id = id.to_string();
            item.turn = *turn;
            item.clone()
        });
        Snapshot {
            items: items.collect(),
            errors: vec![],
        }
    }

    fn fresh(watch: &mut Watch, mut snapshot: Snapshot) -> Vec<String> {
        let changes = watch.update(&mut snapshot, 7);
        changes.fresh.into_iter().map(|item| item.id).collect()
    }

    #[test]
    fn only_an_agent_that_did_something_counts_as_done() {
        let turn = |status, completed| {
            terminal_item(&agent(status, completed), || None).map(|item| item.turn)
        };
        assert_eq!(turn(AgentStatus::Idle, false), None);
        assert_eq!(turn(AgentStatus::Idle, true), Some(Turn::Done));
        assert_eq!(turn(AgentStatus::Done, true), Some(Turn::Done));
        assert_eq!(turn(AgentStatus::Blocked, false), Some(Turn::Answer));
        assert_eq!(turn(AgentStatus::Working, false), Some(Turn::Working));
    }

    #[test]
    fn a_task_speaks_for_its_own_runs_once_they_have_ended() {
        let mut all = snapshot(&[
            ("ended", Turn::Done),
            ("asks", Turn::Answer),
            ("other", Turn::Done),
        ]);
        for (item, workflow) in all.items.iter_mut().zip(["t1r1", "t1r1", "f1"]) {
            item.open.params = json!({ "workflow": workflow });
        }
        let news = News {
            items: snapshot(&[("task", Turn::Answer)]).items,
            workflows: ["t1r1".to_string()].into(),
            ..News::default()
        };
        add_tasks(&mut all, Ok(news));
        let ids: Vec<_> = all.items.iter().map(|item| item.id.as_str()).collect();
        assert_eq!(ids, ["asks", "other", "task"]);
    }

    #[test]
    fn the_question_is_the_last_block_of_the_screen() {
        let screen = "● Old output\n  more\n────────\n Bash command\n\n   rm -rf build\n\n Do you want to proceed?\n ❯ 1. Yes\n   2. No\n────────\n";
        assert_eq!(
            question(screen).unwrap(),
            " Bash command\n   rm -rf build\n Do you want to proceed?\n ❯ 1. Yes\n   2. No"
        );
        assert_eq!(question("\n\n"), None);
    }

    #[test]
    fn each_question_notifies_once_after_it_stayed() {
        let mut watch = Watch::default();
        let waiting = || snapshot(&[("a", Turn::Answer)]);
        assert!(fresh(&mut watch, snapshot(&[])).is_empty());
        assert!(fresh(&mut watch, waiting()).is_empty());
        assert_eq!(fresh(&mut watch, waiting()), ["a"]);
        assert!(fresh(&mut watch, waiting()).is_empty());
        // Another question of the same agent.
        let next = || snapshot(&[("b", Turn::Answer)]);
        assert!(fresh(&mut watch, next()).is_empty());
        assert_eq!(fresh(&mut watch, next()), ["b"]);
    }

    #[test]
    fn nothing_notifies_for_work_or_for_what_was_there_at_the_start() {
        let mut watch = Watch::default();
        for _ in 0..3 {
            assert!(fresh(&mut watch, snapshot(&[("old", Turn::Answer)])).is_empty());
        }
        for _ in 0..3 {
            assert!(fresh(&mut watch, snapshot(&[("new", Turn::Working)])).is_empty());
        }
    }

    #[test]
    fn what_could_not_start_is_not_announced_as_finished() {
        let mut watch = Watch::default();
        let failed = || snapshot(&[("s", Turn::NotStarted)]);
        fresh(&mut watch, snapshot(&[]));
        fresh(&mut watch, failed());
        assert_eq!(fresh(&mut watch, failed()), ["s"]);
        let title = notice(Space::Personal, "개인", &failed().items[0], true).title;
        assert!(title.ends_with("시작하지 못했습니다"), "{title}");
    }

    #[test]
    fn only_real_work_keeps_the_mac_awake() {
        let item = |status| terminal_item(&agent(status, false), || None).unwrap();
        assert!(is_at_work(&item(AgentStatus::Working)));
        assert!(!is_at_work(&item(AgentStatus::Unknown)));
        assert!(!is_at_work(&item(AgentStatus::Blocked)));
    }

    #[test]
    fn a_failed_look_does_not_repeat_notifications() {
        let mut watch = Watch::default();
        let waiting = || snapshot(&[("a", Turn::Done)]);
        fresh(&mut watch, snapshot(&[]));
        fresh(&mut watch, waiting());
        assert_eq!(fresh(&mut watch, waiting()), ["a"]);
        let mut failed = Snapshot {
            items: vec![],
            errors: vec!["no answer".into()],
        };
        assert_eq!(watch.update(&mut failed, 8), Changes::default());
        assert!(fresh(&mut watch, waiting()).is_empty());
        assert_eq!(watch.update(&mut snapshot(&[]), 9).gone, ["a"]);
    }

    #[test]
    fn what_ended_long_ago_does_not_notify_when_it_is_first_listed() {
        let mut watch = Watch::default();
        watch.update(&mut snapshot(&[]), 1);
        let mut later = |since| {
            let mut listed = snapshot(&[("done", Turn::Done)]);
            listed.items[0].since = Some(since);
            listed.items[0].id = since.to_string();
            watch.update(&mut listed.clone(), 100_000);
            watch.update(&mut listed, 102_000).fresh.len()
        };
        assert_eq!(later(5), 0);
        assert_eq!(later(99_000), 1);
    }

    #[test]
    fn the_start_is_known_only_for_what_began_while_watching() {
        let mut watch = Watch::default();
        let mut first = snapshot(&[("old", Turn::Working)]);
        watch.update(&mut first, 5);
        assert_eq!(first.items[0].since, None);
        let mut second = snapshot(&[("new", Turn::Working)]);
        watch.update(&mut second, 6);
        watch.update(&mut second, 9);
        assert_eq!(second.items[0].since, Some(6));
    }
}
