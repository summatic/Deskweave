import assert from "node:assert/strict";
import { test } from "node:test";
import { type AccountStatus, agentsOf, readiness, whenText } from "../src/accounts.ts";

const signedOut: AccountStatus = {
  claude: { installed: true, auth: { loggedIn: false }, usage: { rate_limits: null }, error: null },
  codex: { installed: true, account: { account: null }, limits: null, error: null },
  warnings: [],
};

test("shows both agents' accounts and limits in the same form", () => {
  const [claude, codex] = agentsOf({
    ...signedOut,
    claude: {
      installed: true,
      auth: { loggedIn: true, email: "a@example.com", orgName: "Org", subscriptionType: "team" },
      usage: {
        rate_limits: {
          five_hour: { utilization: 32, resets_at: "2026-12-23T06:00:00Z" },
          seven_day: { utilization: 0, resets_at: null },
          model_scoped: [{ display_name: "Opus", utilization: 91, resets_at: null }],
          extra_usage: { is_enabled: false, utilization: 5 },
        },
      },
      error: null,
    },
    codex: {
      installed: true,
      account: { account: { type: "chatgpt", email: "b@example.com", planType: "plus" } },
      limits: {
        rateLimits: {
          limitId: "codex",
          primary: { usedPercent: 12, windowDurationMins: 300, resetsAt: 1798005600 },
          secondary: { usedPercent: 40, windowDurationMins: 10080, resetsAt: null },
        },
        rateLimitsByLimitId: {
          codex: { limitId: "codex", primary: { usedPercent: 12, windowDurationMins: 300 } },
          other: { limitId: "other", limitName: "Spark", primary: { usedPercent: 3, windowDurationMins: 1440 } },
        },
      },
      error: null,
    },
  });
  const rows = (agent: typeof claude) => agent.limits.map(({ label, used, main }) => [label, used, main]);
  assert.deepEqual([claude.account, claude.organization, claude.plan], ["a@example.com", "Org", "Team"]);
  assert.deepEqual(rows(claude), [["5시간", 32, true], ["주간", 0, true], ["주간 Opus", 91, false]]);
  assert.deepEqual([codex.account, codex.plan], ["b@example.com", "Plus"]);
  assert.deepEqual(rows(codex), [["5시간", 12, true], ["주간", 40, true], ["1일 Spark", 3, false]]);
  assert.equal(claude.limits[0].resetsAt?.getTime(), codex.limits[0].resetsAt?.getTime());
  assert.equal(claude.problem ?? codex.problem, undefined);
});

test("tells what is left for a model, and why it cannot work", () => {
  const using = (five: number, opus: number): AccountStatus => ({
    ...signedOut,
    claude: {
      installed: true,
      auth: { loggedIn: true },
      usage: {
        rate_limits: {
          five_hour: { utilization: five },
          seven_day: { utilization: 40.5 },
          model_scoped: [{ display_name: "Opus", utilization: opus }],
        },
      },
      error: null,
    },
  });
  const claude = (status: AccountStatus, model: string) => readiness(status, "claude", model);
  assert.deepEqual(claude(using(32, 91), "sonnet"), { text: "5시간 68% · 주간 59% 남음", warn: false });
  assert.deepEqual(claude(using(32, 91), "claude-opus-5"), {
    text: "5시간 68% · 주간 59% · 주간 Opus 9% 남음",
    warn: true,
  });
  assert.deepEqual(claude(using(32, 100), "opus"), { text: "주간 Opus 사용량을 다 씀", warn: true });
  assert.deepEqual(claude(using(100, 0), ""), { text: "5시간 사용량을 다 씀", warn: true });
  const paid = using(100, 0);
  paid.claude.usage!.rate_limits!.extra_usage = { is_enabled: true, utilization: 5 };
  assert.equal(claude(paid, "").text, "5시간 사용량을 다 써서 추가 사용으로 진행");
  assert.deepEqual(claude(signedOut, ""), { text: "로그인 안 됨", warn: true });
  const none = { ...signedOut, codex: { ...signedOut.codex, installed: false } };
  assert.deepEqual(readiness(none, "codex", ""), { text: "설치 안 됨", warn: true });
});

test("being signed out is not a problem, and an uninstalled agent is left out", () => {
  const agents = agentsOf({ ...signedOut, claude: { ...signedOut.claude, installed: false } });
  assert.deepEqual(
    agents.map(({ name, signedIn, problem }) => [name, signedIn, problem]),
    [["Codex", false, undefined]],
  );
});

test("tells unreadable usage and an unreadable account apart from being signed out", () => {
  const [claude, codex] = agentsOf({
    ...signedOut,
    claude: { ...signedOut.claude, auth: { loggedIn: true, email: "a@example.com" }, usage: null },
    codex: { ...signedOut.codex, account: null, error: "답이 없습니다." },
  });
  assert.equal(claude.problem, "사용량을 읽지 못했습니다.");
  assert.equal(codex.problem, "계정을 읽지 못했습니다. 답이 없습니다.");
});

test("a reset on another day names the day", () => {
  const now = new Date(2026, 11, 23, 10, 0);
  // Node 25 on macOS writes PM here even in Korean. The app's web view writes 오후.
  assert.match(whenText(new Date(2026, 11, 23, 15, 20), now), /^(오후|PM) 3:20$/);
  assert.match(whenText(new Date(2026, 11, 25, 15, 20), now), /12월 25일.*(오후|PM) 3:20/);
});
