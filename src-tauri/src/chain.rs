//! Carries on a run where it stopped: after the user approved a node's result, or from the node that
//! failed. Evoroute can do neither inside one of its runs, so the rest of the graph becomes a new
//! one that works on in the copy of the last. The app shows them as a single run, named after the
//! first one.
//!
//! The next part is started by what the user does and never by itself, so nothing is lost when the
//! app is closed in between.

use std::collections::{HashMap, HashSet};
use std::sync::Mutex;

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tauri::{State, WebviewWindow};

use crate::desk::Desks;
use crate::evoroute::checked;
use crate::golden::is_trial;
use crate::workflows::{workflows_for, Node, Rest, Workflow, Workflows, OWN_PREFIX};

/// Between the workflow and the first run in the id of the later parts' workflow. IDs have no dash.
const LATER: &str = "-r-";
/// Between the workflow and the run of joined workflows that started it.
const JOINED: &str = "-l-";
/// Evoroute reads a definition as a whole, and an agent gains nothing from more than this.
pub(crate) const MOST_OF_A_RESULT: usize = 60_000;

/// Two clicks must not start the rest twice.
static CONTINUING: Mutex<()> = Mutex::new(());

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Verdict {
    Approve,
    /// Do it again, with the user's note.
    Revise,
    /// Stop here.
    Reject,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
struct Decision {
    verdict: Verdict,
    note: String,
}

/// What the user decided, by the attempt that it was about. A later attempt needs its own decision.
type Decisions = HashMap<String, Decision>;

/// The workflow and the first run that an Evoroute run belongs to. None if it is not a workflow's.
pub(crate) fn origin(mission: &Value) -> Option<(String, String)> {
    let workflow = mission["workflow_id"].as_str()?.strip_prefix(OWN_PREFIX)?;
    let (workflow, first) = match workflow.split_once(LATER) {
        Some((workflow, first)) => (workflow, first),
        None => (workflow, mission["id"].as_str()?),
    };
    let workflow = workflow.split_once(JOINED).map_or(workflow, |(own, _)| own);
    Some((workflow.to_string(), first.to_string()))
}

pub(crate) fn joined_id(workflow: &str, joined_run: &str) -> String {
    format!("{OWN_PREFIX}{workflow}{JOINED}{joined_run}")
}

fn later_id(workflow: &str, first: &str) -> String {
    format!("{OWN_PREFIX}{workflow}{LATER}{first}")
}

/// Paused, with no agent running any more.
fn is_paused(mission: &Value) -> bool {
    mission["status"] == "queued" && mission["held_at"].is_number()
}

/// Everything known about one run.
struct Chain {
    workflow: String,
    first: String,
    /// Evoroute's answers, oldest first.
    parts: Vec<Value>,
    graph: Workflow,
    decisions: Decisions,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Standing {
    /// Finished, and approved where that is needed.
    Passed,
    Review,
    Rejected,
    /// Has to run, for the first time or again.
    Open,
}

impl Chain {
    fn last(&self) -> &Value {
        &self.parts.last().expect("a run has a first part")["mission"]
    }

    fn is_going(&self) -> bool {
        self.last()["finished_at"].is_null()
    }

    /// The node's step in the newest part that has it.
    fn step(&self, node: &str) -> Option<&Value> {
        self.parts.iter().rev().find_map(|part| {
            let steps = part["steps"].as_array()?;
            steps.iter().find(|step| step["step_id"] == node)
        })
    }

    fn attempt(&self, node: &str) -> Option<&str> {
        let attempts = self.step(node)?["attempts"].as_array()?;
        attempts.last()?["id"].as_str()
    }

    fn decision(&self, node: &str) -> Option<&Decision> {
        self.decisions.get(self.attempt(node)?)
    }

    fn standing(&self, node: &Node) -> Standing {
        let status = self.step(&node.id).map(|step| &step["status"]);
        if status.is_none_or(|status| status != "succeeded" && status != "skipped_by_condition") {
            return Standing::Open;
        }
        if !node.review {
            return Standing::Passed;
        }
        match self.decision(&node.id).map(|decision| decision.verdict) {
            None => Standing::Review,
            Some(Verdict::Approve) => Standing::Passed,
            Some(Verdict::Revise) => Standing::Open,
            Some(Verdict::Reject) => Standing::Rejected,
        }
    }

    fn any(&self, standing: Standing) -> bool {
        self.graph
            .nodes
            .iter()
            .any(|node| self.standing(node) == standing)
    }

    /// The nodes that can run now, with those that follow them without another review.
    fn next(&self) -> HashSet<String> {
        reachable(&self.graph.nodes, |node| self.standing(node))
    }

    /// The copy that holds the changes so far, or the user's own folder if nothing was changed.
    fn folder(&self) -> Option<&str> {
        self.workspace()
            .or(self.parts[0]["mission"]["inputs"]["folder"].as_str())
    }

    fn workspace(&self) -> Option<&str> {
        self.changed_by()?["workspace"].as_str()
    }

    /// The newest part that has a copy.
    fn changed_by(&self) -> Option<&Value> {
        let mut missions = self.parts.iter().rev().map(|part| &part["mission"]);
        missions.find(|mission| mission["workspace"].is_string())
    }

    fn status(&self) -> &str {
        let status = self.last()["status"].as_str().unwrap_or_default();
        if is_paused(self.last()) {
            "paused"
        } else if self.is_going() || status != "succeeded" {
            status
        } else if self.any(Standing::Rejected) {
            "rejected"
        } else if self.any(Standing::Review) {
            "waiting_review"
        } else if !self.next().is_empty() {
            "held"
        } else {
            status
        }
    }

    /// The parts as one answer in the form of Evoroute's own.
    fn merged(&self) -> Value {
        let status = self.status();
        let mut mission = self.last().clone();
        for (key, value) in self.overview() {
            mission[key] = value;
        }
        let begun = &self.parts[0]["mission"];
        for key in ["inputs", "title", "created_at", "started_at"] {
            mission[key] = begun[key].clone();
        }
        mission["workspace"] = json!(self.workspace());
        mission["workspace_run"] = json!(self.changed_by().map(|part| &part["id"]));
        mission["resumable"] =
            json!(!self.is_going() && status != "waiting_review" && !self.next().is_empty());
        let steps: Vec<Value> = self
            .graph
            .nodes
            .iter()
            .map(|node| self.merged_step(node))
            .collect();
        json!({ "mission": mission, "steps": steps, "graph": self.graph })
    }

    /// What a list of runs shows differently from Evoroute's row of the last part.
    fn overview(&self) -> Vec<(&'static str, Value)> {
        let status = self.status();
        let stands = matches!(status, "waiting_review" | "held");
        let finished = if stands {
            Value::Null
        } else {
            self.last()["finished_at"].clone()
        };
        let reviews: Vec<Value> = self
            .graph
            .nodes
            .iter()
            .filter(|node| !self.is_going() && self.standing(node) == Standing::Review)
            .map(|node| {
                json!({
                    "node": node.id,
                    "name": node.name,
                    "attempt": self.attempt(&node.id),
                    "since": self.last()["finished_at"],
                })
            })
            .collect();
        vec![
            ("status", json!(status)),
            ("finished_at", finished),
            ("reviews", json!(reviews)),
        ]
    }

    fn merged_step(&self, node: &Node) -> Value {
        let Some(step) = self.step(&node.id) else {
            return json!({
                "step_id": node.id, "status": "pending", "output_summary": null,
                "workspace": null, "started_at": null, "finished_at": null, "attempts": [],
            });
        };
        let mut step = step.clone();
        let tries = self.parts.iter().flat_map(|part| {
            let steps = part["steps"].as_array().into_iter().flatten();
            steps
                .filter(|step| step["step_id"] == node.id.as_str())
                .flat_map(|step| step["attempts"].as_array().into_iter().flatten().cloned())
        });
        step["attempts"] = tries.collect();
        match self.standing(node) {
            Standing::Review => step["status"] = json!("waiting_review"),
            Standing::Rejected => step["status"] = json!("rejected"),
            Standing::Open if step["status"] == "succeeded" => step["status"] = json!("pending"),
            _ => {}
        }
        step["review"] = json!(self.decision(&node.id));
        step
    }
}

fn reachable(nodes: &[Node], standing: impl Fn(&Node) -> Standing) -> HashSet<String> {
    let by_id: HashMap<&str, &Node> = nodes.iter().map(|node| (node.id.as_str(), node)).collect();
    let mut next = HashSet::new();
    loop {
        let before = next.len();
        for node in nodes {
            let free = node.after.iter().all(|id| {
                by_id.get(id.as_str()).is_some_and(|before| {
                    standing(before) == Standing::Passed || (next.contains(id) && !before.review)
                })
            });
            if free && standing(node) == Standing::Open {
                next.insert(node.id.clone());
            }
        }
        if next.len() == before {
            return next;
        }
    }
}

/// The nodes of a new run: everything up to the first results that need the user's approval.
pub(crate) fn at_first(nodes: &[Node]) -> HashSet<String> {
    reachable(nodes, |_| Standing::Open)
}

impl Workflows {
    fn decisions_file(first: &str) -> String {
        format!("runs/{first}.json")
    }

    fn chain(&self, workflow: &str, first: &str) -> Result<Chain, String> {
        let decisions = self
            .has_decisions(first)
            .then(|| self.read(&Self::decisions_file(first)))
            .transpose()?;
        let mut parts = vec![self.engine.mission(first)?];
        if decisions.is_some() {
            let path = format!(
                "/api/missions?workflow={}&limit=200",
                later_id(workflow, first)
            );
            let later = self.engine.call("GET", &path, None)?;
            // The newest comes first.
            for part in later["missions"].as_array().into_iter().flatten().rev() {
                parts.push(
                    self.engine
                        .mission(part["id"].as_str().unwrap_or_default())?,
                );
            }
        }
        let mission = &parts.last().expect("has the first")["mission"];
        let graph = self.graph_of(mission)?;
        Ok(Chain {
            workflow: workflow.to_string(),
            first: first.to_string(),
            parts,
            graph,
            decisions: decisions.unwrap_or_default(),
        })
    }

    /// Finds the run by any of its parts.
    fn chain_of(&self, run: &str) -> Result<Chain, String> {
        let detail = self.engine.mission(run)?;
        let (workflow, first) =
            origin(&detail["mission"]).ok_or("워크플로우의 실행이 아닙니다.".to_string())?;
        self.chain(&workflow, &first)
    }

    /// The file is written before a later part starts, so without it there is none.
    fn has_decisions(&self, first: &str) -> bool {
        self.folder.join(Self::decisions_file(first)).exists()
    }

    fn save_decisions(&self, chain: &Chain) -> Result<(), String> {
        self.write_json(&Self::decisions_file(&chain.first), &chain.decisions)
    }

    /// One run with all of its parts, and the graph it follows.
    pub fn run_detail(&self, run: &str) -> Result<Value, String> {
        let chain = self.chain_of(run)?;
        let mut merged = chain.merged();
        merged["workflow"] = json!(chain.workflow);
        merged["first"] = json!(chain.first);
        let parts = chain.parts.iter().map(|part| &part["mission"]["id"]);
        merged["parts"] = parts.cloned().collect();
        Ok(merged)
    }

    /// Makes one row out of the parts of each run. `part` is the Evoroute run it stands at.
    pub(crate) fn as_runs(&self, missions: &Value) -> Value {
        let mut known = HashSet::new();
        let mut rows = Vec::new();
        for mission in missions["missions"].as_array().into_iter().flatten() {
            // Trials of a bot are no work of the user. `golden` looks after them.
            if mission["workflow_id"].as_str().is_some_and(is_trial) {
                continue;
            }
            let mut row = mission.clone();
            row["part"] = mission["id"].clone();
            let Some((workflow, first)) = origin(mission) else {
                rows.push(row);
                continue;
            };
            // The newest part comes first, and stands for all of them.
            if !known.insert(first.clone()) {
                continue;
            }
            let needs_review = || {
                let graph = self.graph_of(mission);
                graph.is_ok_and(|graph| graph.nodes.iter().any(|node| node.review))
            };
            if self.has_decisions(&first) || needs_review() {
                // Without an answer the row of the part is still right about that part.
                if let Ok(chain) = self.chain(&workflow, &first) {
                    row = chain.last().clone();
                    row["part"] = row["id"].clone();
                    row["agents"] = mission["agents"].clone();
                    row["created_at"] = chain.parts[0]["mission"]["created_at"].clone();
                    for (key, value) in chain.overview() {
                        row[key] = value;
                    }
                }
            }
            if is_paused(&row) {
                row["status"] = json!("paused");
            }
            row["id"] = json!(first);
            row["workflow_id"] = json!(format!("{OWN_PREFIX}{workflow}"));
            rows.push(row);
        }
        json!({ "missions": rows })
    }

    /// Keeps what the user decided about a node's result, and carries on if nothing else waits.
    pub fn review(
        &self,
        run: &str,
        attempt: &str,
        verdict: Verdict,
        note: &str,
    ) -> Result<(), String> {
        let _continuing = CONTINUING.lock().unwrap_or_else(|err| err.into_inner());
        let mut chain = self.chain_of(run)?;
        if chain.is_going() {
            return Err("함께 도는 노드가 끝난 뒤에 정할 수 있습니다.".into());
        }
        let waits = chain.graph.nodes.iter().any(|node| {
            chain.attempt(&node.id) == Some(attempt)
                && matches!(chain.standing(node), Standing::Review | Standing::Rejected)
        });
        if !waits {
            return Err("이미 정한 결과입니다.".into());
        }
        if verdict == Verdict::Revise && note.trim().is_empty() {
            return Err("고칠 점을 적어 주세요.".into());
        }
        let decision = Decision {
            verdict,
            note: note.trim().to_string(),
        };
        chain.decisions.insert(attempt.to_string(), decision);
        self.save_decisions(&chain)?;
        // Anything that failed waits for its own button.
        let carried = if chain.status() == "held" {
            self.carry_on(&chain).map_err(|err| {
                format!("결정은 저장했지만 이어서 시작하지 못했습니다. ‘이어서 실행’을 눌러 주세요. {err}")
            })
        } else {
            Ok(())
        };
        carried.and(self.look_again(&chain.first))
    }

    /// Runs what is left, from the nodes that failed or never started.
    pub fn resume(&self, run: &str) -> Result<(), String> {
        let _continuing = CONTINUING.lock().unwrap_or_else(|err| err.into_inner());
        let chain = self.chain_of(run)?;
        if chain.is_going() {
            return Err("이미 실행하고 있습니다.".into());
        }
        self.save_decisions(&chain)?;
        self.carry_on(&chain)?;
        self.look_again(&chain.first)
    }

    /// Pauses a run, or lets it go on. Edits made during the pause need a new part, because a run
    /// keeps the graph that it started with.
    pub fn pause(&self, run: &str, paused: bool) -> Result<(), String> {
        let _continuing = CONTINUING.lock().unwrap_or_else(|err| err.into_inner());
        let chain = self.chain_of(run)?;
        let last = chain.last()["id"].as_str().unwrap_or_default().to_string();
        if paused || !is_paused(chain.last()) || !self.can_restart_edited(&chain) {
            return self.engine.hold(&last, paused).map(|_| ());
        }
        // The new part first, so that the run never looks cancelled to those who follow it.
        self.save_decisions(&chain)?;
        self.carry_on(&chain)?;
        self.engine.cancel(&last).map(|_| ())
    }

    /// Lets a run that failed or waits for an agent's plan go on in a new part, as `workflow` says now.
    pub(crate) fn restart_spent(&self, run: &str, workflow: &Workflow) -> Result<bool, String> {
        let _continuing = CONTINUING.lock().unwrap_or_else(|err| err.into_inner());
        let chain = self.chain_of(run)?;
        let waits = chain.status() == "waiting_quota";
        if !waits && chain.status() != "failed" {
            return Ok(false);
        }
        if let Some(problem) = self.save(workflow)? {
            return Err(problem);
        }
        let last = chain.last()["id"].as_str().unwrap_or_default().to_string();
        // In this order for the same reason as in `pause`.
        self.save_decisions(&chain)?;
        self.carry_on(&chain)?;
        if waits {
            self.engine.cancel(&last)?;
        }
        Ok(true)
    }

    /// Whether the user changed a node that has not started. A node in the middle of its tries, as
    /// after an answer to its question, would lose them in a new part.
    fn can_restart_edited(&self, chain: &Chain) -> bool {
        let nodes = chain.next();
        let begun = chain.parts.last().and_then(|part| part["steps"].as_array());
        let begun = begun.into_iter().flatten().any(|step| {
            step["status"] == "ready" && step["attempts"].as_array().is_some_and(|a| !a.is_empty())
        });
        !begun && self.edited(chain, &nodes) != chain.graph
    }

    fn carry_on(&self, chain: &Chain) -> Result<(), String> {
        let nodes = chain.next();
        if nodes.is_empty() {
            return Err("더 실행할 노드가 없습니다.".into());
        }
        let graph = self.edited(chain, &nodes);
        let mut results = HashMap::new();
        let mut notes = HashMap::new();
        for node in graph.nodes.iter().filter(|n| nodes.contains(&n.id)) {
            for before in node.after.iter().filter(|id| !nodes.contains(*id)) {
                results.insert(before.clone(), self.result(chain, before)?);
            }
            let decision = chain.decision(&node.id);
            if let Some(decision) = decision.filter(|d| d.verdict == Verdict::Revise) {
                let last = self.result(chain, &node.id)?;
                notes.insert(
                    node.id.clone(),
                    format!(
                        "# 지난번에 낸 결과\n{last}\n\n# 사용자의 수정 지시\n{}",
                        decision.note
                    ),
                );
            }
        }
        let rest = Rest {
            id: later_id(&chain.workflow, &chain.first),
            nodes,
            results,
            notes,
        };
        let begun = &chain.parts[0]["mission"];
        let inputs = json!({
            "folder": chain.folder(),
            "prompt": begun["inputs"]["prompt"],
        });
        let published = self.publish_rest(&graph, &rest)?;
        let title = begun["title"].as_str().unwrap_or_default();
        self.start(&published, inputs, title).map(|_| ())
    }

    /// The graph with the user's newest edits of these nodes. What a node is told can be changed
    /// until it starts. The connections stay as they were.
    fn edited(&self, chain: &Chain, nodes: &HashSet<String>) -> Workflow {
        let mut graph = chain.graph.clone();
        let saved: Option<Workflow> = self.read(&format!("{}.json", chain.workflow)).ok();
        for node in graph.nodes.iter_mut().filter(|n| nodes.contains(&n.id)) {
            let edited = saved.iter().flat_map(|saved| &saved.nodes);
            let mut edited = edited.filter(|other| other.id == node.id && other.mode == node.mode);
            if let Some(edited) = edited.next() {
                node.name = edited.name.clone();
                node.prompt = edited.prompt.clone();
                node.worker = edited.worker.clone();
                node.bot = edited.bot.clone();
                node.check = edited.check.clone();
            }
        }
        graph
    }

    fn result(&self, chain: &Chain, node: &str) -> Result<String, String> {
        let attempt = chain
            .attempt(node)
            .ok_or("앞 노드의 결과를 찾지 못했습니다.".to_string())?;
        let answer = self.engine.attempt(attempt)?;
        let text = answer["final_output"]["text"].as_str().unwrap_or_default();
        Ok(text.chars().take(MOST_OF_A_RESULT).collect())
    }
}

#[tauri::command(async)]
pub fn workflow_run_detail(window: WebviewWindow, id: String) -> Result<Value, String> {
    workflows_for(&window)?.run_detail(checked(&id)?)
}

#[tauri::command(async)]
pub fn workflow_review(
    window: WebviewWindow,
    desks: State<'_, Desks>,
    run: String,
    attempt: String,
    verdict: Verdict,
    note: String,
) -> Result<(), String> {
    workflows_for(&window)?.review(checked(&run)?, &attempt, verdict, &note)?;
    desks.of(&window)?.rejoin(&run)
}

#[tauri::command(async)]
pub fn workflow_resume(
    window: WebviewWindow,
    desks: State<'_, Desks>,
    run: String,
) -> Result<(), String> {
    workflows_for(&window)?.resume(checked(&run)?)?;
    desks.of(&window)?.rejoin(&run)
}

#[tauri::command(async)]
pub fn workflow_pause(window: WebviewWindow, run: String, paused: bool) -> Result<(), String> {
    workflows_for(&window)?.pause(checked(&run)?, paused)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::evoroute::Mode;
    use crate::workflows::{Level, Worker};

    fn node(id: &str, review: bool, after: &[&str]) -> Node {
        Node {
            id: id.into(),
            name: id.into(),
            prompt: "일".into(),
            mode: Mode::Ask,
            worker: Worker::Level { level: Level::Med },
            after: after.iter().map(|id| id.to_string()).collect(),
            check: String::new(),
            tidy: false,
            review,
            bot: None,
            x: 0.0,
            y: 0.0,
        }
    }

    fn sorted(nodes: HashSet<String>) -> Vec<String> {
        let mut nodes: Vec<String> = nodes.into_iter().collect();
        nodes.sort();
        nodes
    }

    #[test]
    fn nothing_starts_behind_a_result_that_needs_approval() {
        // In no particular order, as the user may have drawn them.
        let nodes = [
            node("d", false, &["b", "c"]),
            node("b", true, &["a"]),
            node("c", false, &["a"]),
            node("a", false, &[]),
        ];
        assert_eq!(sorted(at_first(&nodes)), ["a", "b", "c"]);
        let after = |b| {
            sorted(reachable(&nodes, |node| match node.id.as_str() {
                "b" => b,
                "d" => Standing::Open,
                _ => Standing::Passed,
            }))
        };
        assert!(after(Standing::Review).is_empty());
        assert!(after(Standing::Rejected).is_empty());
        assert_eq!(after(Standing::Passed), ["d"]);
        assert_eq!(after(Standing::Open), ["b"]);
    }

    #[test]
    fn every_part_leads_to_the_first_run() {
        let of = |id: &str, workflow: &str| origin(&json!({ "id": id, "workflow_id": workflow }));
        let own = Some(("w1".to_string(), "m1".to_string()));
        assert_eq!(of("m1", "dw-w1"), own);
        assert_eq!(of("m9", &later_id("w1", "m1")), own);
        assert_eq!(of("m1", &joined_id("w1", "j1")), own);
        assert_eq!(of("m1", "deskweave-ask"), None);
    }
}
