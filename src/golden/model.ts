/** Golden sets and evaluations as src-tauri/src/golden.rs keeps them. No DOM here, for the tests. */

import type { Bot } from "../bots/model.ts";
import { AGENT_NAMES, failureName } from "../panes/agents-model.ts";
import type { State } from "../states.ts";
import type { AgentName, Choice, Level } from "../workflows/model.ts";

export interface Example {
  id: string;
  prompt: string;
  expected: string;
  criteria: string[];
  includes: string[];
  excludes: string[];
  /** Only for a bot that changes files. */
  check: string;
}

export interface Golden {
  folder: string;
  /** For a bot without a model of its own. */
  level: Level;
  judge: Choice;
  examples: Example[];
}

export interface Mark {
  by: "includes" | "excludes" | "command" | "expected" | "judge";
  what: string;
  /** Null if the judge could not tell. */
  passed: boolean | null;
  reason: string;
  /** The user's own word. */
  own: boolean | null;
}

export interface Trial {
  example: Example;
  state: "waiting" | "running" | "judging" | "done" | "failed" | "skipped" | "unjudged";
  attempt: string | null;
  answer: string;
  changes: string | null;
  error: string | null;
  ms: number | null;
  marks: Mark[];
}

export interface Evaluation {
  id: string;
  bot: Bot;
  choice: Choice;
  judge: Choice;
  folder: string;
  begun: number;
  ended: number | null;
  stopped: boolean;
  problem: string | null;
  trials: Trial[];
}

export interface Summary {
  id: string;
  choice: Choice;
  begun: number;
  ended: number | null;
  stopped: boolean;
  problem: string | null;
  total: number;
  passed: number;
  failed: number;
  over: number;
}

export const newExample = (id: string): Example => ({ id, prompt: "", expected: "", criteria: [], includes: [], excludes: [], check: "" });

/** The only agents that can be held to a format. The work window has no account for Codex. */
export const judgesFor = (space: string): AgentName[] => (space === "personal" ? ["claude", "codex"] : ["claude"]);

/** Without the empty lines that are there while the user types. */
export function tidyGolden(golden: Golden): Golden {
  const lines = (list: string[]) => list.map((line) => line.trim()).filter(Boolean);
  const examples = golden.examples.map((example) => ({
    ...example,
    criteria: lines(example.criteria),
    includes: lines(example.includes),
    excludes: lines(example.excludes),
  }));
  return { ...golden, folder: golden.folder.trim(), examples };
}

/** How many of the examples cost a question to the judge. */
export const judgedCount = ({ examples }: Golden): number =>
  examples.filter(({ expected, criteria }) => expected.trim() !== "" || criteria.some((line) => line.trim() !== "")).length;

/** What an example is marked by, in a few words. */
export function describeExample(example: Example): string {
  const { expected, criteria, includes, excludes, check } = example;
  const texts = includes.length + excludes.length;
  return (
    [
      expected.trim() !== "" && "기대 답",
      criteria.length > 0 && `심사 기준 ${criteria.length}개`,
      texts > 0 && `들어갈 말과 없어야 할 말 ${texts}개`,
      check.trim() !== "" && "확인 명령",
    ]
      .filter(Boolean)
      .join(", ") || "채점할 기준 없음"
  );
}

export const score = ({ passed, total }: Pick<Summary, "passed" | "total">): string => `${total}개 중 ${passed}개 통과`;

export function describeGolden(examples: number, runs: Summary[]): string {
  if (examples === 0) return "예제 없음";
  const last = runs.find(({ ended, stopped }) => ended !== null && !stopped);
  return [`예제 ${examples}개`, last && `지난 평가 ${score(last)}`].filter(Boolean).join(" · ");
}

export const modelName = ({ agent, model, effort }: Choice): string => [model || AGENT_NAMES[agent], effort].filter(Boolean).join(" ");

export type Verdict = "pass" | "fail" | "unsure" | "open" | "none";

/** An answer passes with all of its marks. Unsure needs the user. */
export function verdictOf({ state, marks }: Trial): Verdict {
  if (state === "waiting" || state === "running" || state === "judging") return "open";
  if (state === "skipped") return "none";
  if (state === "failed") return "fail";
  const each = marks.map(({ own, passed }) => own ?? passed);
  if (each.includes(false)) return "fail";
  return state === "unjudged" || each.includes(null) ? "unsure" : "pass";
}

const VERDICT_STATES: Record<Verdict, State> = { pass: "done", fail: "failed", unsure: "feedback", open: "running", none: "waiting" };

export function stateOf(trial: Trial): State {
  return trial.state === "waiting" ? "waiting" : VERDICT_STATES[verdictOf(trial)];
}

export function verdictName(trial: Trial): string {
  if (trial.state === "waiting") return "대기";
  if (trial.state === "running") return "봇이 푸는 중";
  if (trial.state === "judging") return "심사 중";
  if (trial.state === "skipped") return "실행 못 함";
  if (trial.state === "unjudged") return "심사 못 함";
  if (trial.state === "failed") return "답하지 못함";
  return { pass: "통과", fail: "실패", unsure: "확인 필요", open: "", none: "" }[verdictOf(trial)];
}

export const errorOf = ({ error }: Trial): string => (error ? failureName(error) : "");

/** What became of an example since an earlier evaluation. */
export type Change = "broken" | "fixed" | "same" | "edited" | "new" | "unknown";

const sameExample = (a: Example, b: Example) => JSON.stringify(a) === JSON.stringify(b);

export function changeOf(trial: Trial, base: Evaluation): Change {
  const before = base.trials.find(({ example }) => example.id === trial.example.id);
  if (!before) return "new";
  if (!sameExample(before.example, trial.example)) return "edited";
  const [was, is] = [verdictOf(before), verdictOf(trial)];
  if (![was, is].every((verdict) => verdict === "pass" || verdict === "fail")) return "unknown";
  if (was === is) return "same";
  return is === "pass" ? "fixed" : "broken";
}

export const CHANGE_NAMES: Record<Change, string> = {
  broken: "새로 실패",
  fixed: "새로 통과",
  same: "",
  edited: "예제를 고침",
  new: "새 예제",
  unknown: "",
};

/** The settings that differ between two evaluations. What the documents and the memory said is not kept. */
export function settingsChanged(before: Evaluation, after: Evaluation): string[] {
  const parts: [string, (evaluation: Evaluation) => unknown][] = [
    ["모델", ({ choice }) => choice],
    ["지시문", ({ bot }) => bot.instructions],
    ["권한", ({ bot }) => bot.mode],
    ["가드레일", ({ bot }) => [bot.limits, bot.max_minutes]],
    ["훅", ({ bot }) => bot.hooks],
    ["참고 문서와 기억", ({ bot }) => [bot.knows?.documents ?? [], bot.knows?.remembers ?? false]],
    ["스킬", ({ bot }) => bot.knows?.skills ?? []],
    ["MCP", ({ bot }) => bot.mcp ?? []],
    ["작업 폴더", ({ folder }) => folder],
  ];
  return parts.filter(([, read]) => JSON.stringify(read(before)) !== JSON.stringify(read(after))).map(([name]) => name);
}

export const sameJudge = (a: Evaluation, b: Evaluation): boolean => JSON.stringify(a.judge) === JSON.stringify(b.judge);

export const isJudged = ({ by }: Mark): boolean => by === "judge" || by === "expected";

/** How often the user agreed with the judge, over the marks that the user looked at. */
export function agreement({ trials }: Evaluation): { same: number; all: number } {
  const seen = trials.flatMap(({ marks }) => marks).filter((mark) => isJudged(mark) && mark.own !== null);
  return { same: seen.filter(({ own, passed }) => own === passed).length, all: seen.length };
}
