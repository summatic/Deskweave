import { useSyncExternalStore } from "react";
import { CHAT, type PaneState } from "./layout.ts";

/** Stands for the conversation among the terminals. */
export const CHAT_OUTPUT = "chat";

/** Terminals that wrote something while they were out of sight. */
let unread: ReadonlySet<string> = new Set();
const listeners = new Set<() => void>();

function set(next: ReadonlySet<string>): void {
  unread = next;
  listeners.forEach((listener) => listener());
}

/** What the pane is called among them, if it can have new output. */
export const outputOf = ({ kind, params }: PaneState): string | undefined =>
  kind === CHAT ? CHAT_OUTPUT : kind === "terminal" ? (params as { terminal?: string }).terminal : undefined;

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
