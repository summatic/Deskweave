import assert from "node:assert/strict";
import { test } from "node:test";
import { type Feed, withNewest, withOlder } from "../src/slack/feed.ts";
import { parseSlackText } from "../src/slack/text.ts";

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
    return { ts, text, author: "", via: null, files: [], replies: 0, link: "" };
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
