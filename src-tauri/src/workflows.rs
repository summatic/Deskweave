//! Workflows that the user makes in the app: agents connected in a graph, where each one gets the
//! results of the ones before it. Evoroute runs them; this file keeps them and turns each one into
//! an Evoroute definition.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::fs;
use std::io;
use std::path::PathBuf;
use std::sync::Mutex;

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tauri::WebviewWindow;

use crate::evoroute::{agents_for, checked, evoroute_for, title_of, Agent, Evoroute, Mode};
use crate::space::Space;

/// Marks the first line of a definition, which holds the graph as it was drawn. A past run is shown
/// with it, whatever the workflow looks like by then.
const DRAWN: &str = "# deskweave: ";
/// In front of the ids that Evoroute knows the workflows by.
pub(crate) const OWN_PREFIX: &str = "dw-";
const LEVELS_FILE: &str = "levels.json";
const ASSISTANTS_FILE: &str = "assistants.json";
const REGISTERED: &str = "registered";
const MAX_NODES: usize = 30;
/// A node that has a check command gets its failures back this many times in total.
const CHECKED_ATTEMPTS: usize = 3;
/// Every question to the user ends an attempt, so a run needs more of them than it has nodes.
const ATTEMPTS_FOR_QUESTIONS: usize = 20;
const NODE_MINUTES: usize = 60;
const MAX_RUN_MINUTES: usize = 24 * 60;

/// Evoroute's own protocol for asking (`request_input`). The last option is always free text.
const HOW_TO_ASK: &str = r#"# 사용자에게 물어야 할 때
사용자만 정할 수 있는 것이 있어 일을 이어 갈 수 없으면 추측하지 말고 물어보세요. 물을 때는 다른 글이나 코드 블록 없이 아래 형식의 JSON 하나만 최종 답으로 냅니다. 답을 받으면 이 일을 처음부터 다시 맡게 되고, 그때 질문과 답이 함께 전달됩니다. 선택지는 직접 답하기를 포함해 5개까지입니다.
{"request_input": {"title": "짧은 제목", "text": "질문과 고르는 데 필요한 배경", "options": [{"id": "a", "label": "고를 수 있는 답"}, {"id": "own", "label": "직접 답하기", "modal": {"title": "직접 답하기", "inputLabel": "답"} }]} }"#;

/// Saving reads the registered versions first, and two saves must not pick the same next one.
static PUBLISHING: Mutex<()> = Mutex::new(());

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct Workflow {
    pub id: String,
    pub name: String,
    pub nodes: Vec<Node>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct Node {
    pub id: String,
    pub name: String,
    pub prompt: String,
    pub mode: Mode,
    pub worker: Worker,
    /// The nodes whose results this one gets.
    pub after: Vec<String>,
    /// A shell command that has to succeed in the changed copy. Empty for none.
    pub check: String,
    pub x: f64,
    pub y: f64,
}

/// Who does a node's work: whatever the user chose for a difficulty, or one choice for this node.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(tag = "by", rename_all = "snake_case")]
pub enum Worker {
    Level { level: Level },
    Choice(Choice),
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Level {
    High,
    Med,
    Easy,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct Choice {
    pub agent: Agent,
    /// Empty for the agent's own default. The same goes for the effort.
    pub model: String,
    pub effort: String,
}

/// Empty until the user has chosen. The app never picks a model by itself.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
pub struct Levels {
    pub high: Option<Choice>,
    pub med: Option<Choice>,
    pub easy: Option<Choice>,
}

/// Who the secretary and the leads are.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct Assistants {
    pub secretary: Choice,
    pub lead: Choice,
}

impl Default for Assistants {
    /// Claude Code with the model it uses by itself.
    fn default() -> Self {
        let choice = Choice {
            agent: Agent::Claude,
            model: String::new(),
            effort: String::new(),
        };
        Self {
            secretary: choice.clone(),
            lead: choice,
        }
    }
}

#[derive(Debug, Serialize)]
pub struct Library {
    pub workflows: Vec<Workflow>,
    pub levels: Levels,
}

/// What Evoroute knows a registered workflow by.
#[derive(Debug, PartialEq)]
pub struct Published {
    pub id: String,
    pub version: u64,
    pub agents: Vec<&'static str>,
}

impl Levels {
    pub(crate) fn get(&self, level: Level) -> Option<&Choice> {
        match level {
            Level::High => self.high.as_ref(),
            Level::Med => self.med.as_ref(),
            Level::Easy => self.easy.as_ref(),
        }
    }
}

impl Workflow {
    /// Returns the definition for Evoroute and the agents it uses. Says which node is not ready.
    pub fn compile(
        &self,
        space: Space,
        levels: &Levels,
        version: u64,
    ) -> Result<(String, Vec<&'static str>), String> {
        if self.nodes.is_empty() {
            return Err("노드가 없습니다.".into());
        }
        if self.nodes.len() > MAX_NODES {
            return Err(format!("노드는 {MAX_NODES}개까지 쓸 수 있습니다."));
        }
        let by_id: HashMap<&str, &Node> = self.nodes.iter().map(|n| (n.id.as_str(), n)).collect();
        let mut inputs = json!({
            "folder": { "type": "path", "required": true },
            "prompt": { "type": "string", "default": "따로 없음" },
        });
        let mut agents = BTreeSet::new();
        let mut steps = Vec::new();
        let mut drawn = self.clone();
        for (node, drawn) in self.nodes.iter().zip(&mut drawn.nodes) {
            let problem = |text: &str| format!("‘{}’ 노드: {text}", node.name);
            checked(&node.id)?;
            if node.prompt.trim().is_empty() {
                return Err(problem("할 일을 적어 주세요."));
            }
            let choice = match &node.worker {
                Worker::Choice(choice) => choice,
                Worker::Level { level } => levels
                    .get(*level)
                    .ok_or_else(|| problem("난이도별 모델을 먼저 정해 주세요."))?,
            };
            if choice.agent == Agent::Auto {
                return Err(problem("에이전트를 골라 주세요."));
            }
            let agent = agents_for(space, node.mode, choice.agent).map_err(|err| problem(&err))?[0];
            agents.insert(agent);
            // A run shows who did the work, also after the levels have changed.
            if let Worker::Level { .. } = node.worker {
                drawn.worker = Worker::Choice(choice.clone());
            }

            // The user's text goes in as an input, because Evoroute would read {{ }} in a prompt.
            let text = format!("text_{}", node.id);
            inputs[&text] = json!({ "type": "string", "default": node.prompt });
            let mut prompt = format!("{{{{inputs.{text}}}}}\n\n# 전체 요청\n{{{{inputs.prompt}}}}");
            for id in &node.after {
                let before = by_id
                    .get(id.as_str())
                    .ok_or_else(|| problem("없는 노드와 이어져 있습니다."))?;
                let name = before.name.replace(['{', '}'], "");
                prompt += &format!("\n\n# 앞 노드 ‘{name}’의 결과\n{{{{steps.{id}.output}}}}");
            }
            prompt += &format!("\n\n{HOW_TO_ASK}");

            let mut route = json!({ "agent": agent });
            for (key, value) in [("model", &choice.model), ("effort", &choice.effort)] {
                if !value.trim().is_empty() {
                    route[key] = json!(value.trim());
                }
            }
            // After a change the nodes look at the changed copy, and before it at the folder itself.
            let (workspace, profile) = match node.mode {
                Mode::Change => ("clone", "workspace-write"),
                Mode::Ask if follows_change(node, &by_id) => ("clone", "read-only"),
                Mode::Ask => ("shared_readonly", "read-only"),
            };
            let mut verify = vec![json!({ "type": "output_nonempty" })];
            let check = node.check.trim();
            let attempts = if node.mode == Mode::Change && !check.is_empty() {
                verify.push(json!({ "type": "command", "run": check }));
                CHECKED_ATTEMPTS
            } else {
                1
            };
            steps.push(json!({
                "id": node.id,
                "kind": if node.mode == Mode::Change { "change" } else { "research" },
                "depends_on": node.after,
                "workspace": workspace,
                "permission_profile": profile,
                "route": route,
                "prompt": prompt,
                // Only a failed check is worth another try. Anything else stops with its reason,
                // and the user decides whether to run it again.
                "retry": {
                    "max_attempts": attempts,
                    "same_agent_retries": attempts - 1,
                    "max_transient_reroutes": 0,
                },
                "verify": verify,
            }));
        }
        let most = self.nodes.len() * CHECKED_ATTEMPTS + ATTEMPTS_FOR_QUESTIONS;
        let definition = json!({
            "id": self.registered_id(),
            "version": version,
            "description": self.name,
            "inputs": inputs,
            "limits": {
                "max_attempts_total": most,
                "max_wall_minutes": (most * NODE_MINUTES).min(MAX_RUN_MINUTES),
            },
            "defaults": { "timeout_minutes": NODE_MINUTES },
            "steps": steps,
        });
        // JSON is also YAML, and its strings cannot end the comment line early.
        let drawn = serde_json::to_string(&drawn).map_err(|err| err.to_string())?;
        Ok((
            format!("{DRAWN}{drawn}\n{definition:#}\n"),
            agents.into_iter().collect(),
        ))
    }

    pub(crate) fn registered_id(&self) -> String {
        format!("{OWN_PREFIX}{}", self.id)
    }
}

fn follows_change(node: &Node, by_id: &HashMap<&str, &Node>) -> bool {
    let mut seen = HashSet::new();
    let mut open: Vec<&str> = node.after.iter().map(String::as_str).collect();
    while let Some(id) = open.pop() {
        let Some(before) = by_id.get(id).filter(|_| seen.insert(id)) else {
            continue;
        };
        if before.mode == Mode::Change {
            return true;
        }
        open.extend(before.after.iter().map(String::as_str));
    }
    false
}

/// Reads the graph back from a definition made by `compile`.
fn drawn(definition: &str) -> Option<Workflow> {
    let line = definition.lines().next()?.strip_prefix(DRAWN)?;
    serde_json::from_str(line).ok()
}

/// One space's saved workflows and what Evoroute does with them.
pub struct Workflows {
    engine: Evoroute,
    folder: PathBuf,
}

impl Workflows {
    pub fn new(engine: Evoroute) -> Self {
        let folder = engine.dirs().workflows.clone();
        Self { engine, folder }
    }

    pub fn library(&self) -> Result<Library, String> {
        let fail = |err: io::Error| format!("워크플로우를 읽지 못했습니다: {err}");
        let mut workflows = Vec::new();
        let entries = match fs::read_dir(&self.folder) {
            Ok(entries) => entries,
            Err(err) if err.kind() == io::ErrorKind::NotFound => {
                return Ok(Library {
                    workflows,
                    levels: Levels::default(),
                })
            }
            Err(err) => return Err(fail(err)),
        };
        for entry in entries {
            let path = entry.map_err(fail)?.path();
            let name = path.file_name().unwrap_or_default();
            let settings = name == LEVELS_FILE || name == ASSISTANTS_FILE;
            if path.extension().is_some_and(|kind| kind == "json") && !settings {
                workflows.push(self.read(&name.to_string_lossy())?);
            }
        }
        workflows.sort_by(|a: &Workflow, b| a.name.cmp(&b.name).then_with(|| a.id.cmp(&b.id)));
        Ok(Library {
            workflows,
            levels: self.levels()?,
        })
    }

    fn levels(&self) -> Result<Levels, String> {
        self.read_or_default(LEVELS_FILE)
    }

    pub fn assistants(&self) -> Result<Assistants, String> {
        self.read_or_default(ASSISTANTS_FILE)
    }

    pub fn save_assistants(&self, assistants: &Assistants) -> Result<(), String> {
        let claude = |choice: &Choice| choice.agent == Agent::Claude;
        if !claude(&assistants.secretary) || !claude(&assistants.lead) {
            return Err("비서와 리드는 아직 Claude Code만 맡을 수 있습니다.".into());
        }
        self.write_json(ASSISTANTS_FILE, assistants)
    }

    fn read_or_default<T>(&self, name: &str) -> Result<T, String>
    where
        T: Default + for<'a> Deserialize<'a>,
    {
        if self.folder.join(name).exists() {
            self.read(name)
        } else {
            Ok(T::default())
        }
    }

    fn read<T: for<'a> Deserialize<'a>>(&self, name: &str) -> Result<T, String> {
        let path = self.folder.join(name);
        fs::read(&path)
            .and_then(|bytes| Ok(serde_json::from_slice(&bytes)?))
            .map_err(|err| format!("{}: {err}", path.display()))
    }

    /// Writes a new file and renames it, so that a crash cannot leave half a workflow.
    fn write(&self, name: &str, content: &[u8]) -> Result<PathBuf, String> {
        let path = self.folder.join(name);
        let next = self.folder.join(format!("{name}.next"));
        fs::create_dir_all(path.parent().unwrap_or(&self.folder))
            .and_then(|()| fs::write(&next, content))
            .and_then(|()| fs::rename(&next, &path))
            .map_err(|err| format!("{}: {err}", path.display()))?;
        Ok(path)
    }

    fn write_json(&self, name: &str, value: &impl Serialize) -> Result<(), String> {
        let content = serde_json::to_vec_pretty(value).map_err(|err| err.to_string())?;
        self.write(name, &content).map(|_| ())
    }

    /// Saves a workflow, also one that is not ready to run. Returns why it is not.
    pub fn save(&self, workflow: &Workflow) -> Result<Option<String>, String> {
        checked(&workflow.id)?;
        self.write_json(&format!("{}.json", workflow.id), workflow)?;
        Ok(self.publish(workflow).err())
    }

    /// Past runs stay in Evoroute, and so does the definition. A schedule would go on starting it.
    pub fn delete(&self, id: &str) -> Result<(), String> {
        let registered = format!("{OWN_PREFIX}{}", checked(id)?);
        let schedules = self.engine.call("GET", "/api/schedules", None)?;
        let scheduled = schedules["schedules"]
            .as_array()
            .into_iter()
            .flatten()
            .any(|row| row["definition"]["workflow"] == registered.as_str());
        if scheduled {
            return Err(
                "이 워크플로우의 예약이 있습니다. ‘예약 실행’ 창에서 예약을 먼저 지워 주세요."
                    .into(),
            );
        }
        fs::remove_file(self.folder.join(format!("{}.json", checked(id)?)))
            .map_err(|err| format!("삭제 실패: {err}"))
    }

    /// Saves the choices and gives them to every workflow that can run with them.
    pub fn save_levels(&self, levels: &Levels) -> Result<(), String> {
        self.write_json(LEVELS_FILE, levels)?;
        for workflow in self.library()?.workflows {
            // One that is not ready says so in its own editor.
            let _ = self.publish(&workflow);
        }
        Ok(())
    }

    /// Registers the workflow with Evoroute, as the next version if anything has changed, so that
    /// the latest version is always the saved one.
    pub fn publish(&self, workflow: &Workflow) -> Result<Published, String> {
        let _publishing = PUBLISHING.lock().unwrap_or_else(|err| err.into_inner());
        let space = self.engine.dirs().space;
        let levels = self.levels()?;
        workflow.compile(space, &levels, 1)?;
        let id = workflow.registered_id();
        let known = self.engine.call("GET", "/api/workflows", None)?;
        let latest = known["workflows"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|known| known["id"] == id.as_str())
            .and_then(|known| known["version"].as_u64());
        if let Some(version) = latest {
            let (definition, agents) = workflow.compile(space, &levels, version)?;
            if self.definition(&id, version)? == definition {
                return Ok(Published {
                    id,
                    version,
                    agents,
                });
            }
        }
        let version = latest.unwrap_or(0) + 1;
        let (definition, agents) = workflow.compile(space, &levels, version)?;
        // Evoroute guards the files it has registered and stops agents if one changes, so every
        // version keeps a file of its own.
        let name = format!("{REGISTERED}/{}-{version}.yaml", workflow.id);
        let file = self.write(&name, definition.as_bytes())?;
        self.engine.register(&file)?;
        Ok(Published {
            id,
            version,
            agents,
        })
    }

    fn definition(&self, id: &str, version: u64) -> Result<String, String> {
        let known = self
            .engine
            .call("GET", &format!("/api/workflows/{id}/{version}"), None)?;
        Ok(known["yaml"].as_str().unwrap_or_default().to_string())
    }

    /// Starts a saved workflow. An agent that is signed out holds it back, with the reason.
    pub fn run(&self, id: &str, folder: &str, prompt: &str) -> Result<Value, String> {
        let workflow: Workflow = self.read(&format!("{}.json", checked(id)?))?;
        let published = self.publish(&workflow)?;
        let health = self.engine.agents()?;
        let signed_out = health["agents"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|row| {
                row["model"] == "*"
                    && row["state"] == "unavailable"
                    && published.agents.iter().any(|agent| row["agent"] == *agent)
            });
        if let Some(row) = signed_out {
            return Err(format!(
                "{}에 로그인되어 있지 않아 시작하지 않았습니다. 이 창의 터미널에서 로그인한 뒤 ‘에이전트 작업’ 창에서 다시 확인해 주세요.",
                row["agent"].as_str().unwrap_or_default()
            ));
        }
        let mut inputs = json!({ "folder": self.engine.folder(folder) });
        if !prompt.trim().is_empty() {
            inputs["prompt"] = json!(prompt);
        }
        let title = match title_of(prompt) {
            title if title.is_empty() => workflow.name.clone(),
            title => format!("{} · {title}", workflow.name),
        };
        self.engine.call(
            "POST",
            "/api/missions",
            Some(json!({
                "workflow": published.id,
                "version": published.version,
                "inputs": inputs,
                "agents": published.agents,
                "title": title,
            })),
        )
    }

    pub fn runs(&self, id: &str) -> Result<Value, String> {
        let path = format!("/api/missions?workflow=dw-{}&limit=30", checked(id)?);
        self.engine.call("GET", &path, None)
    }

    /// The graph that a run was started with.
    pub fn drawn(&self, id: &str, version: u64) -> Result<Workflow, String> {
        let definition = self.definition(&format!("dw-{}", checked(id)?), version)?;
        drawn(&definition).ok_or_else(|| "실행한 그래프를 읽지 못했습니다.".to_string())
    }

    /// Questions from all of the space's runs that wait for the user.
    pub fn questions(&self) -> Result<Value, String> {
        let path = "/api/interactions?status=open&target_kind=mission_input&limit=50";
        self.engine.call("GET", path, None)
    }

    pub fn answer(&self, question: &str, action: &str, value: &str) -> Result<Value, String> {
        let mut answer = json!({ "action": action });
        if !value.trim().is_empty() {
            answer["value"] = json!(value.trim());
        }
        let path = format!("/api/interactions/{}/decide", checked(question)?);
        self.engine.call("POST", &path, Some(answer))
    }
}

fn workflows_for(window: &WebviewWindow) -> Result<Workflows, String> {
    evoroute_for(window).map(Workflows::new)
}

#[tauri::command(async)]
pub fn workflow_library(window: WebviewWindow) -> Result<Library, String> {
    workflows_for(&window)?.library()
}

#[tauri::command(async)]
pub fn workflow_save(window: WebviewWindow, workflow: Workflow) -> Result<Option<String>, String> {
    workflows_for(&window)?.save(&workflow)
}

#[tauri::command(async)]
pub fn workflow_delete(window: WebviewWindow, id: String) -> Result<(), String> {
    workflows_for(&window)?.delete(&id)
}

#[tauri::command(async)]
pub fn workflow_levels(window: WebviewWindow, levels: Levels) -> Result<(), String> {
    workflows_for(&window)?.save_levels(&levels)
}

#[tauri::command(async)]
pub fn workflow_run(
    window: WebviewWindow,
    id: String,
    folder: String,
    prompt: String,
) -> Result<Value, String> {
    workflows_for(&window)?.run(&id, &folder, &prompt)
}

#[tauri::command(async)]
pub fn workflow_runs(window: WebviewWindow, id: String) -> Result<Value, String> {
    workflows_for(&window)?.runs(&id)
}

#[tauri::command(async)]
pub fn workflow_drawn(window: WebviewWindow, id: String, version: u64) -> Result<Workflow, String> {
    workflows_for(&window)?.drawn(&id, version)
}

#[tauri::command(async)]
pub fn workflow_questions(window: WebviewWindow) -> Result<Value, String> {
    workflows_for(&window)?.questions()
}

#[tauri::command(async)]
pub fn workflow_answer(
    window: WebviewWindow,
    id: String,
    action: String,
    value: String,
) -> Result<Value, String> {
    workflows_for(&window)?.answer(&id, &action, &value)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn choice(agent: Agent) -> Choice {
        Choice {
            agent,
            model: String::new(),
            effort: String::new(),
        }
    }

    fn node(id: &str, mode: Mode, agent: Agent, after: &[&str]) -> Node {
        Node {
            id: id.into(),
            name: id.into(),
            prompt: "일".into(),
            mode,
            worker: Worker::Choice(choice(agent)),
            after: after.iter().map(|id| id.to_string()).collect(),
            check: String::new(),
            x: 0.0,
            y: 0.0,
        }
    }

    fn workflow(nodes: Vec<Node>) -> Workflow {
        Workflow {
            id: "w1".into(),
            name: "이름".into(),
            nodes,
        }
    }

    fn definition(workflow: &Workflow, levels: &Levels) -> Value {
        let (text, _) = workflow.compile(Space::Personal, levels, 1).unwrap();
        serde_json::from_str(text.split_once('\n').unwrap().1).unwrap()
    }

    #[test]
    fn nodes_after_a_change_read_the_changed_copy() {
        let flow = workflow(vec![
            node("a", Mode::Ask, Agent::Claude, &[]),
            node("b", Mode::Change, Agent::Codex, &["a"]),
            node("c", Mode::Ask, Agent::Claude, &["b"]),
            node("d", Mode::Ask, Agent::Claude, &["c"]),
        ]);
        let made = definition(&flow, &Levels::default());
        let places: Vec<_> = (0..4)
            .map(|i| {
                (
                    made["steps"][i]["workspace"].as_str().unwrap(),
                    made["steps"][i]["permission_profile"].as_str().unwrap(),
                )
            })
            .collect();
        assert_eq!(
            places,
            [
                ("shared_readonly", "read-only"),
                ("clone", "workspace-write"),
                ("clone", "read-only"),
                ("clone", "read-only")
            ]
        );
    }

    #[test]
    fn a_window_refuses_agents_that_are_not_its_own() {
        for (agent, mode) in [(Agent::Codex, Mode::Ask), (Agent::Agy, Mode::Ask)] {
            let flow = workflow(vec![node("a", mode, agent, &[])]);
            let err = flow.compile(Space::Work, &Levels::default(), 1);
            assert!(err.unwrap_err().starts_with("‘a’ 노드"), "{agent:?}");
        }
        let auto = workflow(vec![node("a", Mode::Ask, Agent::Auto, &[])]);
        assert!(auto
            .compile(Space::Personal, &Levels::default(), 1)
            .is_err());
    }

    #[test]
    fn a_level_is_the_users_choice_and_a_run_remembers_it() {
        let mut first = node("a", Mode::Ask, Agent::Claude, &[]);
        first.worker = Worker::Level { level: Level::High };
        let flow = workflow(vec![first]);
        assert!(flow
            .compile(Space::Personal, &Levels::default(), 1)
            .is_err());

        let chosen = Choice {
            agent: Agent::Claude,
            model: "opus".into(),
            effort: "high".into(),
        };
        let levels = Levels {
            high: Some(chosen.clone()),
            ..Levels::default()
        };
        assert_eq!(
            definition(&flow, &levels)["steps"][0]["route"],
            json!({ "agent": "claude", "model": "opus", "effort": "high" })
        );
        let (text, _) = flow.compile(Space::Personal, &levels, 1).unwrap();
        assert_eq!(
            drawn(&text).unwrap().nodes[0].worker,
            Worker::Choice(chosen)
        );
    }

    #[test]
    fn only_a_failed_check_is_tried_again() {
        let mut checked = node("a", Mode::Change, Agent::Claude, &[]);
        checked.check = "npm test".into();
        let flow = workflow(vec![
            checked,
            node("b", Mode::Change, Agent::Claude, &["a"]),
        ]);
        let made = definition(&flow, &Levels::default());
        let retry = |i: usize| made["steps"][i]["retry"].clone();
        assert_eq!(retry(0)["max_attempts"], 3);
        assert_eq!(
            retry(1),
            json!({ "max_attempts": 1, "same_agent_retries": 0, "max_transient_reroutes": 0 })
        );
    }
}
