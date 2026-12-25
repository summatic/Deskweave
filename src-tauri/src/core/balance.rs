//! Decides which agent is the secretary or the lead right now, from what is left of the accounts'
//! plans. The user's choice comes first and is left only when it runs low.

use super::agent::{agent_name, agents_for, Agent, Assistants, Choice, Mode, Space};
pub use super::task::{Handover, Hold};

/// A limit with less than this is one that a waiting agent has to see start over. The line for handing
/// over is the user's, see `Assistants::line`.
const SHORT: f64 = 15.0;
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

#[derive(Debug, PartialEq)]
pub enum Pick {
    Use(Choice),
    Wait(Hold),
}

/// What the agents say about the space's accounts.
#[derive(Clone, Debug, PartialEq)]
pub struct Accounts {
    pub claude: Account,
    pub codex: Account,
}

impl Accounts {
    fn of(&self, agent: Agent) -> Option<&Account> {
        match agent {
            Agent::Claude => Some(&self.claude),
            Agent::Codex => Some(&self.codex),
            Agent::Auto | Agent::Agy => None,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Account {
    /// Why the agent cannot be asked anything. None if it is signed in.
    pub problem: Option<String>,
    /// Empty if the agent did not say, or if its account has no limits. That is not the same as
    /// nothing left.
    pub limits: Vec<Limit>,
    /// The user has agreed to pay for more once a limit is reached, and that is not used up.
    pub paid: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Limit {
    /// In percent.
    pub used: f64,
    /// When it starts over, in Unix milliseconds.
    pub until: Option<u64>,
    /// Counts only for models with this in their name. None for all of them.
    pub model: Option<String>,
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

/// Why the agent cannot be asked anything, if it is known.
pub fn problem(accounts: &Accounts, agent: Agent) -> Option<String> {
    match accounts.of(agent) {
        Some(account) => account.problem.clone(),
        None => Some(not_connected(agent)),
    }
}

pub fn not_connected(agent: Agent) -> String {
    let name = agent_name(agent.id());
    format!("환경설정에서 {name}를 연결해 주세요.")
}

/// Whether the agent has nothing left, so that a call that just failed did so because of it.
pub fn is_out(accounts: &Accounts, choice: &Choice) -> bool {
    !left(accounts, choice).has(NOTHING)
}

/// `current` is who did it last.
pub fn pick(
    space: Space,
    accounts: &Accounts,
    assistants: &Assistants,
    role: Role,
    current: Option<Agent>,
) -> Pick {
    let wanted = role.choice(assistants);
    let low = f64::from(assistants.line);
    let own = left(accounts, wanted);
    let other = other(space, accounts, assistants, wanted);
    let Some((other, others)) = other else {
        return if own.has(NOTHING) {
            Pick::Use(wanted.clone())
        } else {
            Pick::Wait(hold(&[(wanted, &own)]))
        };
    };
    let holds = current == Some(other.agent);
    let (own_needs, other_needs) = if holds {
        (low + MARGIN, low)
    } else {
        (low, low + MARGIN)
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

/// Who does a node's work instead of `wanted`, if that is about to run out and another agent has
/// enough left. None to leave it.
pub fn stand_in(
    space: Space,
    accounts: &Accounts,
    assistants: &Assistants,
    wanted: &Choice,
    mode: Mode,
) -> Option<Choice> {
    let low = f64::from(assistants.line);
    let (choice, others) = other(space, accounts, assistants, wanted)?;
    let more = others.percent.is_some() && others.has(low + MARGIN);
    let may = agents_for(space, mode, choice.agent).is_ok();
    (!left(accounts, wanted).has(low) && more && may).then_some(choice)
}

/// Who can stand in for the user's choice, if anyone may.
fn other(
    space: Space,
    accounts: &Accounts,
    assistants: &Assistants,
    wanted: &Choice,
) -> Option<(Choice, Left)> {
    // Codex is taken to have a personal account only. See `agents_for`.
    let agent = match (space, wanted.agent) {
        (Space::Personal, Agent::Claude) => Agent::Codex,
        (Space::Personal, Agent::Codex) => Agent::Claude,
        _ => return None,
    };
    let signed_in = |agent| problem(accounts, agent).is_none();
    let both = signed_in(wanted.agent) && signed_in(agent);
    if !assistants.balance || !both {
        return None;
    }
    let choice = Choice::default_of(agent);
    let left = left(accounts, &choice);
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
pub fn reason(
    accounts: &Accounts,
    line: u8,
    from: &Choice,
    to: &Choice,
    wanted: &Choice,
) -> String {
    let name = agent_name(from.agent.id());
    match left(accounts, from).percent {
        Some(percent) if percent < f64::from(line) => {
            format!("{name}의 남은 사용량이 {}%입니다.", percent.floor())
        }
        _ if to.agent == wanted.agent => format!(
            "정해 둔 {}의 사용량이 회복됐습니다.",
            agent_name(to.agent.id())
        ),
        _ => format!("{name}가 이어서 할 수 없습니다."),
    }
}

fn left(accounts: &Accounts, choice: &Choice) -> Left {
    let limits = accounts
        .of(choice.agent)
        .map_or(Vec::new(), |account| account.limits_for(&choice.model));
    let percent = limits
        .iter()
        .map(|limit| (100.0 - limit.used).max(0.0))
        .reduce(f64::min);
    // It can go on once every limit that is low now has started over.
    let low = limits.iter().filter(|limit| 100.0 - limit.used < SHORT);
    Left {
        percent,
        until: low.filter_map(|limit| limit.until).max(),
    }
}

impl Account {
    /// The limits that a choice of this model counts against.
    fn limits_for(&self, model: &str) -> Vec<Limit> {
        let model = model.trim().to_lowercase();
        let counts = |limit: &&Limit| match &limit.model {
            Some(name) => !name.is_empty() && model.contains(&name.to_lowercase()),
            None => true,
        };
        let all: Vec<Limit> = self.limits.iter().filter(counts).cloned().collect();
        let spent = all.iter().any(|limit| 100.0 - limit.used < NOTHING);
        if !(spent && self.paid) {
            return all;
        }
        // The plan's limits do not stop it. Low enough for another agent to take over if there is one.
        vec![Limit {
            used: 100.0 - NOTHING,
            until: all.iter().filter_map(|limit| limit.until).max(),
            model: None,
        }]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RESET_MS: u64 = 1_798_081_200_000;

    /// How much each has left. None for not signed in.
    fn accounts(claude: Option<f64>, codex: Option<f64>) -> Accounts {
        let account = |agent, left: Option<f64>, until| Account {
            problem: left.is_none().then(|| not_connected(agent)),
            limits: left.map_or(vec![], |left| {
                vec![Limit {
                    used: 100.0 - left,
                    until: Some(until),
                    model: None,
                }]
            }),
            paid: false,
        };
        Accounts {
            claude: account(Agent::Claude, claude, RESET_MS),
            codex: account(Agent::Codex, codex, RESET_MS + 60_000),
        }
    }

    fn picked(
        space: Space,
        accounts: &Accounts,
        balance: bool,
        current: Option<Agent>,
    ) -> Option<Agent> {
        let assistants = Assistants {
            balance,
            ..Assistants::default()
        };
        match pick(space, accounts, &assistants, Role::Lead, current) {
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
            let accounts = accounts(Some(left.0), Some(left.1));
            let got = picked(Space::Personal, &accounts, true, current);
            assert_eq!(got, expected, "{left:?} {current:?}");
        }
    }

    #[test]
    fn the_line_is_the_users() {
        let assistants = Assistants {
            line: 40,
            ..Assistants::default()
        };
        let agent = |left| match pick(
            Space::Personal,
            &accounts(Some(left), Some(90.0)),
            &assistants,
            Role::Lead,
            None,
        ) {
            Pick::Use(choice) => choice.agent,
            Pick::Wait(hold) => panic!("{hold:?}"),
        };
        assert_eq!([agent(40.0), agent(39.0)], [Agent::Claude, Agent::Codex]);
    }

    #[test]
    fn without_a_second_agent_the_users_choice_goes_on_to_the_end() {
        let claude = Some(Agent::Claude);
        for (space, codex, balance) in [
            (Space::Work, Some(90.0), true),
            (Space::Personal, Some(90.0), false),
            (Space::Personal, None, true),
        ] {
            let low = accounts(Some(5.0), codex);
            assert_eq!(picked(space, &low, balance, None), claude);
            let out = accounts(Some(0.0), codex);
            assert_eq!(picked(space, &out, balance, None), None);
        }
        // Signed out, it says so itself when it is asked.
        let accounts = accounts(None, Some(90.0));
        assert_eq!(picked(Space::Personal, &accounts, true, None), claude);
        assert!(problem(&accounts, Agent::Claude).unwrap().contains("연결"));
    }

    #[test]
    fn a_hold_tells_when_the_first_plan_starts_over() {
        let assistants = Assistants::default();
        let pick = |accounts| {
            pick(
                Space::Personal,
                &accounts,
                &assistants,
                Role::Secretary,
                None,
            )
        };
        let Pick::Wait(hold) = pick(accounts(Some(0.0), Some(0.0))) else {
            panic!("somebody was picked");
        };
        assert_eq!(hold.until, Some(RESET_MS));
        assert_eq!(hold.reason, "Claude Code와 Codex의 사용량을 다 썼습니다.");
    }

    #[test]
    fn an_agent_that_says_nothing_is_kept_but_not_changed_to() {
        let mut unknown = accounts(Some(50.0), Some(5.0));
        unknown.claude.limits = vec![];
        let claude = Some(Agent::Claude);
        assert_eq!(picked(Space::Personal, &unknown, true, None), claude);
        let mut unknown = accounts(Some(5.0), Some(50.0));
        unknown.codex.limits = vec![];
        assert_eq!(picked(Space::Personal, &unknown, true, None), claude);
    }

    #[test]
    fn limits_of_one_model_and_paid_use_count_where_they_apply() {
        let limit = |used, model: Option<&str>| Limit {
            used,
            until: None,
            model: model.map(str::to_string),
        };
        let mut account = Account {
            limits: vec![limit(100.0, None), limit(95.0, Some("Opus"))],
            paid: true,
            ..Account::default()
        };
        assert_eq!(account.limits_for("")[0].used, 99.0);
        account.paid = false;
        assert_eq!(account.limits_for("").len(), 1);
        assert_eq!(account.limits_for("claude-opus-5-6").len(), 2);
    }
}
