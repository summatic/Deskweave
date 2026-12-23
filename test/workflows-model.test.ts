import assert from "node:assert/strict";
import { test } from "node:test";
import {
  addNode,
  canConnect,
  connect,
  countPhases,
  fillLevels,
  type FlowNode,
  NO_LEVELS,
  removeNodes,
  type RunDetail,
  SUGGESTED_LEVELS,
  TEMPLATES,
  waitReason,
} from "../src/workflows/model.ts";

const node = (id: string, after: string[] = []): FlowNode => ({
  id,
  name: id,
  prompt: "일",
  mode: "ask",
  worker: { by: "level", level: "med" },
  after,
  check: "",
  x: 0,
  y: 0,
});

const step = (step_id: string, status: string) => ({ step_id, status, output_summary: null, workspace: null, started_at: null, finished_at: null, attempts: [] });

const run = (status: string, finished_at: number | null, steps: RunDetail["steps"]) =>
  ({ mission: { status, finished_at }, steps }) as unknown as RunDetail;

test("filling in the suggested models keeps what the user chose", () => {
  const high = { agent: "codex" as const, model: "gpt-6.2-sol", effort: "" };
  assert.deepEqual(fillLevels({ ...NO_LEVELS, high }), { ...SUGGESTED_LEVELS, high });
});

test("a connection cannot make a loop or be drawn twice", () => {
  const nodes = [node("a"), node("b", ["a"]), node("c", ["b"])];
  assert.equal(canConnect(nodes, "c", "a"), false);
  assert.equal(canConnect(nodes, "a", "a"), false);
  assert.equal(canConnect(nodes, "a", "b"), false);
  assert.deepEqual(connect(nodes, "a", "c")[2].after, ["b", "a"]);
  assert.equal(connect(nodes, "c", "a"), nodes);
});

test("removing a node also removes its connections", () => {
  assert.deepEqual(removeNodes([node("a"), node("b", ["a"]), node("c", ["a", "b"])], ["a"]).map((left) => left.after), [[], ["b"]]);
});

test("a new node follows the chosen one and does not cover another", () => {
  const first = node("a");
  const second = addNode([first], first);
  const third = addNode([first, second], first);
  assert.deepEqual(second.after, ["a"]);
  assert.ok(second.y > first.y);
  assert.equal(third.y, second.y);
  assert.ok(third.x > second.x);
});

test("templates connect to earlier nodes only", () => {
  for (const { name, make } of TEMPLATES) {
    const seen = new Set<string>();
    for (const made of make().nodes) {
      assert.ok(made.after.every((id) => seen.has(id)), name);
      assert.ok(made.prompt !== "", name);
      seen.add(made.id);
    }
  }
});

test("a run is summed up, and a waiting node says what it waits for", () => {
  const nodes = [node("a"), node("b", ["a"])];
  const names = new Map([["a", "계획"]]);
  const running = run("running", null, [step("a", "running"), step("b", "pending")]);
  assert.deepEqual(countPhases(running), [["waiting", 1], ["running", 1]]);
  assert.equal(waitReason(running.steps[1], running, nodes[1], names), "‘계획’의 결과를 기다립니다.");
  assert.equal(waitReason(running.steps[0], running, nodes[0], names), "");
  const asking = run("waiting_input", null, [step("a", "waiting_input"), step("b", "pending")]);
  assert.deepEqual(countPhases(asking), [["waiting", 1], ["feedback", 1]]);
  // A node that never started is not waiting any more after a cancel.
  assert.deepEqual(countPhases(run("canceled", 1, [step("a", "pending")])), [["failed", 1]]);
});
