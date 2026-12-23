import assert from "node:assert/strict";
import { test } from "node:test";
import { type Layout, withoutProfile } from "../src/layout.ts";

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
