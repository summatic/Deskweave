import { invoke } from "@tauri-apps/api/core";
import { useEffect, useSyncExternalStore } from "react";
import { type AgentName, type Model, MODELS } from "./model.ts";

type Models = Record<AgentName, Model[]>;

const FRESH_MS = 10 * 60_000;

let models: Models = MODELS;
let askedAt = -Infinity;
const listeners = new Set<() => void>();

/** Starts the agents' programs, so it is not done again for every list on the screen. */
async function refresh(): Promise<void> {
  if (performance.now() - askedAt < FRESH_MS) return;
  askedAt = performance.now();
  try {
    const read = await invoke<Models>("agent_models");
    const listed = (agent: AgentName) => (read[agent].length > 0 ? read[agent] : models[agent]);
    models = { claude: listed("claude"), codex: listed("codex"), agy: listed("agy") };
    listeners.forEach((listener) => listener());
  } catch {
    // The list that is shown already stays.
  }
}

/** What the agents of this window offer. Until they have answered, the list that came with the app. */
export function useModels(): Models {
  useEffect(() => void refresh(), []);
  return useSyncExternalStore(
    (listener) => {
      listeners.add(listener);
      return () => listeners.delete(listener);
    },
    () => models,
  );
}
