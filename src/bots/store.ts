import { invoke } from "@tauri-apps/api/core";
import { useEffect, useSyncExternalStore } from "react";
import type { Bot } from "./model.ts";

interface Bots {
  /** Null until they have been read. */
  bots: Bot[] | null;
  /** Files that could not be read, with the reason. */
  problems: string[];
}

let known: Bots = { bots: null, problems: [] };
const listeners = new Set<() => void>();

async function refresh(): Promise<void> {
  try {
    known = await invoke<Bots>("bots");
  } catch (error) {
    known = { bots: known.bots ?? [], problems: [String(error)] };
  }
  listeners.forEach((listener) => listener());
}

/** Returns why a workflow has not taken over the change, if one has not. */
export async function saveBot(bot: Bot): Promise<string | null> {
  const problem = await invoke<string | null>("bot_save", { bot });
  await refresh();
  return problem;
}

export async function deleteBot(id: string): Promise<void> {
  await invoke("bot_delete", { id });
  await refresh();
}

export async function pauseBot(id: string, paused: boolean): Promise<void> {
  await invoke("bot_pause", { id, paused });
  await refresh();
}

/** The window's bots. Read again when the window comes to the front, because their files can be edited. */
export function useBots(): Bots {
  useEffect(() => {
    void refresh();
    window.addEventListener("focus", refresh);
    return () => window.removeEventListener("focus", refresh);
  }, []);
  return useSyncExternalStore(
    (listener) => {
      listeners.add(listener);
      return () => listeners.delete(listener);
    },
    () => known,
  );
}
