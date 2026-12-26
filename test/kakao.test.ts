import assert from "node:assert/strict";
import { test } from "node:test";
import { choices, describeKakao, kakaoNews, type KakaoView, talks } from "../src/kakao/model.ts";
import type { Send } from "../src/slack/model.ts";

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

test("only what this app sent just before counts as the user's own", () => {
  const send = { channel: "kakaotalk", agent: "가족", state: "sent", text: "네  갈게요", at: Date.parse("2026-12-25T14:20:30") } as Send;
  const said = (by: string | null, text: string, seen: string) => ({ by, text, time: "", seen: `2026-12-25 ${seen} (오늘)` });
  const messages = [said(null, "네 갈게요", "14:20"), said("가족", "네 갈게요", "14:21"), said(null, "네 갈게요", "18:00"), said(null, "응", "14:20")];
  const [talk] = talks(view({ rooms: ["가족"], heard: [{ room: "가족", messages }] }), [send]);
  assert.deepEqual(talk.lines.map(({ mine }) => mine), [true, false, false, false]);
  const failed = talks(view({ rooms: ["가족"], heard: [{ room: "가족", messages }] }), [{ ...send, state: "unknown" }]);
  assert.equal(failed[0].lines[0].mine, false);
});

test("rooms stand as in KakaoTalk's list, and one out of view is still there", () => {
  const seen = [room("모임", "2"), room("비밀"), room("가족")];
  const list = talks(view({ rooms: ["먼 방", "가족", "모임"], seen }), []);
  assert.deepEqual(list.map(({ name, unread }) => [name, unread]), [["모임", "2"], ["가족", ""], ["먼 방", ""]]);
});

test("a folded menu tells only of news from KakaoTalk", () => {
  const views = [
    view({ rooms: ["가족"], seen: [room("가족", "3")] }),
    view({ rooms: ["가족"], problem: "꺼져 있습니다" }),
    view({ rooms: ["가족"], seen: [room("가족"), room("모임", "2")] }),
    view({ rooms: ["가족"], enabled: false, seen: [room("가족", "3")] }),
  ];
  assert.deepEqual(views.map(kakaoNews), ["카카오톡 안 읽은 방 1개", "카카오톡 읽지 못함", "", ""]);
});
