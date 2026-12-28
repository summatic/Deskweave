import assert from "node:assert/strict";
import test from "node:test";
import { defaultLayout, fillingZone, frontPanes, opened, panesOf, queued, readLayout, toggled, zoneFor } from "../src/layout.ts";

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
  const { work } = defaultLayout();
  const side = { open: false, size: 500, panes: null, queue: [] };
  const main = { open: true, size: 0, panes: saved(pane("chat"), terminal("p1")), queue: [] };
  const layout = { version: 3, main, work: { ...work, place: "left", width: 600 }, side };
  assert.deepEqual(readLayout(layout), layout);
  assert.deepEqual([null, "x", {}].map(readLayout), [null, null, null]);
});

test("a pane opens in its own zone, terminals with the rest of the work", () => {
  const layout = opened(opened(opened(defaultLayout(), "github"), "terminal"), "artifacts", { path: "x.md" });
  assert.deepEqual(panesOf(layout.work), [pane("github"), pane("terminal")]);
  assert.deepEqual(panesOf(layout.side).at(-1), pane("artifacts", { path: "x.md" }));
});

test("a layout from before the work zone could be moved keeps its tabs and sizes, and the zone lies below", () => {
  const work = { open: true, size: 300, panes: saved(terminal("p1")), queue: [] };
  const side = { open: true, size: 500, panes: null, queue: [pane("brain")] };
  const layout = readLayout({ version: 3, work, side })!;
  const { main, work: { width } } = defaultLayout();
  assert.deepEqual(layout, { version: 3, main, work: { ...work, place: "bottom", width }, side });
});

test("the conversation has a tab in every layout, and stays where the user put it", () => {
  const layout = defaultLayout();
  assert.deepEqual(panesOf(readLayout({ version: 1, profiles: [] })!.main), [pane("chat")]);
  const lost = { ...layout, main: { ...layout.main, open: false, queue: [] } };
  assert.deepEqual([readLayout(lost)!.main.open, panesOf(readLayout(lost)!.main)], [true, [pane("chat")]]);
  const moved = { ...lost, side: { ...layout.side, queue: [pane("chat")] } };
  assert.deepEqual(readLayout(moved), moved);
  assert.deepEqual([zoneFor(layout, pane("chat")), zoneFor(moved, pane("chat"))], ["main", "side"]);
});

test("without a centre, the next open zone takes its room", () => {
  const layout = defaultLayout();
  const { work, side } = layout;
  const main = { ...layout.main, open: false, queue: [] };
  assert.equal(fillingZone(layout), "main");
  assert.equal(fillingZone({ ...layout, main, work: { ...work, open: true } }), "work");
  assert.equal(fillingZone({ ...layout, main }), "side");
  assert.equal(fillingZone({ ...layout, main, side: { ...side, open: false } }), undefined);
});

test("a tab that was moved is found where it is, and a new one opens in the usual zone", () => {
  const { main, work, side } = defaultLayout();
  const moved = {
    main,
    version: 3 as const,
    work: { ...work, queue: [pane("artifacts", { path: "x.md" })] },
    side: { ...side, queue: [pane("feedback"), terminal("p1")] },
  };
  assert.equal(zoneFor(moved, terminal("p1"), "terminal"), "side");
  assert.deepEqual([terminal("p2"), pane("terminal")].map((wanted) => zoneFor(moved, wanted, "terminal")), ["work", "work"]);
  assert.equal(zoneFor(moved, pane("artifacts")), "work");
  assert.equal(zoneFor(moved, pane("brain")), "side");
  const both = queued(moved, "side", pane("artifacts"));
  assert.equal(zoneFor(both, pane("artifacts")), "side");
});

test("the side zone opens with a document that is not in the work zone already", () => {
  const { main, work, side } = defaultLayout();
  const layout = { version: 3 as const, main, work: { ...work, queue: [pane("feedback")] }, side: { ...side, open: false, queue: [] } };
  assert.deepEqual(toggled(layout, "side").side.queue, [pane("artifacts")]);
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
