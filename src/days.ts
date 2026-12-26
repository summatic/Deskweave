/** How a list of messages is divided. No DOM here, for the tests. */

const DAY = new Intl.DateTimeFormat("ko-KR", { month: "long", day: "numeric", weekday: "long" });
const CLOCK = new Intl.DateTimeFormat("ko-KR", { hour: "numeric", minute: "2-digit" });
/** After so long a silence the name is shown again. */
const PAUSE_MS = 5 * 60_000;

export interface Said {
  /** Who wrote it, as far as is known. */
  by: string;
  /** Unix milliseconds. */
  at: number;
}

export const dayOf = (at: number): string => DAY.format(at);
export const clockOf = (at: number): string => CLOCK.format(at);

/** Whether a message begins a day, and whether it goes on below the one before it without a name of its own. */
export function follows(before: Said | undefined, { by, at }: Said): { newDay: boolean; goesOn: boolean } {
  const newDay = !before || dayOf(before.at) !== dayOf(at);
  return { newDay, goesOn: !newDay && before.by === by && at - before.at < PAUSE_MS };
}
