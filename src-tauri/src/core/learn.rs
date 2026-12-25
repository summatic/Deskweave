//! Learns from finished work which model does well at which difficulty, and proposes a change. The
//! user decides on each. Nothing here changes a choice by itself.

use serde::{Deserialize, Serialize};

use super::agent::{agents_for, Agent, Choice, Level, Levels, Mode, Space};

/// Fewer nodes than this say nothing about a model.
const ENOUGH: usize = 8;
/// Only so many of the last nodes of a level count, because models and projects change.
const MOST: usize = 60;
/// Another model has to do this much better, as a share of its nodes.
const BETTER: f64 = 0.2;
/// After a change, this much worse than before is enough to propose the way back.
const WORSE: f64 = 0.1;
const LEVELS: [Level; 3] = [Level::High, Level::Med, Level::Easy];

/// How one node of a finished run went.
#[derive(Clone, Debug, PartialEq)]
pub struct Went {
    pub level: Level,
    /// Who did it, with the model's full name.
    pub choice: Choice,
    /// It passed at the first try, and the user did not send the result back.
    pub well: bool,
    /// Unix milliseconds.
    pub at: u64,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct Tally {
    pub choice: Choice,
    pub nodes: usize,
    pub well: usize,
}

impl Tally {
    fn share(&self) -> f64 {
        self.well as f64 / self.nodes.max(1) as f64
    }
}

/// A change that the user took, with what spoke for it.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct Taken {
    pub level: Level,
    pub from: Tally,
    pub to: Choice,
    pub at: u64,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Proposal {
    pub level: Level,
    /// The model of now, over the last nodes.
    pub now: Tally,
    /// The other one, over the nodes that it did among the same last ones.
    pub other: Tally,
    /// It was the choice before, and the change made it worse.
    pub back: bool,
}

/// At most one for each level. `taken` are the user's earlier changes, oldest first.
pub fn propose(space: Space, went: &[Went], levels: &Levels, taken: &[Taken]) -> Vec<Proposal> {
    let of_level = |level| {
        let now = levels.get(level)?;
        // Nobody can tell which model an agent's own default was.
        if now.model.trim().is_empty() {
            return None;
        }
        let mut all: Vec<&Went> = went.iter().filter(|it| it.level == level).collect();
        all.sort_by_key(|it| it.at);
        let all = &all[all.len().saturating_sub(MOST)..];
        way_back(level, all, now, taken).or_else(|| better(space, level, all, now))
    };
    LEVELS.into_iter().filter_map(of_level).collect()
}

fn way_back(level: Level, all: &[&Went], now: &Choice, taken: &[Taken]) -> Option<Proposal> {
    let last = taken.iter().rev().find(|it| it.level == level)?;
    if last.to != *now {
        return None;
    }
    let since = all.iter().filter(|it| it.at >= last.at && is(now, it));
    let since = tally(now, since.copied());
    let worse = since.nodes >= ENOUGH && last.from.share() - since.share() >= WORSE;
    worse.then(|| Proposal {
        level,
        now: since,
        other: last.from.clone(),
        back: true,
    })
}

fn better(space: Space, level: Level, all: &[&Went], now: &Choice) -> Option<Proposal> {
    let own = tally(now, all.iter().filter(|it| is(now, it)).copied());
    if own.nodes < ENOUGH {
        return None;
    }
    let mut others: Vec<Tally> = Vec::new();
    // From the newest, so that the effort is the one used last.
    for it in all.iter().rev().filter(|it| !is(now, it)) {
        let model = |tally: &Tally| (tally.choice.agent, tally.choice.model.clone());
        let known = (it.choice.agent, it.choice.model.clone());
        if known.1.is_empty() || others.iter().any(|other| model(other) == known) {
            continue;
        }
        let same = all
            .iter()
            .filter(|one| (one.choice.agent, one.choice.model.clone()) == known);
        others.push(tally(&it.choice, same.copied()));
    }
    others
        .into_iter()
        .filter(|other| other.nodes >= ENOUGH && other.share() - own.share() >= BETTER)
        .filter(|other| takes_all_work(space, other.choice.agent, now.agent))
        .max_by(|a, b| a.share().total_cmp(&b.share()))
        .map(|other| Proposal {
            level,
            now: own,
            other,
            back: false,
        })
}

/// A level is for nodes that only read as well, which not every agent may do.
fn takes_all_work(space: Space, agent: Agent, now: Agent) -> bool {
    agent == now || agents_for(space, Mode::Ask, agent).is_ok()
}

/// Whether `choice` names the model that did it. A choice may have a short name, such as `opus`.
fn is(choice: &Choice, went: &Went) -> bool {
    let model = went.choice.model.to_lowercase();
    went.choice.agent == choice.agent && model.contains(&choice.model.trim().to_lowercase())
}

fn tally<'a>(choice: &Choice, went: impl Iterator<Item = &'a Went>) -> Tally {
    let went: Vec<&Went> = went.collect();
    Tally {
        choice: choice.clone(),
        nodes: went.len(),
        well: went.iter().filter(|it| it.well).count(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn choice(agent: Agent, model: &str) -> Choice {
        Choice {
            agent,
            model: model.into(),
            effort: "high".into(),
        }
    }

    fn went(model: &str, well: usize, nodes: usize, from: u64) -> Vec<Went> {
        let one = |index: usize| Went {
            level: Level::Med,
            choice: choice(Agent::Claude, model),
            well: index < well,
            at: from + index as u64,
        };
        (0..nodes).map(one).collect()
    }

    fn levels(model: &str) -> Levels {
        Levels {
            med: Some(choice(Agent::Claude, model)),
            ..Levels::default()
        }
    }

    #[test]
    fn another_model_is_proposed_only_if_enough_nodes_say_so() {
        let sonnet = "claude-sonnet-5-6";
        let opus = "claude-opus-5-6";
        for (own, other, proposed) in [
            ((4, 8), (8, 8), true),
            ((4, 7), (8, 8), false),
            ((4, 8), (7, 7), false),
            // Too close to tell.
            ((7, 8), (8, 8), false),
            ((8, 8), (4, 8), false),
        ] {
            let mut all = went(sonnet, own.0, own.1, 0);
            all.extend(went(opus, other.0, other.1, 100));
            let got = propose(Space::Personal, &all, &levels("sonnet"), &[]);
            assert_eq!(got.len(), usize::from(proposed), "{own:?} {other:?}");
            if let Some(got) = got.first() {
                assert_eq!((got.now.well, got.now.nodes), own);
                assert_eq!(got.other.choice, choice(Agent::Claude, opus));
            }
            // The agent's own default could have been either.
            assert_eq!(propose(Space::Personal, &all, &levels(""), &[]), []);
        }
    }

    #[test]
    fn an_agent_that_may_not_only_read_is_not_proposed() {
        let mut all = went("claude-sonnet-5-6", 0, 8, 0);
        for it in went("gpt", 8, 8, 100) {
            all.push(Went {
                choice: choice(Agent::Codex, "gpt"),
                ..it
            });
        }
        assert_eq!(propose(Space::Personal, &all, &levels("sonnet"), &[]), []);
    }

    #[test]
    fn a_change_that_made_it_worse_can_be_taken_back() {
        let to = choice(Agent::Claude, "opus");
        let taken = [Taken {
            level: Level::Med,
            from: Tally {
                choice: choice(Agent::Claude, "sonnet"),
                nodes: 10,
                well: 7,
            },
            to,
            at: 100,
        }];
        let after = |well| {
            // What it did before the change does not count for the change.
            let mut all = went("claude-opus-5-6", 8, 8, 0);
            all.extend(went("claude-opus-5-6", well, 10, 100));
            propose(Space::Personal, &all, &levels("opus"), &taken)
        };
        let got = after(5);
        assert!(got[0].back && got[0].other.choice.model == "sonnet");
        assert_eq!((got[0].now.well, got[0].now.nodes), (5, 10));
        assert_eq!(after(7), []);
        // The user chose something else since.
        let all = went("claude-haiku-5-5", 0, 10, 100);
        assert_eq!(propose(Space::Personal, &all, &levels("haiku"), &taken), []);
    }
}
