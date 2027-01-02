import assert from "node:assert/strict";
import { test } from "node:test";
import { canBeginTopic, isPicture, pictureUrl, type Turn, turnsOf } from "../src/secretary/model.ts";

const turn = (id: string, state: Turn["state"] = "done", side: string | null = null): Turn => ({
  id,
  from: "user",
  text: "",
  at: 1,
  state,
  error: null,
  task: null,
  side,
  adopted: null,
});

test("a side chat is not part of the main conversation", () => {
  const turns = [turn("a"), turn("b", "done", "s1"), turn("c")];
  assert.deepEqual(turnsOf(turns, null).map(({ id }) => id), ["a", "c"]);
  assert.deepEqual(turnsOf(turns, "s1").map(({ id }) => id), ["b"]);
});

test("a topic needs something said since the last one, and all of it answered", () => {
  const topics = [{ after: "a", at: 1 }];
  assert.equal(canBeginTopic({ turns: [], topics: [] }), false);
  assert.equal(canBeginTopic({ turns: [turn("a")], topics: [] }), true);
  assert.equal(canBeginTopic({ turns: [turn("a"), turn("s", "waiting", "s1")], topics }), false);
  assert.equal(canBeginTopic({ turns: [turn("a"), turn("b")], topics }), true);
  assert.equal(canBeginTopic({ turns: [turn("a"), turn("b", "waiting")], topics }), false);
});

test("a picture is asked for by the ID and the name of the app's copy", () => {
  assert.equal(pictureUrl("/Users/me/Deskweave/attachments/work/f01/화면_1.png"), "attached://localhost/f01/%ED%99%94%EB%A9%B4_1.png");
  assert.deepEqual(["a.PNG", "b.jpeg", "c.pdf", "png"].map(isPicture), [true, true, false, false]);
});
