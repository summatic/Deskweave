import assert from "node:assert/strict";
import { test } from "node:test";
import { elapsed, type Item, questionsOf, seenAfter, withoutTasks } from "../src/inbox/items.ts";

const item = (id: string, turn: Item["turn"], since: number | null = 1): Item => ({
  id,
  turn,
  agent: "Claude Code",
  title: "",
  detail: null,
  since,
  open: { kind: "terminal", params: { terminal: `w1:${id}` } },
});

test("the question that waits longest comes first", () => {
  const items = [item("a", "working"), item("b", "answer", 9), item("c", "done"), item("d", "answer", null), item("e", "answer", 5)];
  assert.equal(questionsOf(items).map(({ id }) => id).join(""), "deb");
});

test("finished work counts as seen once shown, a question does not", () => {
  const items = [item("a", "done"), item("b", "answer")];
  const seen = seenAfter(new Set(), { items, errors: [] }, ["w1:a", "w1:b"]);
  assert.deepEqual([...seen], ["a"]);
});

test("seen work is forgotten when it is gone, but not when the list could not be read", () => {
  const seen = new Set(["a"]);
  assert.equal(seenAfter(seen, { items: [], errors: [] }, []).size, 0);
  assert.equal(seenAfter(seen, { items: [], errors: ["x"] }, []).size, 1);
});

test("a run counts as seen while it is shown, and stays seen while Evoroute is stopped", () => {
  const run = { ...item("run:m1:Done", "done"), open: { kind: "workflows", params: { workflow: "f1", view: "run", run: "m1" } } };
  const seen = seenAfter(new Set(), { items: [run], errors: [] }, ["m1"]);
  assert.equal(seen.size, 1);
  assert.equal(seenAfter(seen, { items: [], errors: [] }, []).size, 1);
});

test("a schedule that could not start counts as seen once the list of schedules is shown", () => {
  const missed = { ...item("run:schedule:r1", "not_started"), open: { kind: "schedules", params: {} } };
  assert.equal(seenAfter(new Set(), { items: [missed], errors: [] }, ["m1"]).size, 0);
  assert.equal(seenAfter(new Set(), { items: [missed], errors: [] }, ["schedules"]).size, 1);
});

test("waiting time is short and unknown when it began before the app", () => {
  const minutes = (count: number) => elapsed(0, count * 60_000);
  assert.deepEqual([minutes(0), minutes(5), minutes(61), minutes(1500)], ["방금", "5분", "1시간", "1일"]);
  assert.equal(elapsed(null, 5), "");
});

test("the page leaves out tasks, which it lists from the chat", () => {
  const task = { ...item("task:t1:1", "answer"), open: { kind: "task", params: { task: "t1" } } };
  const shown = withoutTasks({ items: [task, item("a", "answer")], errors: ["x"] });
  assert.deepEqual([shown.items.map(({ id }) => id), shown.errors], [["a"], ["x"]]);
});
