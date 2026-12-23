import { invoke } from "@tauri-apps/api/core";
import type { SerializedDockview } from "dockview-react";

/** What a dockview panel of this app carries, and so what the saved layout holds for each pane. */
export interface PaneState {
  kind: string;
  params: object;
}

/** A part of the window that holds panes and can be folded. */
export interface Zone {
  open: boolean;
  /** Its height in pixels while it is open. */
  size: number;
  panes: SerializedDockview | null;
  /** Panes to open or show as soon as the zone is on the screen. */
  queue: PaneState[];
}

export type ZoneName = "work" | "terminal";

export type SideSection = "feedback" | "artifacts" | "brain";

/** The panel at the right that gathers what waits for the user and the documents. */
export interface Side {
  open: boolean;
  /** Its width in pixels. */
  size: number;
  folded: SideSection[];
}

export interface Layout {
  version: 2;
  /** Workflows, documents and everything else but terminals. */
  work: Zone;
  terminal: Zone;
  side: Side;
}

export function defaultLayout(): Layout {
  return {
    version: 2,
    work: { open: false, size: 400, panes: null, queue: [] },
    terminal: { open: false, size: 260, panes: null, queue: [] },
    side: { open: true, size: 320, folded: [] },
  };
}

export const zoneOf = (kind: string): ZoneName => (kind === "terminal" ? "terminal" : "work");

export function panesOf({ panes, queue }: Pick<Zone, "panes" | "queue">): PaneState[] {
  return [...Object.values(panes?.panels ?? {}).map((panel) => panel.params as PaneState), ...queue];
}

/** Opens the pane's zone and leaves it to that zone to show the pane. */
export function opened(layout: Layout, kind: string, params: object = {}): Layout {
  const name = zoneOf(kind);
  const zone = layout[name];
  return { ...layout, [name]: { ...zone, open: true, queue: [...zone.queue, { kind, params }] } };
}

/** Shows what waits for the user, also if that section was folded. */
export function showFeedback(layout: Layout): Layout {
  const folded = layout.side.folded.filter((section) => section !== "feedback");
  return { ...layout, side: { ...layout.side, open: true, folded } };
}

interface OldLayout {
  profiles: { panes: SerializedDockview | null }[];
}

/**
 * Reads what was saved. Layouts from before version 2 had profiles, each with its own panes. Their
 * terminals still run, so all of them move to the terminal zone, and panes that showed something
 * certain move to the work zone. Null if it is neither.
 */
export function readLayout(saved: unknown): Layout | null {
  if (typeof saved !== "object" || saved === null) return null;
  if ((saved as Layout).version === 2) {
    const { version, work, terminal, side = defaultLayout().side } = saved as Layout;
    return { version, work, terminal, side };
  }
  const { profiles } = saved as OldLayout;
  if (!Array.isArray(profiles)) return null;
  const layout = defaultLayout();
  const moved = new Set<string>();
  for (const pane of profiles.flatMap(({ panes }) => panesOf({ panes, queue: [] }))) {
    const key = JSON.stringify([pane.kind, pane.params]);
    if (moved.has(key) || Object.keys(pane.params).length === 0) continue;
    moved.add(key);
    layout[zoneOf(pane.kind)].queue.push(pane);
  }
  return layout;
}

export async function loadLayout(): Promise<Layout> {
  const saved = await invoke<unknown>("load_layout");
  return readLayout(saved) ?? defaultLayout();
}

export const saveLayout = (layout: Layout) => invoke<void>("save_layout", { layout });
