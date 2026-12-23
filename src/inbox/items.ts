/** What the core's src-tauri/src/attention.rs reports about this window's agents. */
export interface Item {
  id: string;
  turn: "answer" | "done" | "working" | "waiting";
  agent: string;
  title: string;
  /** The question, or what the agent waits for. */
  detail: string | null;
  /** Unix milliseconds. Null if it began before the app started. */
  since: number | null;
  open: { kind: string; params: Record<string, unknown> };
}

export interface Snapshot {
  items: Item[];
  errors: string[];
}

export const SECTIONS = [
  ["answer", "내 답을 기다려요"],
  ["done", "끝났어요 · 아직 안 봄"],
  ["working", "진행 중"],
  ["waiting", "대기"],
] as const;

/** The one that waits longest comes first. */
export function sectionsOf(items: Item[], seen: ReadonlySet<string>) {
  return SECTIONS.map(([turn, title]) => ({
    turn,
    title,
    items: items
      .filter((item) => item.turn === turn && !(turn === "done" && seen.has(item.id)))
      .sort((a, b) => (a.since ?? 0) - (b.since ?? 0)),
  })).filter((section) => section.items.length > 0);
}

/** Runs are not listed while Evoroute is stopped, so what was seen of them is kept for a while. */
const KEPT_RUNS = 200;

/** Adds the finished work shown in the given terminals and runs, and forgets what is no longer reported. */
export function seenAfter(
  seen: ReadonlySet<string>,
  snapshot: Snapshot,
  shownPlaces: Iterable<string>,
): Set<string> {
  const shown = new Set(shownPlaces);
  const next = new Set([...seen].filter((id) => id.startsWith("run:")).slice(-KEPT_RUNS));
  for (const { id, turn, open } of snapshot.items) {
    const { terminal, run, selected } = open.params;
    const isShown = shown.has(String(terminal ?? run ?? selected));
    if (turn === "done" && (seen.has(id) || isShown)) next.add(id);
  }
  // A source that failed reports nothing, which does not make its items new again.
  if (snapshot.errors.length > 0) seen.forEach((id) => next.add(id));
  return next;
}

export function elapsed(since: number | null, now: number): string {
  if (since === null) return "";
  const minutes = Math.floor((now - since) / 60_000);
  if (minutes < 1) return "방금";
  if (minutes < 60) return `${minutes}분`;
  const hours = Math.floor(minutes / 60);
  return hours < 24 ? `${hours}시간` : `${Math.floor(hours / 24)}일`;
}
