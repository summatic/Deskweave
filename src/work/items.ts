/** Makes the one list of work out of what each part of the app reports. No DOM here, for the tests. */

import type { Item } from "../inbox/items.ts";
import type { PaneState } from "../layout.ts";
import { hostOf } from "../machine/model.ts";
import { missionState, type MissionSummary } from "../panes/agents-model.ts";
import { withoutScheduleTag } from "../panes/schedules-model.ts";
import { taskOfFile } from "../results/model.ts";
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
  /** When the work itself began. A document begins again with every change. */
  begun: number | null;
  open: PaneState;
}

/** What the user changed about an item. `item` is its key. */
export interface Listed {
  item: string;
  name: string | null;
  /** When it was taken off the list, in Unix milliseconds. */
  hidden: number | null;
  /** What it was called then. */
  title: string;
}

export interface RunningTerminal {
  terminal: string;
  program: string | null;
}

export interface Sources {
  tasks: Task[];
  workflows: { id: string; name: string }[];
  missions: MissionSummary[];
  /** The other machine that the missions run on, if they do not run on this Mac. */
  place: string | null;
  terminals: RunningTerminal[];
  /** What the inbox knows about agents in terminals and about runs. */
  agents: Item[];
  documents: { path: string; modified_ms: number }[];
  listing: Listed[];
}

const DOCUMENTS = 10;
const TURN_STATES: Record<Item["turn"], State> = {
  answer: "feedback",
  working: "running",
  waiting: "waiting",
  done: "done",
  not_started: "failed",
};

export function terminalTitle(terminal: string): string {
  const host = hostOf(terminal);
  const number = terminal.split(":p")[1];
  return [host, "터미널", number].filter(Boolean).join(" ");
}

/** The run that an item of the inbox is about, or an empty text. */
const runOf = ({ open }: Item) => String(open.params.run ?? open.params.selected ?? "");

const newestFirst = (a: MissionSummary, b: MissionSummary) => b.created_at - a.created_at;
const lastChange = (mission: MissionSummary) => mission.finished_at ?? mission.started_at ?? mission.created_at;

export function workItems({ tasks, workflows, missions, place, terminals, agents, documents, listing }: Sources): WorkItem[] {
  const there = (detail: string) => (place ? `${detail} · ${place}` : detail);
  const listed = new Map(listing.map((entry) => [entry.item, entry]));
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
      detail: there("비서가 맡긴 일"),
      at: task.updated,
      begun: task.created,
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
          detail: last ? there("워크플로우") : "실행한 적 없음",
          at: last ? lastChange(last) : null,
          begun: last?.created_at ?? null,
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
        detail: there("맡긴 작업"),
        at: lastChange(mission),
        begun: mission.created_at,
        open: { kind: "agents", params: { selected: mission.id } },
      })),
    // Evoroute's runs behind these are not listed, because each of them is only a part.
    ...agents
      .filter(({ open, turn }) => open.kind === "golden" && turn !== "done")
      .map((item): WorkItem => ({
        key: `golden:${item.open.params.run}`,
        kind: "agent",
        title: item.title,
        state: TURN_STATES[item.turn],
        detail: "봇 평가",
        at: item.since,
        begun: item.since,
        open: item.open as PaneState,
      })),
    ...terminals.map(({ terminal, program }): WorkItem => {
      const agent = agents.find(({ open }) => open.kind === "terminal" && open.params.terminal === terminal);
      const name = terminalTitle(terminal);
      return {
        key: `terminal:${terminal}`,
        kind: "session",
        title: agent?.title || agent?.agent || program || name,
        state: agent ? TURN_STATES[agent.turn] : null,
        detail: agent || program ? name : hostOf(terminal) ? `${name} · 실행 중인 프로그램 없음` : "실행 중인 프로그램 없음",
        at: agent?.since ?? null,
        begun: null,
        open: { kind: "terminal", params: { terminal } },
      };
    }),
    ...documents
      // A lead's result is opened from its task.
      .filter(({ path }) => !taskOfFile(tasks, path))
      .filter(({ path, modified_ms }) => modified_ms > (listed.get(`document:${path}`)?.hidden ?? 0))
      .sort((a, b) => b.modified_ms - a.modified_ms)
      .slice(0, DOCUMENTS)
      .map(({ path, modified_ms }): WorkItem => ({
        key: `document:${path}`,
        kind: "document",
        title: path.normalize("NFC").split("/").at(-1)!,
        state: null,
        detail: "Artifacts",
        at: modified_ms,
        begun: modified_ms,
        open: { kind: "artifacts", params: { path } },
      })),
  ];
  const shown = items
    .filter((item) => !isHidden(item, listed.get(item.key)?.hidden ?? null))
    .map((item) => ({ ...item, title: listed.get(item.key)?.name ?? item.title }));
  return shown.sort((a, b) => rank(a) - rank(b) || (b.at ?? 0) - (a.at ?? 0));
}

/** Work that goes on or began again after the user took it off the list is shown, so that nothing runs unseen. */
function isHidden({ state, begun }: WorkItem, hidden: number | null): boolean {
  return hidden !== null && state !== "running" && state !== "feedback" && (begun ?? 0) <= hidden;
}

/** The param that says which item of the list a pane of this kind shows. */
const ITEM_PARAMS: Record<string, string> = { agents: "selected", golden: "run", artifacts: "path", terminal: "terminal", workflows: "workflow" };

export function itemOf({ kind, params }: PaneState, items: WorkItem[]): WorkItem | undefined {
  const shown = (params as Record<string, unknown>)[ITEM_PARAMS[kind]];
  if (!shown) return undefined;
  return items.find(({ open }) => open.kind === kind && (open.params as Record<string, unknown>)[ITEM_PARAMS[kind]] === shown);
}

/** The agents that are at work or wait for something. */
export const atWork = (items: WorkItem[]): WorkItem[] =>
  items.filter(({ state }) => state === "running" || state === "waiting" || state === "feedback");

/** A terminal is the user's own, and one that asks needs an answer first. */
export const canStop = ({ kind, state }: WorkItem): boolean => kind !== "session" && (state === "running" || state === "waiting");

/** What to ask before an item is deleted. Without an action it cannot be, for the reason in `text`. */
export function removal({ kind, state }: WorkItem): { text: string; action: string | null } {
  if (kind === "session") {
    return { text: "터미널을 끝냅니다. 안에서 실행 중인 프로그램도 함께 끝나고, 되돌릴 수 없습니다.", action: "터미널 끝내기" };
  }
  if (state === "feedback") {
    return { text: "내 답을 기다리는 작업입니다. 먼저 답하거나 반려한 뒤 삭제해 주세요.", action: null };
  }
  const back = "‘지난 기록’의 ‘삭제한 항목’에서 되돌릴 수 있습니다.";
  if (state === "running" || state === "waiting") {
    return { text: `아직 끝나지 않은 작업입니다. 멈춘 뒤 목록에서 지웁니다. 기록은 남고, ${back}`, action: "멈추고 삭제" };
  }
  if (kind === "document") return { text: `목록에서만 지웁니다. 파일은 그대로 있고, ${back}`, action: "삭제" };
  return { text: `목록에서만 지웁니다. 기록과 결과 파일은 남고, ${back}`, action: "삭제" };
}

/** The parts of the list from top to bottom: what needs the user, what goes on, and then what is only there to be opened. */
const GROUPS = ["내 답을 기다림", "진행 중", "터미널", "최근 일", "문서"];

function rank({ state, kind }: WorkItem): number {
  if (state === "feedback") return 0;
  if (state === "running" || state === "waiting") return 1;
  if (kind === "session") return 2;
  return kind === "document" ? 4 : 3;
}

/** Puts a list that is in order into its parts. Empty ones are left out. */
export const grouped = (items: WorkItem[]): { title: string; items: WorkItem[] }[] =>
  GROUPS.map((title, index) => ({ title, items: items.filter((item) => rank(item) === index) })).filter(
    ({ items }) => items.length > 0,
  );

const plain = (text: string) => text.normalize("NFC").toLowerCase();

export function filterWork(items: WorkItem[], state: State | "", search: string): WorkItem[] {
  const wanted = plain(search.trim());
  return items.filter(
    (item) => (!state || item.state === state) && plain(`${item.title} ${item.detail}`).includes(wanted),
  );
}

/** Whether news from the inbox is about the item's run. */
export const isAbout = (news: Item, { open }: WorkItem): boolean => {
  const { run, selected } = open.params as { run?: string; selected?: string };
  return runOf(news) !== "" && runOf(news) === (run ?? selected);
};

/** Work in the inbox that failed or could not start, for the list of what to look at now. */
export function failedRuns(items: Item[], seen: ReadonlySet<string>, missions: MissionSummary[]): Item[] {
  const failed = new Set(missions.filter(({ status }) => missionState(status) === "failed").map(({ id }) => id));
  return items.filter(
    (item) =>
      !seen.has(item.id) && (item.turn === "not_started" || (item.turn === "done" && failed.has(runOf(item)))),
  );
}
