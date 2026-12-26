import assert from "node:assert/strict";
import { test } from "node:test";
import type { Item } from "../src/inbox/items.ts";
import type { MissionSummary } from "../src/panes/agents-model.ts";
import type { Task } from "../src/secretary/model.ts";
import { atWork, canStop, failedRuns, filterWork, grouped, isAbout, itemOf, removal, type Sources, workItems } from "../src/work/items.ts";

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
const none: Sources = { tasks: [], workflows: [], missions: [], place: null, terminals: [], agents: [], documents: [], listing: [] };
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

test("the list is in parts, from what needs the user to documents", () => {
  const items = workItems({
    ...none,
    missions: [mission("m1", "x", "succeeded", 9), mission("m2", "x", "queued"), mission("m3", "x", "waiting_input"), mission("m4", "x", "running")],
    documents: [{ path: "a.md", modified_ms: 99 }],
  });
  const parts = grouped(items);
  assert.deepEqual(parts.map(({ title, items }) => [title, items.length]), [["내 답을 기다림", 1], ["진행 중", 2], ["최근 일", 1], ["문서", 1]]);
  assert.deepEqual(parts.flatMap(({ items }) => items), items);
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
  const schedule = item("not_started", "schedules", {});
  assert.deepEqual(failedRuns([schedule], new Set(), missions), [schedule]);
  assert.deepEqual(failedRuns([schedule], new Set([schedule.id]), missions), []);
});

const hidden = (item: string, at: number) => ({ item, name: null, hidden: at, title: "" });

test("an item goes by the user's own name, also in the search", () => {
  const items = workItems({
    ...none,
    missions: [mission("m1", "deskweave-ask", "succeeded")],
    listing: [{ item: "mission:m1", name: "내 이름", hidden: null, title: "" }],
  });
  assert.equal(items[0].title, "내 이름");
  assert.equal(filterWork(items, "", "이름").length, 1);
});

test("a hidden item stays away until it runs, asks or starts again", () => {
  const list = (status: string, created_at: number) =>
    states({ missions: [mission("m1", "dw-f1", status, created_at)], workflows: [{ id: "f1", name: "점검" }], listing: [hidden("workflow:f1", 5)] });
  assert.deepEqual(list("succeeded", 1), []);
  assert.deepEqual(list("queued", 1), []);
  assert.deepEqual(list("running", 1), [["workflow:f1", "running"]]);
  assert.deepEqual(list("waiting_input", 1), [["workflow:f1", "feedback"]]);
  assert.deepEqual(list("succeeded", 6), [["workflow:f1", "done"]]);
  assert.deepEqual(states({ workflows: [{ id: "f1", name: "점검" }], listing: [hidden("workflow:f1", 5)] }), []);
});

test("a hidden document makes room for an older one and comes back when it changes", () => {
  const documents = Array.from({ length: 11 }, (_, index) => ({ path: `${index}.md`, modified_ms: index + 1 }));
  const keys = (at: number) => states({ documents, listing: [hidden("document:10.md", at)] }).map(([key]) => key);
  assert.equal(keys(20).length, 10);
  assert.ok(keys(20).includes("document:0.md") && !keys(20).includes("document:10.md"));
  assert.ok(keys(5).includes("document:10.md"));
});

test("what waits for the user cannot be deleted, and running work is stopped first", () => {
  const ask = (status: string) => removal(workItems({ ...none, missions: [mission("m1", "deskweave-ask", status)] })[0]).action;
  assert.equal(ask("waiting_input"), null);
  assert.equal(ask("running"), "멈추고 삭제");
  assert.equal(ask("succeeded"), "삭제");
});

test("news is about an item only if it is of the same run", () => {
  const [work] = workItems({ ...none, missions: [mission("m1", "deskweave-ask", "failed")] });
  assert.ok(isAbout(item("done", "agents", { selected: "m1" }), work));
  assert.ok(!isAbout(item("done", "agents", { selected: "m2" }), work));
  assert.ok(!isAbout(item("done", "terminal", { terminal: "w1:p1" }), work));
});

test("a tab finds its item in the list, and one that shows nothing certain finds none", () => {
  const items = workItems({ ...none, workflows: [{ id: "f1", name: "a" }], terminals: [{ terminal: "w1:p1", program: "npm" }] });
  const find = (kind: string, params: object) => itemOf({ kind, params }, items)?.title;
  assert.equal(find("terminal", { terminal: "w1:p1" }), "npm");
  assert.equal(find("workflows", { workflow: "f1", view: "run" }), "a");
  assert.deepEqual([find("terminal", {}), find("workflows", { workflow: "" }), find("github", {})], [undefined, undefined, undefined]);
});

test("a terminal and work that asks are listed as at work, but only the rest can be stopped", () => {
  const missions = [mission("m1", "deskweave-ask", "running"), mission("m2", "deskweave-ask", "waiting_input"), mission("m3", "deskweave-ask", "succeeded")];
  const terminals = [{ terminal: "w1:p1", program: "claude" }];
  const items = atWork(workItems({ ...none, missions, terminals, agents: [item("working", "terminal", { terminal: "w1:p1" })] }));
  assert.deepEqual(items.map(({ key }) => key).sort(), ["mission:m1", "mission:m2", "terminal:w1:p1"]);
  assert.deepEqual(items.filter(canStop).map(({ key }) => key), ["mission:m1"]);
});
