import assert from "node:assert/strict";
import { test } from "node:test";
import type { Item } from "../src/inbox/items.ts";
import type { MissionSummary } from "../src/panes/agents-model.ts";
import type { Task } from "../src/secretary/model.ts";
import { failedRuns, filterWork, type Sources, workItems } from "../src/work/items.ts";

const mission = (id: string, workflow_id: string, status: string, created_at = 1): MissionSummary => ({
  id,
  title: id,
  workflow_id,
  status,
  end_reason: null,
  created_at,
  started_at: null,
  finished_at: null,
  cancel_requested_at: null,
  agents: [],
});
const item = (turn: Item["turn"], kind: string, params: Item["open"]["params"]): Item => ({
  id: JSON.stringify(params),
  turn,
  agent: "Claude Code",
  title: "",
  detail: null,
  since: null,
  open: { kind, params },
});
const none: Sources = { tasks: [], workflows: [], missions: [], terminals: [], agents: [], documents: [] };
const states = (sources: Partial<Sources>) =>
  workItems({ ...none, ...sources }).map(({ key, state }) => [key, state]);

test("a workflow has the state of its last run, and its runs are not listed again", () => {
  const missions = [mission("m1", "dw-f1", "failed", 1), mission("m2", "dw-f1", "succeeded", 2)];
  assert.deepEqual(states({ workflows: [{ id: "f1", name: "a" }, { id: "f2", name: "b" }], missions }), [
    ["workflow:f1", "done"],
    ["workflow:f2", null],
  ]);
});

test("a run with an open question waits for feedback, also while its other nodes go on", () => {
  const missions = [mission("m1", "deskweave-ask", "succeeded", 9), mission("m2", "deskweave-ask", "running")];
  assert.deepEqual(states({ missions, agents: [item("answer", "agents", { selected: "m2" })] }), [
    ["mission:m2", "feedback"],
    ["mission:m1", "done"],
  ]);
});

test("a workflow that a lead made is listed once, as the secretary's task", () => {
  const task = { id: "t1", title: "t", workflow: "f2", workflows: ["f1", "f2"], run: "m1", state: "running", updated: 1 } as Task;
  const missions = [mission("m1", "dw-f1", "running")];
  assert.deepEqual(states({ tasks: [task], workflows: [{ id: "f1", name: "a" }, { id: "f2", name: "b" }], missions }), [["task:t1", "running"]]);
});

test("terminals get the state of the agent in them", () => {
  const terminals = [
    { terminal: "w1:p1", program: null },
    { terminal: "w1:p2", program: "claude" },
  ];
  const items = workItems({ ...none, terminals, agents: [item("working", "terminal", { terminal: "w1:p2" })] });
  assert.deepEqual(items.map(({ title, state }) => [title, state]), [
    ["Claude Code", "running"],
    ["터미널 1", null],
  ]);
});

test("the list is narrowed by state and by text in either Unicode form", () => {
  const items = workItems({
    ...none,
    missions: [mission("오타", "deskweave-ask", "failed")],
    documents: [{ path: "보고/오타.md".normalize("NFD"), modified_ms: 1 }],
  });
  assert.equal(filterWork(items, "", " 오타 ").length, 2);
  assert.equal(filterWork(items, "failed", "").length, 1);
  assert.equal(filterWork(items, "done", "오타").length, 0);
});

test("a lead's reports are opened from its task and not listed again", () => {
  const task = { id: "t4a3070854b3925b1", title: "a", state: "done", updated: 1, workflow: "w", workflows: ["w"], run: null };
  const documents = ["결과 t4a3070 v1.md", "결과 t4a3070 v2 (2).md", "결과 tffffff v1.md", "메모.md"];
  const items = workItems({
    ...none,
    tasks: [task as Sources["tasks"][number]],
    documents: documents.map((path) => ({ path, modified_ms: 1 })),
  });
  assert.deepEqual(
    items.filter(({ kind }) => kind === "document").map(({ title }) => title),
    ["결과 tffffff v1.md", "메모.md"],
  );
});

test("only failed runs that were not looked at are pointed out", () => {
  const missions = [mission("m1", "dw-f1", "failed"), mission("m2", "dw-f1", "succeeded"), mission("m3", "x", "failed")];
  const items = [
    item("done", "workflows", { run: "m1" }),
    item("done", "workflows", { run: "m2" }),
    item("done", "agents", { selected: "m3" }),
  ];
  assert.deepEqual(failedRuns(items, new Set([items[2].id]), missions), [items[0]]);
});
