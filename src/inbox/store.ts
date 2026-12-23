import { invoke } from "@tauri-apps/api/core";
import { getCurrentWebviewWindow } from "@tauri-apps/api/webviewWindow";
import { useEffect, useSyncExternalStore } from "react";
import { type Item, seenAfter, type Snapshot, withoutTasks } from "./items.ts";

interface Inbox extends Snapshot {
  /** IDs of finished work that the user has looked at. */
  seen: ReadonlySet<string>;
}

let inbox: Inbox = { items: [], errors: [], seen: new Set() };
/** How many panes show each terminal or run. */
const shown = new Map<string, number>();
const listeners = new Set<() => void>();
/** Both windows share the storage, so each has its own key. */
const key = () => `seen:${getCurrentWebviewWindow().label}`;

function update(snapshot: Snapshot, looked: Iterable<string> = []): void {
  const places = document.hasFocus() ? shown.keys() : [];
  const seen = seenAfter(new Set([...inbox.seen, ...looked]), snapshot, places);
  localStorage.setItem(key(), JSON.stringify([...seen]));
  inbox = { ...snapshot, seen };
  listeners.forEach((listener) => listener());
}

/** Returns everything that the core reports, with the tasks. */
async function refresh(): Promise<Item[]> {
  try {
    const snapshot = await invoke<Snapshot>("attention");
    update(withoutTasks(snapshot));
    return snapshot.items;
  } catch (error) {
    update({ items: inbox.items, errors: [String(error)] });
    return inbox.items;
  }
}

/** `onOpen` is called when the user clicks a notification. */
export function startInbox(onOpen: (item: Item) => void): () => void {
  inbox = { ...inbox, seen: new Set(JSON.parse(localStorage.getItem(key()) ?? "[]")) };
  const view = getCurrentWebviewWindow();
  const stops = [
    view.listen("attention", refresh),
    view.listen<string>("attention-open", async ({ payload }) => {
      const items = await refresh();
      const item = items.find((item) => item.id === payload);
      if (item) onOpen(item);
    }),
  ];
  const onFocus = () => update(inbox);
  window.addEventListener("focus", onFocus);
  Promise.all(stops).then(refresh);
  return () => {
    window.removeEventListener("focus", onFocus);
    stops.forEach((stop) => stop.then((stop) => stop()));
  };
}

export const markSeen = (item: Item) => update(inbox, [item.id]);

/** Finished work counts as seen while its terminal or run is on the screen. */
export function useShown(place: string | undefined, visible: boolean): void {
  useEffect(() => {
    if (!place || !visible) return;
    shown.set(place, (shown.get(place) ?? 0) + 1);
    update(inbox);
    return () => {
      const left = shown.get(place)! - 1;
      if (left > 0) shown.set(place, left);
      else shown.delete(place);
    };
  }, [place, visible]);
}

export function useInbox(): Inbox {
  return useSyncExternalStore(
    (listener) => {
      listeners.add(listener);
      return () => listeners.delete(listener);
    },
    () => inbox,
  );
}
