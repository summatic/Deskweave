import assert from "node:assert/strict";
import { test } from "node:test";
import { changedClone, describeLog, duration, fetchCommand, type MissionDetail, missionStatus } from "../src/panes/agents-model.ts";

const mission = {
  id: "m_20261223_0001",
  title: "t",
  workflow_id: "deskweave-change",
  status: "succeeded",
  end_reason: null,
  created_at: 0,
  started_at: 0,
  finished_at: 1,
  cancel_requested_at: null,
  inputs: {},
};

test("the log shows what an agent said and ran, and drops the cut-off first line", () => {
  const events = [
    { type: "system", subtype: "init" },
    { type: "assistant", message: { content: [{ type: "text", text: "살펴보겠습니다" }, { type: "tool_use", name: "Bash", input: { command: "ls" } }] } },
    { type: "item.completed", item: { type: "command_execution", command: "npm test" } },
    { type: "item.completed", item: { type: "file_change", changes: [{ path: "a.ts" }] } },
    { type: "turn.completed" },
  ];
  const text = ['{"type":"assis', ...events.map((event) => JSON.stringify(event)), "(node:1) ExperimentalWarning: SQLite is", "plain warning", '{"event":"other"}'].join("\r\n");
  assert.equal(describeLog(text), '살펴보겠습니다\n▸ Bash ls\n▸ npm test\n▸ 수정: a.ts\nplain warning\n{"event":"other"}');
});

test("durations", () => {
  assert.equal(duration(null, null, 0), "");
  assert.equal(duration(0, null, 59_000), "59초");
  assert.equal(duration(0, 61_000, 0), "1분 1초");
  assert.equal(duration(0, 3_660_000, 0), "1시간 1분");
});

test("a requested cancel shows until the job has ended", () => {
  const canceling = { ...mission, status: "running", finished_at: null, cancel_requested_at: 1 };
  assert.equal(missionStatus(canceling), "실행 · 취소하는 중");
  assert.equal(missionStatus({ ...canceling, status: "canceled", finished_at: 2 }), "실패 · 취소함");
});

test("the fetch command is offered for finished changes only, with the folder quoted", () => {
  const detail: MissionDetail = { mission, steps: [{ step_id: "change", workspace: "/a b/it's", attempts: [] }] };
  assert.equal(fetchCommand(detail), "git fetch '/a b/it'\\''s' evo/m_20261223_0001 && git diff HEAD...FETCH_HEAD");
  assert.equal(fetchCommand({ ...detail, mission: { ...mission, status: "failed" } }), null);
  assert.equal(fetchCommand({ ...detail, mission: { ...mission, workflow_id: "deskweave-ask" } }), null);
});

test("only jobs that change files have a folder of changes, also while they run", () => {
  const steps = [{ step_id: "change", workspace: "/clone", attempts: [] }];
  assert.equal(changedClone({ mission: { ...mission, status: "running" }, steps }), "/clone");
  assert.equal(changedClone({ mission, steps: [{ ...steps[0], workspace: null }] }), null);
  assert.equal(changedClone({ mission: { ...mission, workflow_id: "deskweave-ask" }, steps }), null);
});
