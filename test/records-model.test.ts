import assert from "node:assert/strict";
import { test } from "node:test";
import { groupWorks, spanOf } from "../src/panes/records-model.ts";

const now = new Date(2026, 2, 3, 15, 30);
const local = (...parts: [number, number, number]) => new Date(...parts).getTime();

test("a period begins at midnight and counts today", () => {
  assert.deepEqual(spanOf("all", "", "", now), { since: null, until: null });
  assert.deepEqual(spanOf("today", "", "", now), { since: local(2026, 2, 3), until: null });
  assert.deepEqual(spanOf("week", "", "", now), { since: local(2026, 1, 25), until: null });
});

test("both chosen days count in full, and either can be left open", () => {
  assert.deepEqual(spanOf("own", "2026-03-01", "2026-03-01", now), { since: local(2026, 2, 1), until: local(2026, 2, 2) - 1 });
  assert.deepEqual(spanOf("own", "", "2026-02-28", now), { since: null, until: local(2026, 2, 1) - 1 });
});

test("works are offered by kind, and jobs as one", () => {
  const groups = groupWorks([{ id: "mission:", name: "" }, { id: "workflow:f1", name: "점검" }, { id: "workflow:f2", name: "옛 이름" }], new Map([["workflow:f2", "새 이름"]]));
  assert.deepEqual(
    groups.map(({ name, works }) => [name, works.map((work) => work.name)]),
    [["워크플로우", ["점검", "새 이름"]], ["그 밖", ["에이전트에게 맡긴 작업"]]],
  );
});
