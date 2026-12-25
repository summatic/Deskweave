import assert from "node:assert/strict";
import test from "node:test";
import { defaultLayout, frontPanes, opened, panesOf, readLayout, toggled } from "../src/layout.ts";

const pane = (kind: string, params: object = {}) => ({ kind, params });
const terminal = (id: string) => pane("terminal", { terminal: id });
const saved = (...panes: object[]) => ({ panels: Object.fromEntries(panes.map((params, index) => [index, { params }])) });

test("the terminals of all old profiles become tabs of the work zone, which stays hidden", () => {
  const { work } = readLayout({
    active: "b",
    profiles: [
      { id: "a", panes: saved(terminal("p1"), pane("github"), pane("changes", { folder: "/x" })) },
      { id: "b", panes: saved(terminal("p1"), terminal("p2")) },
      { id: "c", panes: null },
    ],
  })!;
  assert.deepEqual(work.queue, [terminal("p1"), pane("changes", { folder: "/x" }), terminal("p2")]);
  assert.equal(work.open, false);
});

test("the terminal zone of version 2 joins the work zone, and documents are at the right", () => {
  const flow = pane("workflows", { workflow: "f1" });
  const { version, work, side } = readLayout({
    version: 2,
    work: { open: false, size: 300, panes: saved(flow, pane("artifacts", { path: "x.md" })), queue: [] },
    terminal: { open: true, size: 200, panes: saved(terminal("p1")), queue: [terminal("p2")] },
    side: { open: false, size: 320, folded: ["brain"] },
  })!;
  assert.deepEqual([version, work.open, work.size, work.queue], [3, true, 300, [flow, terminal("p1"), terminal("p2")]]);
  assert.deepEqual(side, { ...defaultLayout().side, open: false });
});

test("a saved layout comes back as it is, and anything unknown does not", () => {
  const layout = { ...defaultLayout(), side: { open: false, size: 500, panes: null, queue: [] } };
  assert.equal(readLayout(layout), layout);
  assert.deepEqual([null, "x", {}].map(readLayout), [null, null, null]);
});

test("a pane opens in its own zone, terminals with the rest of the work", () => {
  const layout = opened(opened(opened(defaultLayout(), "github"), "terminal"), "artifacts", { path: "x.md" });
  assert.deepEqual(panesOf(layout.work), [pane("github"), pane("terminal")]);
  assert.deepEqual(panesOf(layout.side).at(-1), pane("artifacts", { path: "x.md" }));
});

test("a zone without tabs is not shown empty", () => {
  const work = toggled(defaultLayout(), "work");
  assert.deepEqual([work.work.open, work.work.queue], [true, [pane("terminal")]]);
  const hidden = toggled(work, "work");
  assert.deepEqual([hidden.work.open, toggled(hidden, "work").work.queue.length], [false, 1]);
  const empty = { ...work, side: { ...work.side, open: false, queue: [] } };
  assert.deepEqual(toggled(empty, "side").side.queue, [pane("feedback")]);
});

test("the front tab of each group can be seen, and before the first drawing the pane that was asked for", () => {
  const leaf = (...views: string[]) => ({ type: "leaf", data: { id: views[0], views, activeView: views.at(-1) } });
  const panes = { ...saved(terminal("p1"), pane("github"), terminal("p2")), grid: { root: { type: "branch", data: [leaf("0", "1"), leaf("2")] } } };
  assert.deepEqual(frontPanes({ panes: panes as never, queue: [] }), [pane("github"), terminal("p2")]);
  assert.deepEqual(frontPanes({ panes: null, queue: [pane("github"), terminal("p1")] }), [terminal("p1")]);
});
