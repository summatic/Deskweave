import assert from "node:assert/strict";
import { test } from "node:test";
import { type Feed, withNewest, withOlder } from "../src/slack/feed.ts";
import { appManifest, newAppUrl } from "../src/slack/manifest.ts";
import { type ChannelAgent, describeLast, reachOf, type Send, sendsOfTurn, sendsToReview, type Settings } from "../src/slack/model.ts";
import { parseSlackText, plainText } from "../src/slack/text.ts";

test("names, links and escaped characters are readable", () => {
  assert.deepEqual(parseSlackText("<@U1|한 &lt;석&gt;> &lt;b&gt; <https://a.b/?x=1&amp;y=2|표> <!here> <#C1|muse>"), [
    { kind: "mention", text: "@한 <석>" },
    { kind: "text", text: " <b> " },
    { kind: "link", text: "표", url: "https://a.b/?x=1&y=2" },
    { kind: "text", text: " " },
    { kind: "mention", text: "@here" },
    { kind: "text", text: " " },
    { kind: "mention", text: "#muse" },
  ]);
});

test("styles may contain links, and code keeps its marks", () => {
  assert.deepEqual(parseSlackText("*<https://a.b|표>* `*x*`\n```\nlet a_b_c = 1 * 2 * 3;\n```"), [
    { kind: "bold", children: [{ kind: "link", text: "표", url: "https://a.b" }] },
    { kind: "text", text: " " },
    { kind: "code", text: "*x*" },
    { kind: "text", text: "\n" },
    { kind: "code", text: "let a_b_c = 1 * 2 * 3;" },
  ]);
});

test("marks inside words and sums are not styles", () => {
  for (const text of ["snake_case_name", "2 * 3 * 4", "a ~ b ~ c", "**"]) {
    assert.deepEqual(parseSlackText(text), [{ kind: "text", text }]);
  }
});

const feed = (hasMore: boolean, ...entries: string[]): Feed => ({
  hasMore,
  messages: entries.map((entry) => {
    const [ts, text = ""] = entry.split(":");
    return { ts, text, author: "", photo: null, via: null, files: [], replies: 0, link: "" };
  }),
});

test("new messages keep the older ones already read", () => {
  assert.deepEqual(withNewest(feed(false, "1", "2", "3"), feed(true, "2", "3", "4")), feed(false, "1", "2", "3", "4"));
  assert.deepEqual(withOlder(feed(true, "3"), feed(false, "1", "2")), feed(false, "1", "2", "3"));
});

test("edited and deleted messages are corrected", () => {
  assert.deepEqual(withNewest(feed(true, "1", "2:a", "3"), feed(false, "1", "2:b")), feed(false, "1", "2:b"));
});

test("a missed stretch is not hidden", () => {
  assert.deepEqual(withNewest(feed(false, "1", "2"), feed(true, "8", "9")), feed(true, "8", "9"));
});

const agent: ChannelAgent = { id: "U1", name: "Pickle", channel: "C1", automatic: false, good_at: "" };
const settings = (status: Partial<Settings["status"]>): Settings => ({
  enabled: true,
  team: "팀",
  channels: [{ id: "C1", name: "agents" }],
  agents: [agent],
  sender: null,
  status: { connection: "connected", problem: null, channels: {}, ...status },
});

test("a lost channel shows as lost although Slack itself answers", () => {
  const reach = (status: Partial<Settings["status"]>) => reachOf(settings(status), "C1").state;
  assert.equal(reach({ channels: { C1: { problem: null, last: {} } } }), "connected");
  assert.equal(reach({ channels: { C1: { problem: "앱이 없습니다", last: {} } } }), "lost");
  assert.equal(reach({}), "checking");
  assert.equal(reach({ connection: "lost", channels: { C1: { problem: null, last: {} } } }), "lost");
});

test("a turn shows the version of its message that took its place last", () => {
  const send = (id: string, state: Send["state"], turn: string | null, replaces: string | null = null): Send => ({
    ...{ id, state, turn, replaces, author: turn ? "secretary" : "user", channel: "C1", channel_name: "agents" },
    ...{ agent: "U1", agent_name: "Pickle", text: id, at: 1, automatic: false, reason: null, link: null },
  });
  const sends = [send("a", "dropped", "t1"), send("b", "dropped", null, "a"), send("c", "unknown", null, "b"), send("d", "feedback", "t2")];
  assert.deepEqual(sendsOfTurn(sends, "t1").map(({ id }) => id), ["c"]);
  assert.deepEqual(sendsToReview(sends).map(({ id }) => id), ["c", "d"]);
});

test("the time of a bot's last message is told in words", () => {
  assert.equal(describeLast("", 0), "최근 글 없음");
  assert.equal(describeLast("60.000100", 70_000), "방금");
  assert.equal(describeLast("60.000100", 60_000 * 6), "4분 전");
});

test("the Slack app is made from a manifest with no more rights than were chosen", () => {
  const bot = ["channels:read", "channels:history", "groups:read", "groups:history", "users:read"];
  const scopes = (sending: boolean) => {
    const filled = new URL(newAppUrl(sending)).searchParams.get("manifest_json")!;
    assert.deepEqual(JSON.parse(filled), JSON.parse(appManifest(sending)));
    return JSON.parse(filled).oauth_config.scopes;
  };
  assert.deepEqual(scopes(true), { bot, user: ["chat:write"] });
  assert.deepEqual(scopes(false), { bot });
});

test("an answer can be shown without its styles", () => {
  assert.equal(plainText("*굵게 <@U1|한>* &lt;b&gt; <https://a.b|링크>"), "굵게 @한 <b> 링크");
});
