import { invoke } from "@tauri-apps/api/core";
import { useState } from "react";
import type { MissionSummary } from "../panes/agents-model.ts";
import { usePolling } from "../polling.ts";
import type { Sources } from "./items.ts";

const REFRESH_MS = 5000;

export interface SlackState {
  enabled: boolean;
  team: string | null;
  channels: unknown[];
}

export interface Work extends Omit<Sources, "tasks" | "agents" | "listing"> {
  /** The documents of the window's second brain. */
  brain: Sources["documents"];
  slack: SlackState | null;
  /** Why the delegated work is not listed. Empty if it is. */
  engine: string;
  /** What else could not be read. */
  errors: string[];
  refresh(): void;
}

const NONE = { workflows: [], missions: [], terminals: [], documents: [], brain: [], slack: null, engine: "", errors: [] };

/** Reads the window's work every few seconds. It does not start Evoroute, which costs memory. */
export function useWork(): Work {
  const [work, setWork] = useState<Omit<Work, "refresh">>(NONE);
  const [asked, setAsked] = useState(0);

  usePolling(
    true,
    String(asked),
    async (isCurrent) => {
      if (document.hidden) return;
      const [library, missions, terminals, documents, brain, slack] = await Promise.allSettled([
        invoke<{ workflows: Sources["workflows"] }>("workflow_library"),
        invoke<{ missions: MissionSummary[] }>("evoroute_missions"),
        invoke<Sources["terminals"]>("list_terminals"),
        invoke<{ entries: Sources["documents"] }>("list_documents", { source: "artifacts" }),
        invoke<{ entries: Sources["documents"] }>("list_documents", { source: "brain" }),
        invoke<SlackState>("slack_settings"),
      ]);
      if (!isCurrent()) return;
      const failed = [library, terminals, documents, brain, slack].filter((result) => result.status === "rejected");
      setWork({
        workflows: valueOf(library)?.workflows ?? [],
        missions: valueOf(missions)?.missions ?? [],
        terminals: valueOf(terminals) ?? [],
        documents: valueOf(documents)?.entries ?? [],
        brain: valueOf(brain)?.entries ?? [],
        slack: valueOf(slack),
        engine: missions.status === "rejected" ? String(missions.reason) : "",
        errors: failed.map(({ reason }) => String(reason)),
      });
    },
    REFRESH_MS,
  );
  return { ...work, refresh: () => setAsked((count) => count + 1) };
}

function valueOf<T>(result: PromiseSettledResult<T>): T | null {
  return result.status === "fulfilled" ? result.value : null;
}
