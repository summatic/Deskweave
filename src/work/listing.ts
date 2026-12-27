import { invoke } from "@tauri-apps/api/core";
import { useSyncExternalStore } from "react";
import type { Workflow } from "../workflows/model.ts";
import type { Listed, WorkItem } from "./items.ts";

/** How the user wants the items of the work list to be shown, as src-tauri/src/history.rs keeps it. */
let listing: Listed[] = [];
const listeners = new Set<() => void>();

export async function loadListing(): Promise<void> {
  listing = await invoke<Listed[]>("work_listing");
  listeners.forEach((listener) => listener());
}

export function useListing(): Listed[] {
  return useSyncExternalStore(
    (listener) => {
      listeners.add(listener);
      return () => listeners.delete(listener);
    },
    () => listing,
  );
}

/** Tells an open workflow pane, whose unsaved draft has the name too. */
export const WORKFLOW_RENAMED = "deskweave-workflow-renamed";
/** Tells it that the models of the difficulties were changed in the settings. */
export const LEVELS_CHANGED = "deskweave-levels-changed";

/** An empty name brings the first one back. A workflow has only one name, which is changed itself. */
export async function renameWork({ key, open }: WorkItem, name: string): Promise<void> {
  if (!key.startsWith("workflow:")) {
    await invoke("work_rename", { item: key, name });
    return loadListing();
  }
  if (!name.trim()) return;
  const id = String((open.params as { workflow: string }).workflow);
  const { workflows } = await invoke<{ workflows: Workflow[] }>("workflow_library");
  const workflow = workflows.find((other) => other.id === id);
  if (!workflow) throw "이미 지워진 워크플로우입니다.";
  const renamed = { ...workflow, name: name.trim() };
  await invoke("workflow_save", { workflow: renamed });
  window.dispatchEvent(new CustomEvent(WORKFLOW_RENAMED, { detail: renamed }));
}

/** Stops what is still going on in it, except in a terminal. Resolves once that was asked for, with false if it stands still already. */
export async function stopWork({ key, open }: WorkItem): Promise<boolean> {
  const id = key.slice(key.indexOf(":") + 1);
  if (key.startsWith("task:")) {
    await invoke("task_cancel", { task: id });
    return true;
  }
  if (key.startsWith("mission:")) {
    await invoke("evoroute_cancel", { id });
    return true;
  }
  if (key.startsWith("golden:")) {
    await invoke("golden_stop", { bot: (open.params as { bot: string }).bot, id });
    return true;
  }
  const { run } = open.params as { run: string };
  const { mission } = await invoke<{ mission: { id: string; status: string } }>("workflow_run_detail", { id: run });
  // Its last part has ended, and the next one starts only if the user wants it.
  if (mission.status === "held") return false;
  await invoke("evoroute_cancel", { id: mission.id });
  return true;
}

/** Takes the item off the list. Only a terminal is really ended. Files and records stay. */
export async function removeWork(item: WorkItem): Promise<void> {
  if (item.kind === "session") {
    await invoke("close_terminal", { ...item.open.params, force: true });
    return;
  }
  if (item.state === "running" || item.state === "waiting") await stopWork(item);
  await invoke("work_hide", { item: item.key, title: item.title });
  await loadListing();
}

export async function restoreWork(key: string): Promise<void> {
  await invoke("work_show", { item: key });
  await loadListing();
}
