import { useSyncExternalStore } from "react";

/** Terminals that wrote something while they were out of sight. */
let unread: ReadonlySet<string> = new Set();
const listeners = new Set<() => void>();

function set(next: ReadonlySet<string>): void {
  unread = next;
  listeners.forEach((listener) => listener());
}

export function markOutput(terminal: string): void {
  if (!unread.has(terminal)) set(new Set([...unread, terminal]));
}

export function markRead(terminal: string): void {
  if (unread.has(terminal)) set(new Set([...unread].filter((other) => other !== terminal)));
}

export function useUnreadTerminals(): ReadonlySet<string> {
  return useSyncExternalStore(
    (listener) => {
      listeners.add(listener);
      return () => listeners.delete(listener);
    },
    () => unread,
  );
}
