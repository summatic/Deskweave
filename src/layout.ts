import { invoke } from "@tauri-apps/api/core";
import type { SerializedDockview } from "dockview-react";

/** What a dockview panel of this app carries, and so what the saved layout holds for each pane. */
export interface PaneState {
  kind: string;
  params: object;
  /** Only in a queue: the tab that comes from another zone. */
  id?: string;
}

/** A part of the window that holds panes as tabs and can be hidden. */
export interface Zone {
  open: boolean;
  /** In pixels: the height of the work zone under the centre, and the width of the side zone. The centre takes what is left. */
  size: number;
  panes: SerializedDockview | null;
  /** Panes to open or show as soon as the zone is on the screen. */
  queue: PaneState[];
}

export type ZoneName = "main" | "work" | "side";
export const ZONES: readonly ZoneName[] = ["main", "work", "side"];

/** Where the work zone lies, seen from the centre. */
export type Place = "bottom" | "left" | "right";

export interface WorkZone extends Zone {
  place: Place;
  /** In pixels, while it lies beside the centre. */
  width: number;
}

export interface Layout {
  version: 3;
  /** In the centre: the conversation. Without tabs it is not there, and the others take its room. */
  main: Zone;
  /** Workflows, terminals and everything else that is worked in. */
  work: WorkZone;
  /** At the right edge: what waits for the user, and documents. */
  side: Zone;
}

/** The kinds that open in the side zone until the user moves them, in the order of its tabs. */
export const SIDE_KINDS: readonly string[] = ["feedback", "artifacts", "brain"];

/** The conversation with the secretary. */
export const CHAT = "chat";

export const zoneOf = (kind: string): ZoneName =>
  kind === CHAT ? "main" : SIDE_KINDS.includes(kind) ? "side" : "work";

const newPane = (kind: string): PaneState => ({ kind, params: {} });

export function defaultLayout(): Layout {
  return {
    version: 3,
    main: { open: true, size: 0, panes: null, queue: [newPane(CHAT)] },
    work: { open: false, place: "bottom", size: 400, width: 480, panes: null, queue: [] },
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

/**
 * Whether `pane` is the one to use for what is asked. `key` is the param that tells two panes of the
 * kind apart. Terminals are the only kind that a new request always adds.
 */
export function fits(pane: PaneState, { kind, params }: PaneState, key?: string): boolean {
  if (pane.kind !== kind) return false;
  const wanted = key && (params as Record<string, unknown>)[key];
  if (wanted === undefined) return kind !== "terminal";
  return (pane.params as Record<string, unknown>)[key!] === wanted;
}

/** The zone that has a pane for what is asked, if any. The usual one comes first. */
export function holderOf(layout: Layout, wanted: PaneState, key?: string): ZoneName | undefined {
  return [zoneOf(wanted.kind), ...ZONES].find((name) => panesOf(layout[name]).some((pane) => fits(pane, wanted, key)));
}

/** Where what is asked is shown: where its pane is, because the user may have moved it, or else the usual zone. */
export const zoneFor = (layout: Layout, wanted: PaneState, key?: string): ZoneName =>
  holderOf(layout, wanted, key) ?? zoneOf(wanted.kind);

/** The zone that takes the room the others leave: the centre, or without it the next one that is open. */
export const fillingZone = (layout: Layout): ZoneName | undefined => ZONES.find((name) => layout[name].open);

/** Opens a zone and leaves it to that zone to show the pane. */
export function queued(layout: Layout, name: ZoneName, pane: PaneState): Layout {
  const zone = layout[name];
  return { ...layout, [name]: { ...zone, open: true, queue: [...zone.queue, pane] } };
}

export const opened = (layout: Layout, kind: string, params: object = {}): Layout =>
  queued(layout, zoneOf(kind), { kind, params });

/** Shows or hides a zone. One without tabs gets its usual first one, because an empty zone has nothing to use. */
export function toggled(layout: Layout, name: ZoneName): Layout {
  const zone = layout[name];
  if (!zone.open && panesOf(zone).length === 0) {
    const moved = [layout.main, layout.work].flatMap(panesOf).map(({ kind }) => kind);
    const kind = name === "work" ? "terminal" : (SIDE_KINDS.find((kind) => !moved.includes(kind)) ?? SIDE_KINDS[0]);
    return queued(layout, name, newPane(kind));
  }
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
  if (version === 3) {
    const { main, ...layout } = saved as Omit<Layout, "main" | "work"> & { main?: Zone; work: Zone & Partial<WorkZone> };
    const usual = defaultLayout();
    // Until the work zone could lie elsewhere, nothing was saved about it.
    const { place, width } = usual.work;
    const read: Layout = { ...layout, main: main ?? usual.main, work: { place, width, ...layout.work } };
    // Nor about the conversation, until it had a tab.
    return holderOf(read, newPane(CHAT)) ? read : queued(read, "main", newPane(CHAT));
  }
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
