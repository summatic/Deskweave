//! Decides which agent is the secretary or the lead right now, from what is left of the accounts'
//! plans. The user's choice comes first and is left only when it runs low.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::accounts::AccountStatus;
use crate::attention::agent_name;
use crate::evoroute::Agent;
use crate::space::Space;
use crate::workflows::{Assistants, Choice};

/// Below this many percent another agent takes over.
const LOW: f64 = 15.0;
/// An agent takes over, or comes back, only with this much more, so that two that are both close to
/// the limit do not take turns.
const MARGIN: f64 = 5.0;
/// Agents round what they report, and a call needs more than this anyway.
const NOTHING: f64 = 1.0;
/// After this many changes on one task the user has to say that it may go on.
pub const MOST_HANDOVERS: usize = 2;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Role {
    Secretary,
    Lead,
}

impl Role {
    pub fn choice(self, assistants: &Assistants) -> &Choice {
        match self {
            Role::Secretary => &assistants.secretary,
            Role::Lead => &assistants.lead,
        }
    }
}

/// Nobody can take the work now. It goes on by itself once a plan has started over.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct Hold {
    pub reason: String,
    /// When that is, in Unix milliseconds, if the agent says so.
    pub until: Option<u64>,
}

/// One agent going on with a lead's work in place of another. The records hold everything else that
/// it needs, so this is all that is new.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct Handover {
    pub from: Choice,
    pub to: Choice,
    pub reason: String,
    pub at: u64,
}

#[derive(Debug, PartialEq)]
pub enum Pick {
    Use(Choice),
    Wait(Hold),
}

/// What is left of one agent's plan.
#[derive(Clone, Debug, PartialEq)]
struct Left {
    /// In percent, of the limit that is closest to its end. None if the agent did not say, or if
    /// its account has no limits.
    percent: Option<f64>,
    until: Option<u64>,
}

impl Left {
    fn has(&self, percent: f64) -> bool {
        self.percent.is_none_or(|left| left >= percent)
    }
}

pub fn signed_in(status: &AccountStatus, agent: Agent) -> bool {
    match agent {
        Agent::Claude => status
            .claude
            .auth
            .as_ref()
            .is_some_and(|auth| auth["loggedIn"] == true),
        Agent::Codex => status
            .codex
            .account
            .as_ref()
            .is_some_and(|answer| !answer["account"].is_null()),
        _ => false,
    }
}

/// Why the agent cannot be asked anything, if it is known.
pub fn problem(status: &AccountStatus, agent: Agent) -> Option<String> {
    let name = agent_name(agent.id());
    let (installed, answered, error) = match agent {
        Agent::Claude => {
            let claude = &status.claude;
            (claude.installed, claude.auth.is_some(), &claude.error)
        }
        _ => {
            let codex = &status.codex;
            (codex.installed, codex.account.is_some(), &codex.error)
        }
    };
    if signed_in(status, agent) {
        None
    } else if !answered && error.is_some() {
        error.clone()
    } else if !installed {
        Some(format!("{name}를 찾지 못했습니다. 먼저 설치해 주세요."))
    } else {
        Some(format!("환경설정에서 {name}를 연결해 주세요."))
    }
}

/// Whether the agent has nothing left, so that a call that just failed did so because of it.
pub fn is_out(status: &AccountStatus, choice: &Choice) -> bool {
    !left(status, choice).has(NOTHING)
}

/// `current` is who did it last.
pub fn pick(
    space: Space,
    status: &AccountStatus,
    assistants: &Assistants,
    role: Role,
    current: Option<Agent>,
) -> Pick {
    let wanted = role.choice(assistants);
    let own = left(status, wanted);
    let other = other(space, status, assistants, wanted);
    let Some((other, others)) = other else {
        return if own.has(NOTHING) {
            Pick::Use(wanted.clone())
        } else {
            Pick::Wait(hold(&[(wanted, &own)]))
        };
    };
    let holds = current == Some(other.agent);
    let (own_needs, other_needs) = if holds {
        (LOW + MARGIN, LOW)
    } else {
        (LOW, LOW + MARGIN)
    };
    // An agent that does not say what it has left cannot be known to have more than this one.
    let other_has = |percent| others.percent.is_some() && others.has(percent);
    // The lowest line comes last, because what is left would only go to waste.
    if own.has(own_needs) {
        Pick::Use(wanted.clone())
    } else if other_has(other_needs) {
        Pick::Use(other)
    } else if holds && other_has(NOTHING) {
        Pick::Use(other)
    } else if own.has(NOTHING) {
        Pick::Use(wanted.clone())
    } else if other_has(NOTHING) {
        Pick::Use(other)
    } else {
        Pick::Wait(hold(&[(wanted, &own), (&other, &others)]))
    }
}

/// Who can stand in for the user's choice, if anyone may.
fn other(
    space: Space,
    status: &AccountStatus,
    assistants: &Assistants,
    wanted: &Choice,
) -> Option<(Choice, Left)> {
    // Codex is taken to have a personal account only. See `evoroute::agents_for`.
    let agent = match (space, wanted.agent) {
        (Space::Personal, Agent::Claude) => Agent::Codex,
        (Space::Personal, Agent::Codex) => Agent::Claude,
        _ => return None,
    };
    let both = signed_in(status, wanted.agent) && signed_in(status, agent);
    if !assistants.balance || !both {
        return None;
    }
    let choice = Choice::default_of(agent);
    let left = left(status, &choice);
    Some((choice, left))
}

fn hold(out: &[(&Choice, &Left)]) -> Hold {
    let names: Vec<&str> = out
        .iter()
        .map(|(choice, _)| agent_name(choice.agent.id()))
        .collect();
    Hold {
        reason: format!("{}의 사용량을 다 썼습니다.", names.join("와 ")),
        until: out.iter().filter_map(|(_, left)| left.until).min(),
    }
}

/// Why `from` was left, for the task's history.
pub fn reason(status: &AccountStatus, from: &Choice, to: &Choice, wanted: &Choice) -> String {
    let name = agent_name(from.agent.id());
    match left(status, from).percent {
        Some(percent) if percent < LOW => {
            format!("{name}의 남은 사용량이 {}%입니다.", percent.floor())
        }
        _ if to.agent == wanted.agent => format!(
            "정해 둔 {}의 사용량이 회복됐습니다.",
            agent_name(to.agent.id())
        ),
        _ => format!("{name}가 이어서 할 수 없습니다."),
    }
}

/// `(used in percent, when it starts over)` of each limit that the choice counts against.
type Limits = Vec<(f64, Option<u64>)>;

fn left(status: &AccountStatus, choice: &Choice) -> Left {
    let limits = match choice.agent {
        Agent::Claude => claude_limits(status.claude.usage.as_ref(), &choice.model),
        Agent::Codex => codex_limits(status.codex.limits.as_ref()),
        _ => Vec::new(),
    };
    let percent = limits
        .iter()
        .map(|(used, _)| (100.0 - used).max(0.0))
        .reduce(f64::min);
    // It can go on once every limit that is low now has started over.
    let low = limits.iter().filter(|(used, _)| 100.0 - used < LOW);
    Left {
        percent,
        until: low.filter_map(|(_, until)| *until).max(),
    }
}

fn claude_limits(usage: Option<&Value>, model: &str) -> Limits {
    let Some(limits) = usage.map(|usage| &usage["rate_limits"]) else {
        return Vec::new();
    };
    let limit = |window: &Value| {
        let until = window["resets_at"].as_str().and_then(unix_ms);
        Some((window["utilization"].as_f64()?, until))
    };
    let model = model.trim().to_lowercase();
    let scoped = limits["model_scoped"].as_array().into_iter().flatten();
    let own = scoped.filter(|window| {
        let name = window["display_name"].as_str().unwrap_or_default();
        !model.is_empty() && !name.is_empty() && model.contains(&name.to_lowercase())
    });
    let all: Limits = [&limits["five_hour"], &limits["seven_day"]]
        .into_iter()
        .chain(own)
        .filter_map(limit)
        .collect();
    // The user has agreed to pay for more, so the plan's limits do not stop it.
    let extra = &limits["extra_usage"];
    let spent = all.iter().any(|(used, _)| 100.0 - used < NOTHING);
    match extra["utilization"].as_f64() {
        Some(used) if spent && extra["is_enabled"] == true && used < 100.0 => {
            // Low enough for another agent to take over if there is one.
            vec![(100.0 - NOTHING, all.iter().filter_map(|it| it.1).max())]
        }
        _ => all,
    }
}

fn codex_limits(limits: Option<&Value>) -> Limits {
    let Some(main) = limits.map(|limits| &limits["rateLimits"]) else {
        return Vec::new();
    };
    ["primary", "secondary"]
        .iter()
        .filter_map(|name| {
            let window = &main[name];
            let until = window["resetsAt"].as_u64().map(|seconds| seconds * 1000);
            Some((window["usedPercent"].as_f64()?, until))
        })
        .collect()
}

/// Reads "2026-12-24T03:00:00.123+00:00", the only form that Claude Code uses.
fn unix_ms(text: &str) -> Option<u64> {
    let number = |range: std::ops::Range<usize>| text.get(range)?.parse::<i64>().ok();
    let (year, month, day) = (number(0..4)?, number(5..7)?, number(8..10)?);
    let (hour, minute, second) = (number(11..13)?, number(14..16)?, number(17..19)?);
    let zone = text.get(19..)?.trim_start_matches(['.']);
    let zone = zone.trim_start_matches(|c: char| c.is_ascii_digit());
    let offset = match zone.chars().next()? {
        'Z' => 0,
        sign @ ('+' | '-') => {
            let minutes = zone.get(1..3)?.parse::<i64>().ok()? * 60
                + zone.get(zone.len() - 2..)?.parse::<i64>().ok()?;
            minutes * if sign == '-' { -1 } else { 1 }
        }
        _ => return None,
    };
    // Days since 1970, counted in years that begin in March so that a leap day comes last.
    let (year, month) = if month > 2 {
        (year, month - 3)
    } else {
        (year - 1, month + 9)
    };
    let days = year * 365 + year / 4 - year / 100 + year / 400 + (month * 153 + 2) / 5 + day;
    let minutes = (days - 719_469) * 24 * 60 + hour * 60 + minute - offset;
    u64::try_from((minutes * 60 + second) * 1000).ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::accounts::{Claude, Codex};
    use serde_json::json;

    const RESET: &str = "2026-12-24T03:00:00.5+00:00";
    const RESET_MS: u64 = 1_798_081_200_000;

    /// How much each has left. None for not signed in.
    fn status(claude: Option<f64>, codex: Option<f64>) -> AccountStatus {
        AccountStatus {
            claude: Claude {
                installed: true,
                auth: Some(json!({ "loggedIn": claude.is_some() })),
                usage: claude.map(|left| {
                    json!({ "rate_limits": {
                        "five_hour": { "utilization": 100.0 - left, "resets_at": RESET },
                        "seven_day": { "utilization": 10, "resets_at": "2026-12-30T00:00:00Z" },
                    } })
                }),
                error: None,
            },
            codex: Codex {
                installed: true,
                account: Some(json!({ "account": codex.map(|_| json!({ "type": "chatgpt" })) })),
                limits: codex.map(|left| {
                    json!({ "rateLimits": {
                        "primary": { "usedPercent": 100.0 - left, "resetsAt": RESET_MS / 1000 + 60 },
                    } })
                }),
                error: None,
            },
            warnings: vec![],
        }
    }

    fn picked(
        space: Space,
        status: &AccountStatus,
        balance: bool,
        current: Option<Agent>,
    ) -> Option<Agent> {
        let assistants = Assistants {
            balance,
            ..Assistants::default()
        };
        match pick(space, status, &assistants, Role::Lead, current) {
            Pick::Use(choice) => Some(choice.agent),
            Pick::Wait(_) => None,
        }
    }

    #[test]
    fn another_agent_takes_over_below_the_line_and_hands_back_above_it() {
        let (claude, codex) = (Some(Agent::Claude), Some(Agent::Codex));
        for (left, current, expected) in [
            ((15.0, 90.0), None, claude),
            ((14.0, 90.0), None, codex),
            // Not enough more to be worth the change.
            ((14.0, 19.0), None, claude),
            // It keeps the work until the first one has clearly recovered.
            ((16.0, 90.0), codex, codex),
            ((20.0, 90.0), codex, claude),
            ((14.0, 16.0), codex, codex),
            // Nobody has enough, and what is left is used up.
            ((5.0, 5.0), codex, codex),
            ((5.0, 0.0), codex, claude),
            ((0.0, 5.0), None, codex),
            ((0.0, 0.0), None, None),
        ] {
            let status = status(Some(left.0), Some(left.1));
            let got = picked(Space::Personal, &status, true, current);
            assert_eq!(got, expected, "{left:?} {current:?}");
        }
    }

    #[test]
    fn without_a_second_agent_the_users_choice_goes_on_to_the_end() {
        let claude = Some(Agent::Claude);
        for (space, codex, balance) in [
            (Space::Work, Some(90.0), true),
            (Space::Personal, Some(90.0), false),
            (Space::Personal, None, true),
        ] {
            let low = status(Some(5.0), codex);
            assert_eq!(picked(space, &low, balance, None), claude);
            let out = status(Some(0.0), codex);
            assert_eq!(picked(space, &out, balance, None), None);
        }
        // Signed out, it says so itself when it is asked.
        let status = status(None, Some(90.0));
        assert_eq!(picked(Space::Personal, &status, true, None), claude);
        assert!(problem(&status, Agent::Claude).unwrap().contains("연결"));
    }

    #[test]
    fn a_hold_tells_when_the_first_plan_starts_over() {
        let assistants = Assistants::default();
        let pick = |status| pick(Space::Personal, &status, &assistants, Role::Secretary, None);
        let Pick::Wait(hold) = pick(status(Some(0.0), Some(0.0))) else {
            panic!("somebody was picked");
        };
        assert_eq!(hold.until, Some(RESET_MS));
        assert_eq!(hold.reason, "Claude Code와 Codex의 사용량을 다 썼습니다.");
    }

    #[test]
    fn an_agent_that_says_nothing_is_kept_but_not_changed_to() {
        let mut unknown = status(Some(50.0), Some(5.0));
        unknown.claude.usage = None;
        let claude = Some(Agent::Claude);
        assert_eq!(picked(Space::Personal, &unknown, true, None), claude);
        let mut unknown = status(Some(5.0), Some(50.0));
        unknown.codex.limits = None;
        assert_eq!(picked(Space::Personal, &unknown, true, None), claude);
    }

    #[test]
    fn limits_of_one_model_and_paid_use_count_where_they_apply() {
        let usage = |extra: Value| {
            json!({ "rate_limits": {
                "five_hour": { "utilization": 100, "resets_at": RESET },
                "seven_day": null,
                "model_scoped": [{ "display_name": "Opus", "utilization": 95, "resets_at": null }],
                "extra_usage": extra,
            } })
        };
        let paid = usage(json!({ "is_enabled": true, "utilization": 20 }));
        assert_eq!(claude_limits(Some(&paid), "")[0].0, 99.0);
        let unpaid = usage(json!({ "is_enabled": false, "utilization": 20 }));
        assert_eq!(claude_limits(Some(&unpaid), "").len(), 1);
        assert_eq!(claude_limits(Some(&unpaid), "claude-opus-5-6").len(), 2);
    }

    #[test]
    fn times_are_read_with_their_zone() {
        assert_eq!(unix_ms("1970-01-01T00:00:00Z"), Some(0));
        assert_eq!(unix_ms(RESET), Some(RESET_MS));
        assert_eq!(unix_ms("2026-12-24T12:00:00+09:00"), Some(RESET_MS));
        assert_eq!(unix_ms("2024-02-29T00:00:00Z"), Some(1_709_164_800_000));
        assert_eq!(unix_ms("soon"), None);
    }
}
