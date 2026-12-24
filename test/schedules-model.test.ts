import assert from "node:assert/strict";
import { test } from "node:test";
import { describeNext, describeSchedules, describeTiming, type Draft, draftOf, newDraft, type ScheduleRow, timingOf, withoutScheduleTag } from "../src/panes/schedules-model.ts";

const draft: Draft = { ...newDraft("/p", new Date(2026, 11, 31)), prompt: "정리" };

function rowOf(from: Draft): ScheduleRow {
  const timing = timingOf(from)!;
  return {
    id: "user_1",
    name: from.name,
    enabled: from.enabled,
    cron: null,
    run_at: null,
    ...timing,
    next_run_at: null,
    definition: { name: from.name, workflow: from.workflow, inputs: { folder: from.folder, prompt: from.prompt }, agents: ["claude", "agy"], ...timing },
    recent_runs: [],
  };
}

test("a schedule opens in the form as it was saved", () => {
  const cases: [Partial<Draft>, string][] = [
    [{ repeat: "daily", time: "00:05" }, "매일 00:05"],
    [{ repeat: "weekdays" }, "평일 09:00"],
    [{ repeat: "weekly", days: [5, 0, 1] }, "매주 월·금·일 09:00"],
    [{ repeat: "once", date: "2027-01-01", time: "23:30" }, "한 번"],
  ];
  for (const [change, text] of cases) {
    const from = { ...draft, ...change };
    const row = rowOf(from);
    assert.equal(describeTiming(row), text);
    assert.deepEqual(timingOf(draftOf(row)!), timingOf(from));
    assert.equal(draftOf(row)!.agent, "auto");
  }
  assert.equal(draft.date, "2027-01-01");
});

test("times that cannot run are refused, and unknown ones are shown as they are", () => {
  assert.equal(timingOf({ ...draft, repeat: "weekly", days: [] }), null);
  assert.equal(timingOf({ ...draft, time: "" }), null);
  assert.equal(timingOf({ ...draft, repeat: "once", date: "" }), null);
  const other = { ...rowOf(draft), cron: "*/10 * * * *" };
  assert.equal(describeTiming(other), "*/10 * * * *");
  assert.equal(draftOf(other), null);
});

test("the next run", () => {
  const row = rowOf(draft);
  assert.equal(describeNext({ ...row, next_run_at: new Date(2026, 11, 24, 9).getTime() }), "다음 실행 12월 24일(목) 09:00");
  assert.equal(describeNext({ ...row, enabled: false }), "꺼짐");
  assert.equal(withoutScheduleTag("[schedule:user_1 run:sr_2] 아침 정리"), "아침 정리");
});

test("a workflow says when it starts by itself next", () => {
  const at = (day: number) => new Date(2026, 11, day, 9).getTime();
  const row = (workflow: string, next_run_at: number | null) => ({ ...rowOf({ ...draft, workflow }), next_run_at });
  const rows = [row("dw-a", at(26)), row("dw-a", at(25)), row("dw-b", at(24)), row("dw-c", null)];
  assert.equal(describeSchedules(rows, "dw-a"), "다음 예약 12월 25일(금) 09:00");
  assert.equal(describeSchedules(rows, "dw-c"), "앞으로 실행할 예약 없음");
  assert.equal(describeSchedules(rows, "dw-d"), "");
});
