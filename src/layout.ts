import { invoke } from "@tauri-apps/api/core";
import type { SerializedDockview } from "dockview-react";

/** What a dockview panel of this app carries, and so what the saved layout holds for each pane. */
export interface PaneState {
  kind: string;
  params: object;
}

/** A part of the window that holds panes as tabs and can be hidden. */
export interface Zone {
  open: boolean;
  /** In pixels: the height of the work zone and the width of the side zone. */
  size: number;
  panes: SerializedDockview | null;
  /** Panes to open or show as soon as the zone is on the screen. */
  queue: PaneState[];
}

export type ZoneName = "work" | "side";

export interface Layout {
  version: 3;
  /** Under the conversation: workflows, terminals and everything else that is worked in. */
  work: Zone;
  /** At the right: what waits for the user, and documents. */
  side: Zone;
}

/** The kinds that open in the side zone, in the order of its tabs. */
export const SIDE_KINDS: readonly string[] = ["feedback", "artifacts", "brain"];

export const zoneOf = (kind: string): ZoneName => (SIDE_KINDS.includes(kind) ? "side" : "work");

const newPane = (kind: string): PaneState => ({ kind, params: {} });

export function defaultLayout(): Layout {
  return {
    version: 3,
    work: { open: false, size: 400, panes: null, queue: [] },
    // Asked for once more at the end, so that the first tab is the one in front.
    side: { open: true, size: 420, panes: null, queue: [...SIDE_KINDS, SIDE_KINDS[0]].map(newPane) },
  };
}

export function panesOf({ panes, queue }: Pick<Zone, "panes" | "queue">): PaneState[] {
  return [...Object.values(panes?.panels ?? {}).map((panel) => panel.params as PaneState), ...queue];
}

/** The panes that can be seen while the zone is open: the front tab of each group. */
export function frontPanes({ panes, queue }: Pick<Zone, "panes" | "queue">): PaneState[] {
  if (!panes) return queue.slice(-1);
  const walk = ({ data }: SerializedDockview["grid"]["root"]): (string | undefined)[] =>
    Array.isArray(data) ? data.flatMap(walk) : [data.activeView];
  return walk(panes.grid.root).flatMap((id) => (id && panes.panels[id] ? [panes.panels[id].params as PaneState] : []));
}

/** Opens the pane's zone and leaves it to that zone to show the pane. */
export function opened(layout: Layout, kind: string, params: object = {}): Layout {
  const name = zoneOf(kind);
  const zone = layout[name];
  return { ...layout, [name]: { ...zone, open: true, queue: [...zone.queue, { kind, params }] } };
}

/** Shows or hides a zone. One without tabs gets its usual first one, because an empty zone has nothing to use. */
export function toggled(layout: Layout, name: ZoneName): Layout {
  const zone = layout[name];
  if (!zone.open && panesOf(zone).length === 0) return opened(layout, name === "work" ? "terminal" : SIDE_KINDS[0]);
  return { ...layout, [name]: { ...zone, open: !zone.open } };
}

/** Version 2 had a zone of its own for terminals, and a side panel without tabs. */
interface Version2 {
  version: 2;
  work: Zone;
  terminal: Zone;
  side?: { open: boolean };
}

/** Before that, there were profiles, each with its own panes. */
interface Version1 {
  profiles: Pick<Zone, "panes">[];
}

/**
 * Reads what was saved. Terminals of an older layout still run, so they all become tabs of the work
 * zone, and so do panes that showed something certain. Null if it is no layout.
 */
export function readLayout(saved: unknown): Layout | null {
  if (typeof saved !== "object" || saved === null) return null;
  const { version, profiles } = saved as { version?: number; profiles?: unknown };
  if (version === 3) return saved as Layout;
  if (version === 2) {
    const { work, terminal, side } = saved as Version2;
    const layout = withPanes([...panesOf(work), ...panesOf(terminal)]);
    return {
      ...layout,
      work: { ...layout.work, open: work.open || terminal.open, size: work.size },
      side: { ...layout.side, open: side?.open ?? true },
    };
  }
  if (!Array.isArray(profiles)) return null;
  return withPanes((saved as Version1).profiles.flatMap(({ panes }) => panesOf({ panes, queue: [] })));
}

function withPanes(panes: PaneState[]): Layout {
  const layout = defaultLayout();
  const moved = new Set<string>();
  for (const pane of panes) {
    const key = JSON.stringify([pane.kind, pane.params]);
    // The side zone has its tabs already.
    if (moved.has(key) || Object.keys(pane.params).length === 0 || zoneOf(pane.kind) === "side") continue;
    moved.add(key);
    layout.work.queue.push(pane);
  }
  return layout;
}

export async function loadLayout(): Promise<Layout> {
  const saved = await invoke<unknown>("load_layout");
  return readLayout(saved) ?? defaultLayout();
}

export const saveLayout = (layout: Layout) => invoke<void>("save_layout", { layout });
