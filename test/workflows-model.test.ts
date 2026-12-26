import assert from "node:assert/strict";
import { test } from "node:test";
import { copyOf, describeRecord, givable, needsClaude, newBot, summaries, tidy } from "../src/bots/model.ts";
import {
  addMember,
  addNode,
  canConnect,
  connect,
  countPhases,
  describeWorker,
  fillLevels,
  joinedPhase,
  type JoinedRun,
  joinedStatus,
  joinedWaitReason,
  type StartedMember,
  type FlowNode,
  NO_LEVELS,
  proposalText,
  removeNodes,
  type RunDetail,
  SUGGESTED_LEVELS,
  TEMPLATES,
  waitReason,
} from "../src/workflows/model.ts";

const node = (id: string, after: string[] = []): FlowNode => ({
  id,
  name: id,
  prompt: "일",
  mode: "ask",
  worker: { by: "level", level: "med" },
  after,
  check: "",
  x: 0,
  y: 0,
});

const step = (step_id: string, status: string) => ({ step_id, status, output_summary: null, workspace: null, started_at: null, finished_at: null, attempts: [] });

const run = (status: string, finished_at: number | null, steps: RunDetail["steps"]) =>
  ({ mission: { status, finished_at }, steps }) as unknown as RunDetail;

test("filling in the suggested models keeps what the user chose", () => {
  const high = { agent: "codex" as const, model: "gpt-6.2-sol", effort: "" };
  assert.deepEqual(fillLevels({ ...NO_LEVELS, high }), { ...SUGGESTED_LEVELS, high });
});

test("a connection cannot make a loop or be drawn twice", () => {
  const nodes = [node("a"), node("b", ["a"]), node("c", ["b"])];
  assert.equal(canConnect(nodes, "c", "a"), false);
  assert.equal(canConnect(nodes, "a", "a"), false);
  assert.equal(canConnect(nodes, "a", "b"), false);
  assert.deepEqual(connect(nodes, "a", "c")[2].after, ["b", "a"]);
  assert.equal(connect(nodes, "c", "a"), nodes);
});

test("removing a node also removes its connections", () => {
  assert.deepEqual(removeNodes([node("a"), node("b", ["a"]), node("c", ["a", "b"])], ["a"]).map((left) => left.after), [[], ["b"]]);
});

test("a new node follows the chosen one and does not cover another", () => {
  const first = node("a");
  const second = addNode([first], first);
  const third = addNode([first, second], first);
  assert.deepEqual(second.after, ["a"]);
  assert.ok(second.y > first.y);
  assert.equal(third.y, second.y);
  assert.ok(third.x > second.x);
});

test("templates connect to earlier nodes only", () => {
  for (const { name, make } of TEMPLATES) {
    const seen = new Set<string>();
    for (const made of make().nodes) {
      assert.ok(made.after.every((id) => seen.has(id)), name);
      assert.ok(made.prompt !== "", name);
      seen.add(made.id);
    }
  }
});

test("a run is summed up, and a waiting node says what it waits for", () => {
  const nodes = [node("a"), node("b", ["a"])];
  const names = new Map([["a", "계획"]]);
  const running = run("running", null, [step("a", "running"), step("b", "pending")]);
  assert.deepEqual(countPhases(running), [["waiting", 1], ["running", 1]]);
  assert.equal(waitReason(running.steps[1], running, nodes[1], names), "‘계획’의 결과를 기다립니다.");
  assert.equal(waitReason(running.steps[0], running, nodes[0], names), "");
  const asking = run("waiting_input", null, [step("a", "waiting_input"), step("b", "pending")]);
  assert.deepEqual(countPhases(asking), [["waiting", 1], ["feedback", 1]]);
  // A node that never started is not waiting any more after a cancel.
  assert.deepEqual(countPhases(run("canceled", 1, [step("a", "pending")])), [["failed", 1]]);
});

test("a card says which bot does the work, also after the bot is gone", () => {
  const names = { claude: "Claude Code" };
  const bot = { ...newBot("b1"), name: "검토자" };
  const own: FlowNode = { ...node("a"), worker: { by: "bot", bot: "b1", level: "easy" } };
  assert.equal(describeWorker(own, SUGGESTED_LEVELS, [bot], names), "검토자 · Claude Code · haiku");
  assert.equal(describeWorker(own, SUGGESTED_LEVELS, [], names), "삭제된 봇");
  const ran: FlowNode = { ...node("a"), bot, worker: { by: "choice", agent: "claude", model: "opus", effort: "" } };
  assert.equal(describeWorker(ran, NO_LEVELS, [], names), "검토자 · Claude Code · opus");
  assert.equal(describeWorker(node("a"), NO_LEVELS, [], names), "난이도 중");
});

test("empty lines do not count as limits", () => {
  const bot = newBot("b1");
  const typed = { ...bot, limits: { ...bot.limits, commands: ["", " git push "] } };
  assert.deepEqual(tidy(typed).limits.commands, ["git push"]);
  assert.equal(needsClaude(typed), true);
  assert.equal(needsClaude({ ...bot, limits: { ...bot.limits, files: [""] } }), false);
});

test("joined workflows say where they stand and what they wait for", () => {
  const member = (id: string, after: string[], part: Partial<StartedMember> = {}): StartedMember => ({ id, name: id, after, x: 0, y: 0, run: null, error: null, ...part });
  const joined = (...items: StartedMember[]): JoinedRun => ({ id: "j", prompt: "", created_at: 0, held: false, settled: false, items });
  const next = member("b", ["a"]);
  const asks = joined(member("a", [], { run: "m1", status: "waiting_review" }), next);
  assert.equal(joinedStatus(asks), "피드백 대기");
  assert.equal(joinedWaitReason(next, asks), "‘a’의 결과가 확정되면 시작합니다.");
  const done = member("a", [], { run: "m1", status: "succeeded" });
  assert.equal(joinedStatus(joined(done, next)), "대기");
  const held = { ...joined(done, next), held: true };
  assert.equal(joinedStatus(held), "멈춤");
  assert.equal(joinedWaitReason(next, held), "‘계속’을 누르면 시작합니다.");
  const refused = member("b", ["a"], { error: { text: "이유", at: 1 } });
  assert.equal(joinedPhase(refused), "failed");
  assert.equal(joinedStatus(joined(done, refused)), "실패");
  assert.equal(joinedStatus(joined(done)), "완료");
});

test("a workflow added to a join goes below the others", () => {
  const items = addMember(addMember([], "a"), "b");
  assert.equal(items[0].y, 0);
  assert.ok(items[1].y > 0);
  assert.deepEqual(items[1].after, []);
});

test("a proposal tells what finished work says for it", () => {
  const tally = (model: string, nodes: number, well: number) => ({ choice: { agent: "claude" as const, model, effort: "" }, nodes, well });
  const proposal = { level: "med" as const, now: tally("a", 12, 5), other: tally("b", 9, 8), back: false };
  assert.match(proposalText(proposal), /지금 모델은 12개 중 5개, 제안하는 모델은 9개 중 8개/);
  assert.match(proposalText({ ...proposal, back: true }), /전에는 9개 중 8개, 바꾼 뒤에는 12개 중 5개/);
});

test("a bot's record leaves out what there is none of", () => {
  const record = { bot: "b1", done: 2, failed: 0, average_ms: 65_000, last: 0 };
  assert.equal(describeRecord(record, 3 * 3_600_000), "완료 2번 · 평균 1분 5초 · 3시간 전에 끝남");
  assert.equal(describeRecord({ ...record, done: 0, failed: 1, average_ms: null }, 0), "완료 0번 · 실패 1번 · 방금 끝남");
  assert.equal(describeRecord(undefined, 0), "아직 끝낸 일이 없습니다");
});

test("a copy of a bot has a free name that is not too long, and works", () => {
  const bot = { ...newBot("b1"), name: "검토자", paused: true, ignored: ["tools"] };
  const copy = copyOf(bot, "b2", ["검토자"]);
  assert.deepEqual(copy, { ...bot, id: "b2", name: "검토자 복사본", paused: false, ignored: [] });
  assert.equal(copyOf(bot, "b3", ["검토자", "검토자 복사본"]).name, "검토자 복사본 2");
  assert.equal(copyOf({ ...bot, name: "가".repeat(40) }, "b4", []).name.length, 40);
});

test("folders of the second brain can be given as well as its files", () => {
  assert.deepEqual(givable(["b.md", "a/c/d.md", "a/e.md"]), { folders: ["a", "a/c"], files: ["a/c/d.md", "a/e.md", "b.md"] });
});

test("a folded part of the form says what is set in it", () => {
  const bot = newBot("b1");
  assert.deepEqual(summaries(bot), { knowledge: "없음", skills: "없음", mcp: "없음", guardrails: "읽기만", hooks: "없음" });
  const knows = { documents: ["a"], skills: ["x", "y"], remembers: true };
  const mcp = [{ name: "notes", tools: ["search", " "] }];
  assert.deepEqual(tidy({ ...bot, mcp }).mcp, [{ name: "notes", tools: ["search"] }]);
  const set = summaries({ ...bot, knows, mcp, review: true, limits: { ...bot.limits, commands: ["git push", ""] } });
  assert.deepEqual(set, { knowledge: "문서 1개, 기억함", skills: "2개", mcp: "notes", guardrails: "읽기만, 막을 것 1개, 내가 승인", hooks: "없음" });
});
