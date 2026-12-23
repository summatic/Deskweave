import assert from "node:assert/strict";
import { test } from "node:test";
import { type AccountStatus, agentsOf, whenText } from "../src/accounts.ts";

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
