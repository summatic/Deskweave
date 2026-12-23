import assert from "node:assert/strict";
import { test } from "node:test";
import { type Layout, profileShowing, withoutProfile } from "../src/layout.ts";

const layout = (active: string, ...ids: string[]): Layout => ({
  active,
  profiles: ids.map((id) => ({ id, name: id, panes: null })),
});

test("removing the active profile shows the one that takes its place", () => {
  assert.deepEqual(withoutProfile(layout("b", "a", "b", "c"), "b"), layout("c", "a", "c"));
  assert.deepEqual(withoutProfile(layout("c", "a", "b", "c"), "c"), layout("b", "a", "b"));
});

test("removing another profile keeps the active one", () => {
  assert.deepEqual(withoutProfile(layout("b", "a", "b"), "a"), layout("b", "b"));
});

test("the last profile stays", () => {
  assert.deepEqual(withoutProfile(layout("a", "a"), "a"), layout("a", "a"));
});

test("a pane is found in the active profile first, then in the others", () => {
  const profile = (id: string, ...terminals: string[]) => ({
    id,
    name: id,
    panes: {
      panels: Object.fromEntries(
        terminals.map((terminal) => [terminal, { params: { kind: "terminal", params: { terminal } } }]),
      ),
    } as never,
  });
  const saved = { active: "b", profiles: [profile("a", "p1", "p2"), profile("b", "p2")] };
  const find = (terminal: string) => profileShowing(saved, "terminal", { terminal })?.id;
  assert.deepEqual([find("p1"), find("p2"), find("p3")], ["a", "b", undefined]);
  assert.equal(profileShowing(saved, "github", {}), undefined);
});
