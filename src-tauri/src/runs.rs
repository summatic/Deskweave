//! What Evoroute's runs of a space are doing, for the 피드백 대기 list and the work list.

use std::path::Path;

use serde_json::{json, Value};

use crate::attention::{agent_name, now, Item, Open, Turn};
use crate::evoroute::{Evoroute, Status};
use crate::language;
use crate::space::Space;
use crate::workflows::Workflows;

/// Evoroute keeps every run, but a result that is older than this is not news.
const DONE_FOR_MS: u64 = 24 * 60 * 60 * 1000;

pub fn runs(home: &Path, space: Space) -> Result<Vec<Item>, String> {
    let engine = Evoroute::new(home, space)?;
    // Evoroute starts with the first pane that needs it. Until then nothing runs and nothing asks.
    if !matches!(engine.status(), Status::Running { .. }) {
        return Ok(Vec::new());
    }
    let schedules = engine.call("GET", "/api/schedules", None)?;
    engine.mark(&schedules["schedules"])?;
    let workflows = Workflows::new(engine);
    let missions = workflows.all_runs()?;
    let questions = workflows.questions()?;
    let mut items = items(
        rows(&missions, "missions"),
        rows(&questions, "interactions"),
        now(),
    );
    items.extend(workflows.not_started(now() - DONE_FOR_MS)?);
    items.extend(not_started(rows(&schedules, "schedules"), now()));
    items.extend(workflows.trials(now() - DONE_FOR_MS)?);
    Ok(items)
}

fn rows<'a>(answer: &'a Value, key: &str) -> &'a [Value] {
    answer[key].as_array().map_or(&[], Vec::as_slice)
}

fn items(missions: &[Value], questions: &[Value], now: u64) -> Vec<Item> {
    let mut items = Vec::new();
    for mission in missions {
        let asked: Vec<_> = questions
            .iter()
            .filter(|question| question["target_id"] == mission["part"])
            .collect();
        let reviews = rows(mission, "reviews");
        if asked.is_empty() && reviews.is_empty() {
            items.extend(run_item(mission, now));
        }
        items.extend(asked.into_iter().map(|question| {
            let text = question["payload"]["text"].as_str();
            Item {
                id: format!("run:{}", text_of(&question["id"])),
                since: question["created_at"].as_u64(),
                ..item(mission, Turn::Answer, text)
            }
        }));
        items.extend(reviews.iter().map(|review| {
            let text = format!("‘{}’의 결과를 승인해 주세요.", text_of(&review["name"]));
            Item {
                id: format!("run:{}", text_of(&review["attempt"])),
                since: review["since"].as_u64(),
                ..item(mission, Turn::Answer, Some(&text))
            }
        }));
    }
    items
}

/// The schedules whose turn came to nothing. Once it has a run, that speaks for itself.
fn not_started(schedules: &[Value], now: u64) -> Vec<Item> {
    let mut items = Vec::new();
    for schedule in schedules {
        for turn in rows(schedule, "recent_runs") {
            let at = turn["finished_at"].as_u64().unwrap_or(0);
            let failed = turn["status"] == "failed" && turn["mission_id"].is_null();
            if !failed || now.saturating_sub(at) > DONE_FOR_MS {
                continue;
            }
            items.push(Item {
                id: format!("run:schedule:{}", text_of(&turn["id"])),
                turn: Turn::NotStarted,
                agent: language::say("예약 실행", &[]),
                title: text_of(&schedule["name"]).to_string(),
                detail: turn["error"].as_str().map(str::to_string),
                since: Some(at),
                open: Open {
                    kind: "schedules",
                    params: json!({}),
                },
            });
        }
    }
    items
}

/// A run that has no question open.
fn run_item(mission: &Value, now: u64) -> Option<Item> {
    let (turn, detail) = match mission["status"].as_str().unwrap_or_default() {
        "queued" => (
            Turn::Waiting,
            Some("먼저 맡긴 다른 작업이 끝나면 시작합니다."),
        ),
        "waiting_quota" => (Turn::Waiting, Some("사용량이 회복되면 이어서 합니다.")),
        "paused" => (
            Turn::Waiting,
            Some("일시정지했습니다. ‘계속’을 누르면 이어집니다."),
        ),
        "held" => (Turn::Waiting, Some("‘이어서 실행’을 누르면 이어집니다.")),
        "succeeded" => (Turn::Done, None),
        "failed" => (Turn::Done, Some("실패했습니다.")),
        "aborted_limit" => (Turn::Done, Some("제한에 걸려 중단했습니다.")),
        // The user did that.
        "canceled" | "rejected" => return None,
        // Also just after an answer, until the agent goes on.
        _ => (Turn::Working, None),
    };
    let finished = mission["finished_at"].as_u64();
    if turn == Turn::Done && now.saturating_sub(finished.unwrap_or(0)) > DONE_FOR_MS {
        return None;
    }
    Some(item(mission, turn, detail))
}

fn item(mission: &Value, turn: Turn, detail: Option<&str>) -> Item {
    let id = text_of(&mission["id"]);
    let since = match turn {
        Turn::Done => &mission["finished_at"],
        Turn::Working => &mission["started_at"],
        _ => &mission["created_at"],
    };
    let workflow = text_of(&mission["workflow_id"]);
    let (agent, open) = match workflow.strip_prefix("dw-") {
        Some(workflow) => (
            language::say("워크플로우", &[]),
            Open {
                kind: "workflows",
                params: json!({ "workflow": workflow, "view": "run", "run": id }),
            },
        ),
        None => {
            let agents = rows(mission, "agents").iter().filter_map(Value::as_str);
            let names: Vec<_> = agents.map(agent_name).collect();
            let name = if names.is_empty() {
                language::say("맡긴 작업", &[])
            } else {
                names.join(", ")
            };
            let params = json!({ "selected": id });
            (
                name,
                Open {
                    kind: "agents",
                    params,
                },
            )
        }
    };
    Item {
        id: format!("run:{id}:{turn:?}"),
        turn,
        agent,
        title: without_schedule_tag(text_of(&mission["title"])).to_string(),
        detail: detail.map(str::to_string),
        since: since.as_u64(),
        open,
    }
}

/// Evoroute puts the schedule's id in front of the title, which says nothing to a reader.
pub(crate) fn without_schedule_tag(title: &str) -> &str {
    match title
        .strip_prefix("[schedule:")
        .and_then(|rest| rest.split_once("] "))
    {
        Some((_, own)) => own,
        None => title,
    }
}

fn text_of(value: &Value) -> &str {
    value.as_str().unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: u64 = 2 * DONE_FOR_MS;

    fn mission(status: &str, finished_at: Option<u64>) -> Value {
        json!({
            "id": "m1", "part": "m1", "workflow_id": "dw-f1", "title": "로그인", "status": status,
            "created_at": 1, "started_at": 2, "finished_at": finished_at, "agents": ["claude"],
        })
    }

    #[test]
    fn a_question_takes_the_place_of_its_run() {
        let question = json!({
            "id": "q1", "target_id": "m1", "created_at": 9, "payload": { "text": "어느 색?" },
        });
        let items = items(&[mission("waiting_input", None)], &[question], NOW);
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].id, "run:q1");
        assert_eq!(items[0].turn, Turn::Answer);
        assert_eq!(items[0].detail.as_deref(), Some("어느 색?"));
        assert_eq!(items[0].since, Some(9));
        assert_eq!(items[0].open.kind, "workflows");
        assert_eq!(
            items[0].open.params,
            json!({ "workflow": "f1", "view": "run", "run": "m1" })
        );
    }

    #[test]
    fn only_recent_results_are_news() {
        let turn = |status, finished| run_item(&mission(status, finished), NOW).map(|i| i.turn);
        assert_eq!(turn("running", None), Some(Turn::Working));
        assert_eq!(turn("queued", None), Some(Turn::Waiting));
        assert_eq!(turn("succeeded", Some(NOW - 5)), Some(Turn::Done));
        assert_eq!(turn("failed", Some(NOW - 5)), Some(Turn::Done));
        assert_eq!(turn("succeeded", Some(5)), None);
        assert_eq!(turn("canceled", Some(NOW - 5)), None);
    }

    #[test]
    fn a_schedule_is_news_only_when_its_turn_came_to_nothing() {
        let turn = |id: &str, status: &str, mission: Option<&str>, at: u64| json!({ "id": id, "status": status, "mission_id": mission, "error": "한도", "finished_at": at });
        let schedule = json!({ "name": "아침 정리", "recent_runs": [
            turn("r1", "failed", None, NOW - 5),
            turn("r2", "succeeded", Some("m1"), NOW - 5),
            turn("r3", "running", None, NOW - 5),
            turn("r4", "failed", None, 5),
        ] });
        let items = not_started(&[schedule], NOW);
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].id, "run:schedule:r1");
        assert_eq!(items[0].turn, Turn::NotStarted);
        assert_eq!(items[0].title, "아침 정리");
        assert_eq!(items[0].detail.as_deref(), Some("한도"));
        assert_eq!(items[0].open.kind, "schedules");
    }

    #[test]
    fn a_scheduled_run_shows_only_its_own_title() {
        let title = without_schedule_tag;
        assert_eq!(title("[schedule:s1 run:r1] 아침 정리"), "아침 정리");
        assert_eq!(title("[WIP] 정리"), "[WIP] 정리");
    }

    #[test]
    fn a_delegated_job_opens_its_own_pane() {
        let mut job = mission("running", None);
        job["workflow_id"] = json!("deskweave-ask");
        let item = run_item(&job, NOW).unwrap();
        assert_eq!(item.agent, "Claude Code");
        assert_eq!(item.open.kind, "agents");
        assert_eq!(item.open.params, json!({ "selected": "m1" }));
    }
}
