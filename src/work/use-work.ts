import { invoke } from "@tauri-apps/api/core";
import { createContext, useState } from "react";
import type { MissionSummary } from "../panes/agents-model.ts";
import type { MachineView } from "../machine/model.ts";
import { usePolling } from "../polling.ts";
import type { Settings } from "../slack/model.ts";
import type { Sources, WorkItem } from "./items.ts";

const REFRESH_MS = 5000;

export interface Work extends Omit<Sources, "tasks" | "agents" | "listing"> {
  slack: Settings | null;
  machine: MachineView | null;
  /** Why the delegated work is not listed. Empty if it is. */
  engine: string;
  /** What else could not be read. */
  errors: string[];
  refresh(): void;
}

/** The work list as it was last read, for panes that show a part of it. Reading stays in one place. */
export const WorkContext = createContext<{ items: WorkItem[]; engine: string; refresh(): void }>({ items: [], engine: "", refresh() {} });

const NONE = { workflows: [], missions: [], place: null, terminals: [], documents: [], slack: null, machine: null, engine: "", errors: [] };

/** Reads the window's work every few seconds. It does not start Evoroute, which costs memory. */
export function useWork(): Work {
  const [work, setWork] = useState<Omit<Work, "refresh">>(NONE);
  const [asked, setAsked] = useState(0);

  usePolling(
    true,
    String(asked),
    async (isCurrent) => {
      if (document.hidden) return;
      const [library, missions, terminals, documents, slack, machine] = await Promise.allSettled([
        invoke<{ workflows: Sources["workflows"] }>("workflow_library"),
        invoke<{ missions: MissionSummary[] }>("evoroute_missions"),
        invoke<Sources["terminals"]>("list_terminals"),
        invoke<{ entries: Sources["documents"] }>("list_documents", { source: "artifacts" }),
        invoke<Settings>("slack_settings"),
        invoke<MachineView>("machine_view"),
      ]);
      if (!isCurrent()) return;
      const failed = [library, terminals, documents, slack, machine].filter((result) => result.status === "rejected");
      const other = valueOf(machine)?.machine;
      setWork({
        workflows: valueOf(library)?.workflows ?? [],
        missions: valueOf(missions)?.missions ?? [],
        place: other?.work ? other.host : null,
        terminals: valueOf(terminals) ?? [],
        documents: valueOf(documents)?.entries ?? [],
        slack: valueOf(slack),
        machine: valueOf(machine),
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
