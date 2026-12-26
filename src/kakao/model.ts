/** What src-tauri/src/kakao answers, and how it is told to the user. No DOM here, for the tests. */

import type { Send } from "../slack/model.ts";

/** The channel that messages to KakaoTalk rooms have in the records. */
export const KAKAO = "kakaotalk";

export interface Room {
  name: string;
  last: string;
  /** As KakaoTalk writes it. */
  time: string;
  unread: string;
}

export interface Heard {
  room: string;
  messages: Written[];
}

export interface Written {
  /** Null if it is not known. It may be the user then. */
  by: string | null;
  text: string;
  /** As KakaoTalk writes it. Empty if it is not known. */
  time: string;
  /** When the app read it, in the Mac's own time: `2026-12-25 14:20 (오늘)`. */
  seen: string;
}

export interface KakaoView {
  enabled: boolean;
  /** The names of the rooms that agents may see. */
  rooms: string[];
  /** Every room that comes into view is picked, but for those that the user took off. */
  all: { left_out: string[] } | null;
  /** Why nothing can be read now. */
  problem: string | null;
  /** A room is open in the device, where everything that comes in counts as read. */
  room_open: boolean;
  /** The rooms in view, to pick from. */
  seen: Room[];
  heard: Heard[];
}

/** For the row in the list on the left. Rooms that were not picked are not counted. */
export function describeKakao(view: KakaoView | null): string {
  if (!view?.enabled) return "꺼짐";
  if (view.problem) return "읽지 못함";
  const waiting = view.seen.filter(({ name, unread }) => unread !== "" && view.rooms.includes(name));
  return waiting.length > 0 ? `안 읽은 방 ${waiting.length}개` : `방 ${view.rooms.length}개`;
}

/** What to know without looking for it: new messages, or that they cannot be read. Empty if there is nothing. */
export function kakaoNews(view: KakaoView | null): string {
  const unread = view?.seen.some(({ name, unread }) => unread !== "" && view.rooms.includes(name));
  return view?.enabled && (view.problem || unread) ? `카카오톡 ${describeKakao(view)}` : "";
}

/** The rooms to pick from. Picked ones stay in the list when they are out of view, so that they can be taken off. */
export function choices({ rooms, all, seen }: KakaoView): { name: string; picked: boolean; twice: boolean }[] {
  const names = [...new Set([...rooms, ...(all?.left_out ?? []), ...seen.map(({ name }) => name)])];
  return names.map((name) => ({
    name,
    picked: rooms.includes(name),
    twice: seen.filter((room) => room.name === name).length > 1,
  }));
}

export interface Line extends Omit<Written, "seen"> {
  /** Sent from this app. What the user wrote elsewhere cannot be told apart. */
  mine: boolean;
  /** When the app read it, in Unix milliseconds. */
  at: number;
}

/** A room in the list, with what was read in it. */
export interface Talk {
  name: string;
  last: string;
  time: string;
  unread: string;
  lines: Line[];
}

/** What was sent shows up in the room this soon. The same short words later may be somebody else's. */
const SHOWN_WITHIN_MS = 60 * 60_000;

const plain = (text: string) => text.split(/\s+/).join(" ").trim();

/** The picked rooms, in the order of KakaoTalk's own list and then those that are out of view. */
export function talks({ rooms, seen, heard }: KakaoView, sends: Send[]): Talk[] {
  const inView = [...new Set(seen.map(({ name }) => name))].filter((name) => rooms.includes(name));
  const names = [...inView, ...rooms.filter((name) => !inView.includes(name))];
  return names.map((name) => {
    const sent = sends.filter(({ channel, agent, state }) => channel === KAKAO && agent === name && state === "sent");
    const lines = (heard.find(({ room }) => room === name)?.messages ?? []).map(({ seen, ...message }) => {
      const at = Date.parse(`${seen.slice(0, 10)}T${seen.slice(11, 16)}`);
      // The time of reading has no seconds.
      const isSent = (send: Send) => plain(send.text) === plain(message.text) && at > send.at - 60_000 && at < send.at + SHOWN_WITHIN_MS;
      return { ...message, at, mine: message.by === null && sent.some(isSent) };
    });
    const room = seen.find((room) => room.name === name);
    return { name, last: room?.last ?? lines.at(-1)?.text ?? "", time: room?.time ?? "", unread: room?.unread ?? "", lines };
  });
}
