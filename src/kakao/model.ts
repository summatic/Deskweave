/** What src-tauri/src/kakao answers, and how it is told to the user. No DOM here, for the tests. */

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
  messages: { text: string; time: string }[];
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

/** The rooms to pick from. Picked ones stay in the list when they are out of view, so that they can be taken off. */
export function choices({ rooms, all, seen }: KakaoView): { name: string; picked: boolean; twice: boolean }[] {
  const names = [...new Set([...rooms, ...(all?.left_out ?? []), ...seen.map(({ name }) => name)])];
  return names.map((name) => ({
    name,
    picked: rooms.includes(name),
    twice: seen.filter((room) => room.name === name).length > 1,
  }));
}
