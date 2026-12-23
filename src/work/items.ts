/** Makes the one list of work out of what each part of the app reports. No DOM here, for the tests. */

import type { Item } from "../inbox/items.ts";
import type { PaneState } from "../layout.ts";
import { missionState, type MissionSummary } from "../panes/agents-model.ts";
import { withoutScheduleTag } from "../panes/schedules-model.ts";
import type { Task } from "../secretary/model.ts";
import type { State } from "../states.ts";

export type WorkKind = "workflow" | "agent" | "session" | "document";

export interface WorkItem {
  key: string;
  kind: WorkKind;
  title: string;
  /** Null for what has no state, such as a document or a terminal without an agent. */
  state: State | null;
  detail: string;
  /** When it last changed, in Unix milliseconds. */
  at: number | null;
  open: PaneState;
}

export interface RunningTerminal {
  terminal: string;
  program: string | null;
}

export interface Sources {
  tasks: Task[];
  workflows: { id: string; name: string }[];
  missions: MissionSummary[];
  terminals: RunningTerminal[];
  /** What the inbox knows about agents in terminals and about runs. */
  agents: Item[];
  documents: { path: string; modified_ms: number }[];
}

const DOCUMENTS = 10;
/** How src-tauri/src/desk.rs names a lead's report. It is opened from its task, so it is not listed again. */
const SHORT_ID = 7;
const REPORT = / (t[0-9a-f]{6}) v\d+(?: \(\d+\))?\.md$/;
const TURN_STATES: Record<Item["turn"], State> = {
  answer: "feedback",
  working: "running",
  waiting: "waiting",
  done: "done",
};

export function terminalTitle(terminal: string): string {
  return `터미널 ${terminal.split(":p").at(-1)}`;
}

/** The run that an item of the inbox is about, or an empty text. */
const runOf = ({ open }: Item) => String(open.params.run ?? open.params.selected ?? "");

const newestFirst = (a: MissionSummary, b: MissionSummary) => b.created_at - a.created_at;
const lastChange = (mission: MissionSummary) => mission.finished_at ?? mission.started_at ?? mission.created_at;

export function isReportOf(tasks: Task[], path: string): boolean {
  const task = REPORT.exec(path)?.[1];
  return task !== undefined && tasks.some(({ id }) => id.slice(0, SHORT_ID) === task);
}

export function workItems({ tasks, workflows, missions, terminals, agents, documents }: Sources): WorkItem[] {
  const ofTask = new Set(tasks.flatMap((task) => task.workflows));
  const sorted = [...missions].sort(newestFirst);
  // While one node asks, others may go on, and Evoroute then calls the whole run running.
  const asking = new Set(agents.filter(({ turn }) => turn === "answer").map(runOf));
  const stateOf = ({ id, status }: MissionSummary) => (asking.has(id) ? "feedback" : missionState(status));
  const items = [
    ...tasks.map((task): WorkItem => ({
      key: `task:${task.id}`,
      kind: task.workflow ? "workflow" : "agent",
      title: task.title,
      state: task.state,
      detail: "비서가 맡긴 일",
      at: task.updated,
      open: {
        kind: "workflows",
        params: { workflow: task.workflow ?? "", ...(task.run && { view: "run", run: task.run }) },
      },
    })),
    ...workflows
      .filter(({ id }) => !ofTask.has(id))
      .map(({ id, name }): WorkItem => {
        const last = sorted.find((mission) => mission.workflow_id === `dw-${id}`);
        return {
          key: `workflow:${id}`,
          kind: "workflow",
          title: name,
          state: last ? stateOf(last) : null,
          detail: last ? "워크플로우" : "실행한 적 없음",
          at: last ? lastChange(last) : null,
          open: { kind: "workflows", params: { workflow: id, ...(last && { view: "run", run: last.id }) } },
        };
      }),
    ...sorted
      .filter((mission) => !mission.workflow_id.startsWith("dw-"))
      .map((mission): WorkItem => ({
        key: `mission:${mission.id}`,
        kind: "agent",
        title: withoutScheduleTag(mission.title || mission.id),
        state: stateOf(mission),
        detail: "맡긴 작업",
        at: lastChange(mission),
        open: { kind: "agents", params: { selected: mission.id } },
      })),
    ...terminals.map(({ terminal, program }): WorkItem => {
      const agent = agents.find(({ open }) => open.kind === "terminal" && open.params.terminal === terminal);
      const name = terminalTitle(terminal);
      return {
        key: `terminal:${terminal}`,
        kind: "session",
        title: agent?.title || agent?.agent || program || name,
        state: agent ? TURN_STATES[agent.turn] : null,
        detail: agent || program ? name : "실행 중인 프로그램 없음",
        at: agent?.since ?? null,
        open: { kind: "terminal", params: { terminal } },
      };
    }),
    ...documents
      .filter(({ path }) => !isReportOf(tasks, path))
      .sort((a, b) => b.modified_ms - a.modified_ms)
      .slice(0, DOCUMENTS)
      .map(({ path, modified_ms }): WorkItem => ({
        key: `document:${path}`,
        kind: "document",
        title: path.normalize("NFC").split("/").at(-1)!,
        state: null,
        detail: "Artifacts",
        at: modified_ms,
        open: { kind: "artifacts", params: { path } },
      })),
  ];
  return items.sort((a, b) => rank(a) - rank(b) || (b.at ?? 0) - (a.at ?? 0));
}

/** What needs the user, then what runs, then open terminals, then the rest. */
function rank({ state, kind }: WorkItem): number {
  if (state === "feedback") return 0;
  if (state === "running") return 1;
  return kind === "session" ? 2 : 3;
}

const plain = (text: string) => text.normalize("NFC").toLowerCase();

export function filterWork(items: WorkItem[], state: State | "", search: string): WorkItem[] {
  const wanted = plain(search.trim());
  return items.filter(
    (item) => (!state || item.state === state) && plain(`${item.title} ${item.detail}`).includes(wanted),
  );
}

/** Finished runs in the inbox that failed, for the list of what to look at now. */
export function failedRuns(items: Item[], seen: ReadonlySet<string>, missions: MissionSummary[]): Item[] {
  const failed = new Set(missions.filter(({ status }) => missionState(status) === "failed").map(({ id }) => id));
  return items.filter(
    (item) => item.turn === "done" && !seen.has(item.id) && failed.has(runOf(item)),
  );
}
