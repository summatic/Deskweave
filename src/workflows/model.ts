/** Workflows as src-tauri/src/workflows.rs keeps them, and what the screens work out from them. */

import type { Bot } from "../bots/model.ts";
import { type State, STATES } from "../states.ts";
import type { Agent, Attempt, Mission, Mode } from "../panes/agents-model.ts";

export type AgentName = Exclude<Agent, "auto">;
export type Level = "high" | "med" | "easy";

export interface Choice {
  agent: AgentName;
  /** Empty for the agent's own default. The same goes for the effort. */
  model: string;
  effort: string;
}

/** A bot without a model of its own gets the one of the level. */
export type Worker = { by: "level"; level: Level } | { by: "bot"; bot: string; level: Level } | ({ by: "choice" } & Choice);

export interface FlowNode {
  id: string;
  name: string;
  prompt: string;
  mode: Mode;
  worker: Worker;
  /** The nodes whose results this one gets. */
  after: string[];
  check: string;
  /** The nodes after this one wait until the user has approved its result. */
  review?: boolean;
  /** Only in a run: the bot in charge as it was then. */
  bot?: Bot;
  x: number;
  y: number;
}

/** What the graph needs to draw a node or a workflow. */
export type Drawn = Linked & Pick<FlowNode, "name" | "review" | "x" | "y">;
type Linked = Pick<FlowNode, "id" | "after">;

export interface Workflow {
  id: string;
  name: string;
  nodes: FlowNode[];
}

export type Levels = Record<Level, Choice | null> & {
  /** How agents go about changing code. Missing for the app's own way, empty for none. */
  way?: string;
};

export interface Verification {
  type: string;
  verdict: string;
  evidence: string | null;
}

export interface RunStep {
  step_id: string;
  status: string;
  output_summary: string | null;
  workspace: string | null;
  started_at: number | null;
  finished_at: number | null;
  attempts: (Attempt & { effort: string | null; verifications: Verification[] })[];
}

export interface RunDetail {
  /**
   * The Evoroute run that this one stands at. `workspace` is the clone that holds the changes of all
   * nodes, made by the Evoroute run `workspace_run`. `resumable` if it stopped with nodes left to run.
   */
  mission: Mission & {
    inputs: Record<string, string>;
    workspace: string | null;
    workspace_run: string | null;
    resumable: boolean;
  };
  steps: RunStep[];
  graph: Workflow;
  workflow: string;
  /** The ID that the app knows the whole run by. */
  first: string;
}

export interface Question {
  id: string;
  workflow: string;
  /** The run that asks. */
  run: string;
  payload: {
    title: string;
    text: string;
    options: { id: string; label: string; modal?: { title: string; inputLabel: string } }[];
    meta?: { stepId?: string };
  };
}

export const LEVEL_NAMES: Record<Level, string> = { high: "상", med: "중", easy: "하" };
/** How the nodes went that a model did: `well` passed at the first try and were not sent back. */
interface Tally {
  choice: Choice;
  nodes: number;
  well: number;
}

/** Another model for a difficulty, because of how finished work went. */
export interface Proposal {
  level: Level;
  now: Tally;
  other: Tally;
  /** The other one was the choice before, and did better. */
  back: boolean;
}

export function proposalText({ now, other, back }: Proposal): string {
  const share = ({ nodes, well }: Tally) => `${nodes}개 중 ${well}개`;
  return back
    ? `한 번에 끝나고 수정 지시도 없던 노드가 바꾸기 전에는 ${share(other)}, 바꾼 뒤에는 ${share(now)}입니다.`
    : `한 번에 끝나고 수정 지시도 없던 노드가 지금 모델은 ${share(now)}, 제안하는 모델은 ${share(other)}입니다.`;
}

export const LEVELS: Level[] = ["high", "med", "easy"];

export interface Model {
  /** What the agent's command line takes. */
  name: string;
  label: string;
}

const named = (...names: string[]): Model[] => names.map((name) => ({ name, label: name }));

/** Antigravity's names end in the effort. */
const withEfforts = (name: string, label: string, ...efforts: string[]): Model[] =>
  efforts.map((effort) => ({ name: `${name}-${effort}`, label: `${label} · ${effort}` }));

/** Shown until the agents have answered, or if they do not. Read from the signed-in tools in December 2026. */
export const MODELS: Record<AgentName, Model[]> = {
  claude: [
    // These names follow the newest version, so the number is the one of that day.
    { name: "opus", label: "Opus 최신 (5.5)" },
    { name: "sonnet", label: "Sonnet 최신 (5.5)" },
    { name: "haiku", label: "Haiku 최신 (5.5)" },
    { name: "fable", label: "Fable 최신 (5.2)" },
    { name: "claude-fable-5-1", label: "Fable 5.1" },
    { name: "claude-fable-5", label: "Fable 5" },
    { name: "claude-opus-5", label: "Opus 5" },
    { name: "claude-opus-4-8", label: "Opus 4.8" },
    { name: "claude-opus-4-7", label: "Opus 4.7" },
    { name: "claude-opus-4-6", label: "Opus 4.6" },
    { name: "claude-sonnet-5", label: "Sonnet 5" },
    { name: "claude-haiku-4-5-20251001", label: "Haiku 4.5" },
  ],
  codex: named(
    "gpt-6.3-astra",
    "gpt-6.2-sol",
    "gpt-6.2-astra",
    "gpt-6.1-terra",
    "gpt-6.1-sol",
    "gpt-6-luna",
    "gpt-6-astra",
    "gpt-6-sol",
    "gpt-5.6-luna",
  ),
  agy: [
    ...withEfforts("gemini-4-neon", "Gemini 4 Neon", "low", "medium", "high", "xhigh"),
    ...withEfforts("gemini-4-carbon", "Gemini 4 Carbon", "low", "medium", "high"),
    ...withEfforts("gemini-4-hydrogen", "Gemini 4 Hydrogen", "low", "medium", "high", "xhigh"),
    ...withEfforts("gemini-helium", "Gemini Helium", "low", "medium", "high", "xhigh"),
    { name: "gemini-pro-orchestrator-neon", label: "Gemini Pro Orchestrator Neon" },
    { name: "gemini-pro-orchestrator", label: "Gemini Pro Orchestrator" },
    ...withEfforts("claude-opus-5-5", "Claude Opus 5.5", "low", "medium", "high"),
    ...withEfforts("claude-sonnet-5-5", "Claude Sonnet 5.5", "low", "medium", "high"),
  ],
};

export const EFFORTS: Record<AgentName, string[]> = {
  claude: ["low", "medium", "high", "xhigh", "max"],
  codex: ["low", "medium", "high", "xhigh"],
  agy: ["low", "medium", "high"],
};

/** Shown as a start. Nothing is used until the user saves it. */
export const SUGGESTED_LEVELS: Levels = {
  high: { agent: "claude", model: "opus", effort: "high" },
  med: { agent: "claude", model: "sonnet", effort: "medium" },
  easy: { agent: "claude", model: "haiku", effort: "" },
};

export const NO_LEVELS: Levels = { high: null, med: null, easy: null };

/** Keeps what the user chose and gives the other difficulties the suggested model. */
export function fillLevels(levels: Levels): Levels {
  return {
    ...levels,
    high: levels.high ?? SUGGESTED_LEVELS.high,
    med: levels.med ?? SUGGESTED_LEVELS.med,
    easy: levels.easy ?? SUGGESTED_LEVELS.easy,
  };
}

/** The core checks this again. Codex cannot be kept from writing, so it takes no reading work. */
export function agentsFor(space: string, mode: Mode | null): AgentName[] {
  if (space !== "personal") return ["claude"];
  return mode === "ask" ? ["claude", "agy"] : ["claude", "codex", "agy"];
}

export function newId(): string {
  return crypto.randomUUID().replaceAll("-", "").slice(0, 10);
}

/** Whether `to` may get the result of `from`: no loops, and not twice. */
export function canConnect(nodes: Linked[], from: string, to: string): boolean {
  const byId = new Map(nodes.map((node) => [node.id, node]));
  if (byId.get(to)?.after.includes(from)) return false;
  const open = [from];
  const seen = new Set<string>();
  while (open.length > 0) {
    const id = open.pop()!;
    if (id === to) return false;
    if (seen.has(id)) continue;
    seen.add(id);
    open.push(...(byId.get(id)?.after ?? []));
  }
  return true;
}

/** `anyway` leaves it to the caller to refuse a link that does not fit. */
export function connect<N extends Linked>(nodes: N[], from: string, to: string, anyway = false): N[] {
  if (!anyway && !canConnect(nodes, from, to)) return nodes;
  return nodes.map((node) => (node.id === to ? { ...node, after: [...node.after, from] } : node));
}

export function disconnect<N extends Linked>(nodes: N[], cut: { from: string; to: string }[]): N[] {
  return nodes.map((node) => ({
    ...node,
    after: node.after.filter((id) => !cut.some(({ from, to }) => from === id && to === node.id)),
  }));
}

export function removeNodes<N extends Linked>(nodes: N[], ids: string[]): N[] {
  return nodes
    .filter((node) => !ids.includes(node.id))
    .map((node) => ({ ...node, after: node.after.filter((id) => !ids.includes(id)) }));
}

/** Below the node it follows, to the right of what is already there. */
export function addNode(nodes: FlowNode[], after: FlowNode | undefined): FlowNode {
  const y = after ? after.y + ROW : 0;
  const beside = nodes.filter((node) => Math.abs(node.y - y) < ROW / 2).map((node) => node.x + COLUMN);
  return {
    id: newId(),
    name: `노드 ${nodes.length + 1}`,
    prompt: "",
    mode: "ask",
    worker: { by: "level", level: "med" },
    after: after ? [after.id] : [],
    check: "",
    x: Math.max(after?.x ?? 0, ...beside),
    y,
  };
}

const COLUMN = 210;
const ROW = 120;

const PHASES: Record<string, State> = {
  running: "running",
  verifying: "running",
  routing: "running",
  retry_pending: "running",
  waiting_input: "feedback",
  waiting_review: "feedback",
  succeeded: "done",
  skipped_by_condition: "done",
  failed: "failed",
  upstream_failed: "failed",
  rejected: "failed",
};

/**
 * A step that never started because the run was stopped is not waiting for anything any more. After a
 * rejection it is, because the user can still approve.
 */
export function phaseOf(step: Pick<RunStep, "status">, mission: Pick<Mission, "finished_at" | "status">): State {
  return PHASES[step.status] ?? (mission.finished_at === null || mission.status === "rejected" ? "waiting" : "failed");
}

export function countPhases(detail: RunDetail): [State, number][] {
  const phases = detail.steps.map((step) => phaseOf(step, detail.mission));
  return (STATES)
    .map((phase): [State, number] => [phase, phases.filter((other) => other === phase).length])
    .filter(([, count]) => count > 0);
}

/** Why a node that is not running does not, in the user's words. */
export function waitReason(step: RunStep, detail: RunDetail, node: FlowNode, names: Map<string, string>): string {
  if (step.status === "waiting_quota") return "사용량이 회복되면 시작합니다.";
  if (step.status === "upstream_failed") return "앞 노드가 멈춰서 실행하지 않았습니다.";
  if (phaseOf(step, detail.mission) !== "waiting") return "";
  if (detail.mission.held_at) return "일시정지했습니다. ‘계속’을 누르면 시작합니다. 그 전에 ‘편집’에서 할 일이나 모델을 고칠 수 있습니다.";
  if (detail.mission.status === "queued") return "먼저 맡긴 다른 작업이 끝나면 시작합니다.";
  if (detail.mission.status === "held") return "‘이어서 실행’을 누르면 시작합니다.";
  if (detail.mission.status === "waiting_review" || detail.mission.status === "rejected") return "승인한 뒤에 시작합니다. 그 전에 ‘편집’에서 할 일이나 모델을 고칠 수 있습니다.";
  const open = node.after.filter((id) => detail.steps.some((other) => other.step_id === id && other.status !== "succeeded"));
  if (open.length > 0) return `${open.map((id) => `‘${names.get(id) ?? id}’`).join(", ")}의 결과를 기다립니다.`;
  return "한 번에 한 노드씩 실행하므로 순서를 기다립니다.";
}

export function describeChoice(choice: Choice, agentNames: Record<string, string>): string {
  return [agentNames[choice.agent], choice.model, choice.effort].filter(Boolean).join(" · ");
}

/** Who does a node's work, for its card. */
export function describeWorker({ worker, bot }: FlowNode, levels: Levels, bots: Bot[], agentNames: Record<string, string>): string {
  if (worker.by === "bot") {
    const own = bots.find(({ id }) => id === worker.bot);
    if (!own) return "삭제된 봇";
    const choice = own.choice ?? levels[worker.level];
    return [own.name, choice && describeChoice(choice, agentNames)].filter(Boolean).join(" · ");
  }
  const choice = worker.by === "level" ? levels[worker.level] : worker;
  const level = worker.by === "level" && `난이도 ${LEVEL_NAMES[worker.level]}`;
  return [bot?.name, level, choice && describeChoice(choice, agentNames)].filter(Boolean).join(" · ");
}

/** Whether a person approves a node's result first: the node's own setting, or its bot's. */
export function needsReview({ worker, review }: FlowNode, bots: Bot[]): boolean {
  return Boolean(review || (worker.by === "bot" && bots.find(({ id }) => id === worker.bot)?.review));
}

type Draft = Omit<FlowNode, "id" | "after" | "check" | "worker"> & { level: Level; after: number[]; check?: string };

/** `after` holds positions in the list. */
function template(name: string, drafts: Draft[]): Workflow {
  const ids = drafts.map(newId);
  return {
    id: newId(),
    name,
    nodes: drafts.map(({ level, after, check = "", ...draft }, index) => ({
      ...draft,
      id: ids[index],
      check,
      worker: { by: "level", level },
      after: after.map((position) => ids[position]),
    })),
  };
}

export const TEMPLATES: { name: string; about: string; make(): Workflow }[] = [
  {
    name: "빈 워크플로우",
    about: "처음부터 직접 만듭니다",
    make: () => ({ id: newId(), name: "새 워크플로우", nodes: [] }),
  },
  {
    name: "리드와 작업자",
    about: "리드가 일을 나누고, 작업자가 모두 끝나면 확인합니다",
    make: () =>
      template("리드와 작업자", [
        {
          name: "리드: 나누기",
          mode: "ask",
          level: "high",
          after: [],
          x: COLUMN / 2,
          y: 0,
          prompt:
            "당신은 리드입니다. 전체 요청과 폴더를 살펴보고 일을 작업자 1과 작업자 2의 몫으로 나누세요. 두 몫은 서로 다른 파일을 다루게 하고, 몫마다 할 일, 건드릴 파일, 끝났다고 볼 기준을 적으세요. 직접 고치지는 마세요.",
        },
        ...[1, 2].map(
          (number): Draft => ({
            name: `작업자 ${number}`,
            mode: "change",
            level: "med",
            after: [0],
            x: (number - 1) * COLUMN,
            y: ROW,
            prompt: `당신은 작업자 ${number}입니다. 리드가 나눈 일에서 작업자 ${number}의 몫만 하세요. 다른 작업자의 파일은 건드리지 마세요. 끝나면 바꾼 것과 끝났다고 보는 근거를 짧게 보고하세요.`,
          }),
        ),
        {
          name: "리드: 확인",
          mode: "ask",
          level: "high",
          after: [0, 1, 2],
          x: COLUMN / 2,
          y: ROW * 2,
          prompt:
            "당신은 리드입니다. 작업자들의 보고를 그대로 믿지 말고 바뀐 파일을 직접 읽어, 나눌 때 정한 기준을 모두 채웠는지 확인하세요. 채운 것, 빠진 것, 다음에 할 일을 정리하세요.",
        },
      ]),
  },
  {
    name: "만들고 검토",
    about: "계획, 구현, 검토를 차례로 합니다",
    make: () =>
      template("만들고 검토", [
        { name: "계획", mode: "ask", level: "high", after: [], x: 0, y: 0, prompt: "전체 요청을 이루려면 무엇을 어떻게 바꿔야 하는지 코드를 읽고 계획을 세우세요. 바꿀 파일과 확인 방법을 적으세요." },
        { name: "구현", mode: "change", level: "med", after: [0], x: COLUMN / 2, y: ROW, prompt: "계획대로 구현하고, 할 수 있는 확인을 직접 해 보세요. 바꾼 것과 확인한 결과를 보고하세요." },
        { name: "검토", mode: "ask", level: "high", after: [0, 1], x: 0, y: ROW * 2, prompt: "바뀐 코드를 직접 읽고 계획과 맞는지, 버그나 빠진 경우가 없는지 검토하세요. 문제는 심각한 순서로 파일과 줄을 짚어 적으세요." },
      ]),
  },
  {
    name: "나눠서 조사",
    about: "두 갈래로 조사한 뒤 하나로 정리합니다",
    make: () =>
      template("나눠서 조사", [
        { name: "질문 나누기", mode: "ask", level: "med", after: [], x: COLUMN / 2, y: 0, prompt: "전체 요청에 답하려면 알아야 할 것을 겹치지 않는 두 갈래, A와 B로 나누고 갈래마다 확인할 질문을 적으세요." },
        ...["A", "B"].map(
          (branch, index): Draft => ({ name: `조사 ${branch}`, mode: "ask", level: "easy", after: [0], x: index * COLUMN, y: ROW, prompt: `갈래 ${branch}의 질문만 폴더의 파일을 읽고 조사하세요. 답마다 근거가 되는 파일을 적고, 확인하지 못한 것은 못 했다고 적으세요.` }),
        ),
        { name: "정리", mode: "ask", level: "high", after: [1, 2], x: COLUMN / 2, y: ROW * 2, prompt: "두 조사 결과를 맞춰 보고 전체 요청에 대한 답을 하나로 정리하세요. 서로 어긋나는 내용은 직접 확인하세요." },
      ]),
  },
];

/** Workflows joined as src-tauri/src/joined.rs keeps them. */
export interface Joined {
  id: string;
  name: string;
  items: Member[];
  /** Why it cannot run as it is. */
  problem?: string | null;
}

/** `id` is the workflow's. */
export type Member = Linked & Pick<FlowNode, "x" | "y">;

export interface JoinedRun {
  id: string;
  prompt: string;
  created_at: number;
  held: boolean;
  settled: boolean;
  items: StartedMember[];
}

export type StartedMember = Member & {
  name: string;
  run: string | null;
  error: { text: string; at: number } | null;
  status?: string;
};

/** Below everything that is there. */
export function addMember(items: Member[], id: string): Member[] {
  const y = Math.max(-ROW, ...items.map((item) => item.y)) + ROW;
  return [...items, { id, after: [], x: items.at(-1)?.x ?? 0, y }];
}

const MISSION_PHASES: Record<string, State> = {
  queued: "waiting",
  paused: "waiting",
  running: "running",
  waiting_input: "feedback",
  waiting_review: "feedback",
  held: "feedback",
  succeeded: "done",
};

export function joinedPhase({ run, error, status }: StartedMember): State {
  if (error) return "failed";
  if (!run || !status) return "waiting";
  return MISSION_PHASES[status] ?? "failed";
}

export function joinedStatus(run: JoinedRun): string {
  const phases = run.items.map(joinedPhase);
  if (phases.every((phase) => phase === "done")) return "완료";
  if (phases.includes("feedback")) return "피드백 대기";
  if (phases.includes("running")) return run.held ? "실행 · 끝나면 멈춥니다" : "실행";
  if (run.held) return "멈춤";
  return phases.includes("failed") ? "실패" : "대기";
}

/** Why a workflow stands where it is, in the user's words. */
export function joinedWaitReason(item: StartedMember, run: JoinedRun): string {
  const phase = joinedPhase(item);
  if (phase === "feedback") return "답하거나 승인하면 이어집니다.";
  if (phase === "failed") return item.error ? "" : "실행 화면에서 다시 이어 가면 다음 워크플로우도 이어집니다.";
  if (item.run || phase !== "waiting") return "";
  const open = run.items.filter((other) => item.after.includes(other.id) && joinedPhase(other) !== "done");
  if (open.length > 0) return `${open.map((other) => `‘${other.name}’`).join(", ")}의 결과가 확정되면 시작합니다.`;
  return run.held ? "‘계속’을 누르면 시작합니다." : "곧 시작합니다.";
}
