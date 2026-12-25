import assert from "node:assert/strict";
import { test } from "node:test";
import { choices, describeKakao, type KakaoView } from "../src/kakao/model.ts";

const room = (name: string, unread = "") => ({ name, unread, last: "", time: "" });
const view = (change: Partial<KakaoView>): KakaoView => ({ enabled: true, rooms: [], all: null, problem: null, room_open: false, seen: [], heard: [], ...change });

test("only picked rooms count as unread", () => {
  const seen = [room("가족", "2"), room("비밀", "5")];
  assert.equal(describeKakao(view({ rooms: ["가족"], seen })), "안 읽은 방 1개");
  assert.equal(describeKakao(view({ seen })), "방 0개");
  assert.equal(describeKakao(view({ problem: "꺼짐", seen })), "읽지 못함");
  assert.equal(describeKakao(null), "꺼짐");
});

test("a picked room out of view can be taken off, and a name that two rooms share is marked", () => {
  const shown = choices(view({ rooms: ["예전 방"], seen: [room("가족"), room("모임"), room("모임")] }));
  assert.deepEqual(shown, [
    { name: "예전 방", picked: true, twice: false },
    { name: "가족", picked: false, twice: false },
    { name: "모임", picked: false, twice: true },
  ]);
});

test("a room that was left out of all rooms can be put back when it is out of view", () => {
  const shown = choices(view({ rooms: ["가족"], all: { left_out: ["비밀"] }, seen: [room("가족")] }));
  assert.deepEqual(shown.map(({ name, picked }) => [name, picked]), [["가족", true], ["비밀", false]]);
});
