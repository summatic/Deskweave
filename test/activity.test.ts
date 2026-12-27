import assert from "node:assert/strict";
import { test } from "node:test";
import { type Activity, addTokens, countCalls, progressText, readLog, readTokens, timeline } from "../src/activity/model.ts";

const lines = (...events: object[]) => events.map((event) => JSON.stringify(event)).join("\r\n");
const use = (id: string, name: string, input: object, timestamp?: string) => ({ type: "assistant", timestamp, message: { content: [{ type: "tool_use", id, name, input }] } });
const result = (id: string, content: unknown, more: object = {}, timestamp?: string) => ({ type: "user", timestamp, message: { content: [{ type: "tool_result", tool_use_id: id, content, ...more }] } });

test("a call of Claude Code gets its result, its time and whether it failed", () => {
  const log = lines(
    { type: "system", subtype: "init" },
    { type: "assistant", message: { content: [{ type: "text", text: "살펴보겠습니다" }] } },
    use("a", "Bash", { command: "npm\n  test", description: "시험" }, "2026-01-01T00:00:00Z"),
    use("b", "Read", { file_path: "a.ts" }),
    result("b", [{ type: "text", text: "없는 파일" }], { is_error: true }),
    result("a", "통과", {}, "2026-01-01T00:00:05Z"),
    result("gone", "앞부분이 잘린 도구"),
  );
  const [said, bash, read, ...rest] = readLog(log, true);
  assert.deepEqual(said, { kind: "said", text: "살펴보겠습니다" });
  assert.ok(bash.kind === "call" && read.kind === "call");
  assert.equal(bash.input, "npm\n  test");
  assert.deepEqual([bash.target, bash.state, bash.output, bash.finished! - bash.started!], ["npm test", "done", "통과", 5000]);
  assert.deepEqual([read.input, read.state, read.output, read.started], ["a.ts", "failed", "없는 파일", null]);
  assert.deepEqual(rest, []);
  assert.equal(countCalls([said, bash, read]), "도구 2번 · 실패 1번");
});

test("a call of Codex is one row from its start to its end", () => {
  const item = { id: "i1", type: "command_execution", command: "ls", aggregated_output: "", exit_code: null, status: "in_progress" };
  const started = { type: "item.started", item };
  const [running, ...none] = readLog(lines(started), false);
  assert.ok(running.kind === "call" && running.state === "running" && none.length === 0);
  const all = readLog(
    lines(
      started,
      { type: "item.completed", item: { ...item, aggregated_output: "없음", exit_code: 2, status: "failed" } },
      { type: "item.completed", item: { id: "i2", type: "file_change", changes: [{ path: "a.ts" }], status: "completed" } },
      { type: "item.completed", item: { id: "i3", type: "agent_message", text: "끝" } },
      { type: "turn.completed" },
    ),
    true,
  );
  assert.deepEqual(all.map((one) => (one.kind === "call" ? [one.target, one.state, one.output] : one.text)), [["ls", "failed", "없음"], ["a.ts", "done", ""], "끝"]);
});

test("a call that never got its result does not run on after the end", () => {
  const log = lines(use("a", "Bash", { command: "sleep 9" }));
  const state = (ended: boolean) => readLog(log, ended).map((one) => one.kind === "call" && one.state);
  assert.deepEqual([state(false), state(true)], [["running"], ["failed"]]);
});

test("lines of an unknown shape are kept, and the cut-off first line is dropped", () => {
  const log = ['{"type":"assis', "(node:1) ExperimentalWarning: SQLite is", "plain warning", '{"event":"other"}'].join("\r\n");
  assert.deepEqual(readLog(log, true), [{ kind: "raw", text: 'plain warning\n{"event":"other"}' }]);
});

test("a very long output keeps its beginning and its end", () => {
  const [call] = readLog(lines(use("a", "Bash", { command: "ls" }), result("a", `처음${"x".repeat(50_000)}끝`)), true);
  assert.ok(call.kind === "call" && call.output.length < 10_100 && call.output.startsWith("처음") && call.output.endsWith("끝"));
});

test("tokens leave out what was cached, whoever counts them", () => {
  const usage = { input_tokens: 10, cache_creation_input_tokens: 5, cache_read_input_tokens: 100, output_tokens: 3 };
  assert.deepEqual(readTokens({ usage }), { input: 15, output: 3, cached: 100 });
  const model = { inputTokens: 10, cacheCreationInputTokens: 5, cacheReadInputTokens: 100, outputTokens: 3 };
  assert.deepEqual(readTokens({ usage, modelUsage: { a: model, b: model } }), { input: 30, output: 6, cached: 200 });
  assert.deepEqual(readTokens({ usage: { input_tokens: 110, cached_input_tokens: 100, output_tokens: 3 } }), { input: 10, output: 3, cached: 100 });
  assert.equal(readTokens({ usage: { total: 5 } }), null);
  assert.equal(readTokens(null), null);
  assert.equal(addTokens([null, undefined]), null);
  assert.deepEqual(addTokens([null, { input: 1, output: 2, cached: 3 }, { input: 1, output: 1, cached: 1 }]), { input: 2, output: 3, cached: 4 });
});

test("the timeline shows work side by side and cuts out the time between", () => {
  const attempt = (id: string, started_at: number | null, finished_at: number | null, fail_class: string | null = null) => ({ id, started_at, finished_at, fail_class });
  const { rows, busy, idle } = timeline(
    [
      { id: "a", attempts: [attempt("a1", 0, 20, "verify"), attempt("a2", 20, 40)] },
      { id: "b", attempts: [attempt("b1", 20, 60)] },
      { id: "c", attempts: [attempt("c1", 1060, null)] },
      { id: "d", attempts: [] },
    ],
    1100,
  );
  assert.deepEqual([busy, idle], [100, 1000]);
  assert.deepEqual(rows[0].bars.map(({ state, start, width }) => [state, start, width]), [["failed", 0, 0.2], ["done", 0.2, 0.2]]);
  assert.deepEqual(rows[1].bars.map(({ start, width }) => [start, width]), [[0.2, 0.4]]);
  assert.deepEqual(rows[2].bars.map(({ state, start, width }) => [state, start, width]), [["running", 0.6, 0.4]]);
  assert.deepEqual(rows.map((row) => row.busy), [40, 40, 40, 0]);
  assert.deepEqual(timeline([{ id: "a", attempts: [attempt("a1", null, null)] }], 5), { rows: [{ id: "a", bars: [], busy: 0 }], busy: 0, idle: 0 });
});

test("the progress names what runs, waits for the user or failed", () => {
  const nodes = [
    { name: "조사", state: "done" as const },
    { name: "수정", state: "running" as const },
    { name: "검토", state: "waiting" as const },
  ];
  assert.equal(progressText(nodes), "노드 3개 중 1개 완료 · 지금: 수정");
  assert.equal(progressText([nodes[0], { name: "검토", state: "feedback" }]), "노드 2개 중 1개 완료 · 피드백 대기: 검토");
});

const call = (one: Activity | undefined) => {
  assert.ok(one?.kind === "call");
  return one;
};
const inside = (parent_tool_use_id: string, event: object) => ({ ...event, parent_tool_use_id });

test("what a subagent does stands inside the call that started it, at any depth", () => {
  const all = readLog(
    lines(
      use("a", "Agent", { description: "조사", subagent_type: "Explore", prompt: "찾아 줘" }),
      inside("a", use("b", "Grep", { pattern: "x" })),
      inside("a", result("b", "없음", { is_error: true })),
      inside("a", use("c", "Agent", { description: "더 조사", prompt: "더" })),
      inside("c", use("d", "Read", { file_path: "a.ts" })),
      inside("c", result("d", "글")),
      inside("a", result("c", "끝")),
      result("a", "두 곳입니다"),
      use("e", "Bash", { command: "ls" }),
    ),
    false,
  );
  assert.equal(all.length, 2);
  const agent = call(all[0]);
  assert.deepEqual([agent.name, agent.target, agent.input, agent.state, agent.output], ["하위 에이전트 · Explore", "조사", "찾아 줘", "done", "두 곳입니다"]);
  assert.deepEqual(agent.steps!.map((one) => call(one).id), ["b", "c"]);
  assert.equal(call(call(agent.steps![1]).steps![0]).output, "글");
  assert.equal(countCalls(all), "하위 에이전트 2개 · 도구 3번 · 실패 1번");
});

test("a subagent in the background runs until the news of its end", () => {
  const begun = [
    use("a", "Agent", { description: "조사", prompt: "찾아 줘" }, "2026-01-01T00:00:00Z"),
    { ...result("a", "Async agent launched"), tool_use_result: { status: "async_launched" } },
  ];
  const end = (status: string) => ({ type: "system", subtype: "task_notification", tool_use_id: "a", status, summary: "찾았습니다", usage: { duration_ms: 7000 } });
  const read = (...more: object[]) => call(readLog(lines(...begun, ...more), false)[0]);
  assert.deepEqual([read().state, read().output], ["running", ""]);
  const done = read(end("completed"));
  assert.deepEqual([done.state, done.output, done.finished! - done.started!], ["done", "찾았습니다", 7000]);
  assert.equal(read(end("stopped")).state, "failed");
});

test("the news of a command in the background changes nothing", () => {
  const all = readLog(lines(use("a", "Bash", { command: "x" }), { type: "system", subtype: "task_notification", tool_use_id: "a", status: "failed" }), false);
  assert.equal(call(all[0]).state, "running");
});

test("steps of a subagent stay together when the line that started it is cut off", () => {
  const all = readLog(lines(inside("a", use("b", "Bash", { command: "ls" })), inside("a", result("b", "1")), result("a", "끝")), true);
  assert.equal(all.length, 1);
  assert.deepEqual([call(all[0]).state, call(all[0]).output, call(all[0]).steps!.length], ["done", "끝", 1]);
});

test("a subagent of Codex gets its state from the calls after it", () => {
  const spawn = { id: "i1", type: "collab_tool_call", tool: "spawn_agent", prompt: "조사해 줘", receiver_thread_ids: [], agents_states: {}, status: "in_progress" };
  const spawned = { ...spawn, receiver_thread_ids: ["t1"], agents_states: { t1: { status: "pending_init", message: null } }, status: "completed" };
  const wait = (status: string, message: string | null) => ({ type: "item.completed", item: { id: "i2", type: "collab_tool_call", tool: "wait", receiver_thread_ids: ["t1"], agents_states: { t1: { status, message } }, status: "completed" } });
  const started = [{ type: "item.started", item: spawn }, { type: "item.completed", item: spawned }];
  const read = (...more: object[]) => readLog(lines(...started, ...more), false);
  assert.deepEqual([read().length, call(read()[0]).state, call(read()[0]).target], [1, "running", "조사해 줘"]);
  const closed = call(read(wait("completed", "찾았습니다"), wait("shutdown", null))[0]);
  assert.deepEqual([closed.state, closed.output], ["done", "찾았습니다"]);
  assert.equal(call(read(wait("errored", "오류"))[0]).state, "failed");
});
