/** What src-tauri/src/history.rs answers, and what the screen works out from it. Times are Unix milliseconds. */

import type { PaneState } from "../layout.ts";
import type { State } from "../states.ts";

export interface Entry {
  id: string;
  /** Its key in the work list. */
  work: string;
  title: string;
  pass: number | null;
  state: State;
  detail: string;
  begun: number;
  ended: number | null;
}

export interface Named {
  id: string;
  name: string;
}

export interface Found {
  entries: Entry[];
  more: boolean;
  works: Named[];
  nodes: Named[];
}

export interface PastAttempt {
  id: string;
  agent: string;
  model: string | null;
  effort: string | null;
  status: string;
  failure: string | null;
  begun: number | null;
  ended: number | null;
  output: string;
  checks: { type: string; verdict: string; evidence: string | null }[];
}

export interface PastNode {
  id: string;
  name: string;
  prompt: string;
  after: string[];
  status: string;
  review: { verdict: "approve" | "revise" | "reject"; note: string } | null;
  begun: number | null;
  ended: number | null;
  attempts: PastAttempt[];
  questions: { id: string; asked: number; question: string; answered: number | null; answer: string | null }[];
}

export interface Past {
  entry: Entry;
  order: { instruction: string; brief: string; constraints: string[]; exclusions: string[]; folder: string | null } | null;
  run: { run: string; status: string; workflow: string | null; request: string; folder: string | null; nodes: PastNode[] } | null;
  report: {
    conclusion: string;
    artifact: { title: string; body: string };
    verification: { what: string; criterion: string; result: string }[];
    feedback: { question: string } | null;
    next: string;
    limits: string[];
  } | null;
  artifact: string | null;
  remark: { action: "approve" | "reject" | "revise" | "answer" | "retry"; comment: string; at: number } | null;
  applied: number | null;
}

export type Period = "all" | "today" | "week" | "month" | "own";

export const PERIODS: Record<Period, string> = {
  all: "전체 기간",
  today: "오늘",
  week: "최근 7일",
  month: "최근 30일",
  own: "직접 고르기",
};

/** Dates are as in a date field, such as `2026-12-23`, and both days count in full. */
export function spanOf(period: Period, from: string, to: string, now: Date): { since: number | null; until: number | null } {
  const midnight = (daysBefore: number) => new Date(now.getFullYear(), now.getMonth(), now.getDate() - daysBefore).getTime();
  if (period === "today") return { since: midnight(0), until: null };
  if (period === "week") return { since: midnight(6), until: null };
  if (period === "month") return { since: midnight(29), until: null };
  if (period === "all") return { since: null, until: null };
  const start = (date: string, plus: number) => {
    const [year, month, day] = date.split("-").map(Number);
    return new Date(year, month - 1, day + plus).getTime();
  };
  return { since: from ? start(from, 0) : null, until: to ? start(to, 1) - 1 : null };
}

const GROUPS: [string, string][] = [
  ["task:", "비서가 맡긴 일"],
  ["workflow:", "워크플로우"],
  ["mission:", "그 밖"],
];

/** For the choice of a work. `names` go before the recorded ones, and the jobs that count as one get a name. */
export function groupWorks(works: Named[], names: ReadonlyMap<string, string>): { name: string; works: Named[] }[] {
  return GROUPS.map(([kind, name]) => ({
    name,
    works: works
      .filter(({ id }) => id.startsWith(kind))
      .map((work) => ({ ...work, name: work.id === "mission:" ? "에이전트에게 맡긴 작업" : (names.get(work.id) ?? work.name) })),
  })).filter(({ works }) => works.length > 0);
}

export function nodeState(status: string): State {
  return status === "succeeded" || status === "skipped_by_condition" ? "done" : "failed";
}

/** Why a node has no result, if it never ran. */
export function notRun({ status, attempts }: PastNode): string {
  if (attempts.length > 0) return "";
  return status === "upstream_failed" ? "앞 노드가 멈춰서 실행하지 않았습니다." : "실행하기 전에 작업이 끝났습니다.";
}

/** The pane that shows the run itself. Null if nothing was started. */
export function placeOf({ run }: Past): PaneState | null {
  if (!run) return null;
  if (run.workflow === null) return { kind: "agents", params: { selected: run.run } };
  return { kind: "workflows", params: { workflow: run.workflow, view: "run", run: run.run } };
}
