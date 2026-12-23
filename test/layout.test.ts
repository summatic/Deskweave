import assert from "node:assert/strict";
import { test } from "node:test";
import { defaultLayout, opened, panesOf, type PaneState, readLayout } from "../src/layout.ts";

const pane = (kind: string, params: object = {}): PaneState => ({ kind, params });
const terminal = (id: string) => pane("terminal", { terminal: id });

const profile = (id: string, ...panes: PaneState[]) => ({
  id,
  name: id,
  panes: { panels: Object.fromEntries(panes.map((params, index) => [index, { params }])) },
});

test("the terminals of all old profiles move to the terminal zone, which stays folded", () => {
  const old = {
    active: "b",
    profiles: [
      profile("a", terminal("p1"), pane("github"), pane("artifacts", { path: "x.md" })),
      profile("b", terminal("p1"), terminal("p2")),
      { id: "c", name: "c", panes: null },
    ],
  };
  const { work, terminal: terminals } = readLayout(old)!;
  assert.deepEqual(terminals.queue, [terminal("p1"), terminal("p2")]);
  assert.deepEqual(work.queue, [pane("artifacts", { path: "x.md" })]);
  assert.deepEqual([work.open, terminals.open], [false, false]);
});

test("a saved layout comes back as it is, and anything unknown does not", () => {
  const saved = { ...defaultLayout(), feedback: true };
  assert.equal(readLayout(saved), saved);
  assert.deepEqual([null, "x", {}].map(readLayout), [null, null, null]);
});

test("opening a pane opens its zone only", () => {
  const layout = opened(opened(defaultLayout(), "github"), "slack", { channel: "C1" });
  assert.deepEqual(panesOf(layout.work), [pane("github"), pane("slack", { channel: "C1" })]);
  assert.deepEqual([layout.work.open, layout.terminal.open], [true, false]);
  assert.equal(opened(layout, "terminal").terminal.open, true);
});
