import { invoke } from "@tauri-apps/api/core";
import { useState } from "react";
import { usePolling } from "../polling.ts";
import type { State } from "../states.ts";
import { phaseOf, type RunDetail } from "../workflows/model.ts";
import { progressText } from "./model.ts";
import "../state.css";

const REFRESH_MS = 5000;

/** How far the workflow of a task is. Shows `fallback` until that is known. */
export function TaskProgress({ run, fallback }: { run: string; fallback: string }) {
  const [nodes, setNodes] = useState<{ id: string; name: string; state: State }[]>([]);
  usePolling(
    true,
    run,
    async (isCurrent) => {
      try {
        const { graph, steps, mission } = await invoke<RunDetail>("workflow_run_detail", { id: run });
        if (!isCurrent()) return;
        const stateOf = (id: string) => phaseOf(steps.find(({ step_id }) => step_id === id) ?? { status: "pending" }, mission);
        setNodes(graph.nodes.map(({ id, name }) => ({ id, name, state: stateOf(id) })));
      } catch {
        // The desk itself waits for Evoroute and tells when it gives up.
      }
    },
    REFRESH_MS,
  );
  if (nodes.length === 0) return <p>{fallback}</p>;
  return (
    <>
      <div className="progress" aria-hidden="true">
        {nodes.map(({ id, state }) => (
          <span key={id} data-state={state} />
        ))}
      </div>
      <p>{progressText(nodes)}</p>
    </>
  );
}
