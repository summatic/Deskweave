import assert from "node:assert/strict";
import { test } from "node:test";
import { newBot } from "../src/bots/model.ts";
import {
  agreement,
  changeOf,
  describeGolden,
  type Evaluation,
  judgedCount,
  type Mark,
  newExample,
  settingsChanged,
  type Summary,
  tidyGolden,
  type Trial,
  verdictOf,
} from "../src/golden/model.ts";
import type { Item } from "../src/inbox/items.ts";
import { workItems } from "../src/work/items.ts";

const claude = { agent: "claude" as const, model: "sonnet", effort: "" };
const mark = (passed: boolean | null, own: boolean | null = null, by: Mark["by"] = "judge"): Mark => ({ by, what: "기준", passed, reason: "", own });
const trial = (id: string, marks: Mark[], state: Trial["state"] = "done"): Trial => ({
  example: { ...newExample(id), prompt: "일" },
  state,
  attempt: null,
  answer: "",
  changes: null,
  error: null,
  ms: null,
  marks,
});
const evaluation = (trials: Trial[], part: Partial<Evaluation> = {}): Evaluation => ({
  id: "g1",
  bot: newBot("b1"),
  choice: claude,
  judge: claude,
  folder: "/f",
  begun: 1,
  ended: 2,
  stopped: false,
  problem: null,
  trials,
  ...part,
});

test("an answer passes with all of its marks, and the user's word counts most", () => {
  assert.equal(verdictOf(trial("a", [mark(true), mark(true)])), "pass");
  assert.equal(verdictOf(trial("a", [mark(null), mark(false)])), "fail");
  assert.equal(verdictOf(trial("a", [mark(null), mark(true)])), "unsure");
  assert.equal(verdictOf(trial("a", [mark(false, true)])), "pass");
  assert.equal(verdictOf(trial("a", [mark(true)], "unjudged")), "unsure");
  assert.equal(verdictOf(trial("a", [], "failed")), "fail");
  assert.equal(verdictOf(trial("a", [], "skipped")), "none");
});

test("an example is compared only with itself", () => {
  const before = evaluation([
    trial("fixed", [mark(false)]),
    trial("broken", [mark(true)]),
    trial("same", [mark(true)]),
    trial("edited", [mark(true)]),
    trial("skipped", [], "skipped"),
  ]);
  const change = (next: Trial) => changeOf(next, before);
  assert.equal(change(trial("fixed", [mark(true)])), "fixed");
  assert.equal(change(trial("broken", [mark(false)])), "broken");
  assert.equal(change(trial("same", [mark(true)])), "same");
  assert.equal(change(trial("skipped", [mark(true)])), "unknown");
  assert.equal(change(trial("new", [mark(true)])), "new");
  const edited = trial("edited", [mark(false)]);
  assert.equal(change({ ...edited, example: { ...edited.example, expected: "다른 답" } }), "edited");
});

test("what changed in the bot between two evaluations is named", () => {
  const before = evaluation([]);
  assert.deepEqual(settingsChanged(before, evaluation([])), []);
  // Resting changes nothing about its answers.
  assert.deepEqual(settingsChanged(before, evaluation([], { bot: { ...newBot("b1"), paused: true } })), []);
  const after = evaluation([], { bot: { ...newBot("b1"), instructions: "짧게" }, choice: { ...claude, model: "opus" } });
  assert.deepEqual(settingsChanged(before, after), ["모델", "지시문"]);
});

test("the judge is measured only by the marks that the user looked at", () => {
  const seen = [mark(true, true), mark(false, true), mark(true), mark(true, true, "includes")];
  assert.deepEqual(agreement(evaluation([trial("a", seen)])), { same: 1, all: 2 });
});

test("only examples with something to judge cost a question", () => {
  const golden = {
    folder: " /f ",
    level: "med" as const,
    judge: claude,
    examples: [
      { ...newExample("a"), expected: "답" },
      { ...newExample("b"), criteria: ["", "기준 "] },
      { ...newExample("c"), criteria: [" "], includes: ["말"] },
    ],
  };
  assert.equal(judgedCount(golden), 2);
  const tidied = tidyGolden(golden);
  assert.equal(tidied.folder, "/f");
  assert.deepEqual(tidied.examples.map(({ criteria }) => criteria), [[], ["기준"], []]);
});

test("the last evaluation that was not stopped is shown", () => {
  const run = (part: Partial<Summary>): Summary => ({
    id: "g", choice: claude, begun: 1, ended: 2, stopped: false, problem: null, total: 4, passed: 3, failed: 1, over: 4, ...part,
  });
  assert.equal(describeGolden(0, []), "예제 없음");
  assert.equal(describeGolden(4, []), "예제 4개");
  assert.equal(describeGolden(4, [run({ ended: null }), run({ stopped: true, passed: 0 }), run({})]), "예제 4개 · 지난 평가 4개 중 3개 통과");
});

test("an evaluation is in the work list only while it goes on", () => {
  const item = (turn: Item["turn"]): Item => ({
    id: `run:golden:g1:${turn}`, turn, agent: "봇 평가", title: "봇", detail: null, since: 5, open: { kind: "golden", params: { bot: "b1", run: "g1" } },
  });
  const items = (turn: Item["turn"]) =>
    workItems({ tasks: [], workflows: [], missions: [], place: null, terminals: [], agents: [item(turn)], documents: [], listing: [] });
  assert.deepEqual(items("working").map(({ key, state }) => [key, state]), [["golden:g1", "running"]]);
  assert.deepEqual(items("done"), []);
});
