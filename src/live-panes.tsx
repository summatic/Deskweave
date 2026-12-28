import type { DockviewApi, IDockviewPanel } from "dockview-react";
import { memo, useSyncExternalStore } from "react";
import { createPortal } from "react-dom";
import type { PaneState } from "./layout.ts";
import type { PaneAction, PaneProps } from "./pane.ts";
import { PANES } from "./registry.ts";

/** What only the zone that has the pane's tab can say about it. */
type Given = PaneState & Pick<PaneProps, "space" | "visible" | "active" | "notify" | "open">;

interface LivePane extends Pick<PaneProps, "setParams" | "setTitle" | "setActions"> {
  /** The pane is drawn in here, wherever its tab is. */
  element: HTMLDivElement;
  given: Given;
}

/**
 * The panes on the screen, by the id of their tab. They are drawn here and not in the zones, because a
 * component cannot go from one dockview to another: a tab that moved would lose what was typed in it.
 */
let panes: ReadonlyMap<string, LivePane> = new Map();
const listeners = new Set<() => void>();
/** The host that has each pane now. After a move, the old one may go only after the new one came. */
const owners = new Map<string, object>();
/** Tabs that left one zone and are not in the other one yet. */
const moving = new Set<string>();
const actions = new Map<string, PaneAction[]>();
const views = new Set<DockviewApi>();

function set(id: string, pane: LivePane | null): void {
  const next = new Map(panes);
  if (pane) next.set(id, pane);
  else next.delete(id);
  panes = next;
  listeners.forEach((listener) => listener());
}

/** Makes the tabs of a zone known. Returns what takes them back. */
export function addView(view: DockviewApi): () => void {
  views.add(view);
  return () => void views.delete(view);
}

export const viewOf = (id: string) => [...views].find((view) => view.id === id);
export const actionsOf = (id: string) => actions.get(id) ?? [];
const panelOf = (id: string): IDockviewPanel | undefined =>
  [...views].map((view) => view.getPanel(id)).find((panel) => panel !== undefined);

/** Keeps the pane while its tab goes to the other zone. */
export const keep = (id: string) => void moving.add(id);

/** Shows the pane in `host`. Returns what ends that, and the pane with it unless it moved on. */
export function settle(id: string, host: HTMLElement, given: Given): () => void {
  const owner = {};
  owners.set(id, owner);
  moving.delete(id);
  const pane = panes.get(id) ?? create(id, given);
  host.append(pane.element);
  set(id, { ...pane, given });
  return () => {
    if (owners.get(id) !== owner || moving.has(id)) return;
    owners.delete(id);
    actions.delete(id);
    set(id, null);
  };
}

/** Tells the pane what has changed around it. */
export function update(id: string, given: Given): void {
  const pane = panes.get(id);
  if (pane) set(id, { ...pane, given });
}

function create(id: string, given: Given): LivePane {
  const element = document.createElement("div");
  element.className = "pane-host";
  return {
    element,
    given,
    // They find the tab where it is by then.
    setParams(change) {
      const panel = panelOf(id);
      if (panel) panel.api.updateParameters({ params: { ...(panel.params as PaneState).params, ...change } });
    },
    setTitle: (title) => panelOf(id)?.api.setTitle(title),
    setActions: (list) => void actions.set(id, list),
  };
}

export function LivePanes() {
  const shown = useSyncExternalStore(
    (listener) => {
      listeners.add(listener);
      return () => listeners.delete(listener);
    },
    () => panes,
  );
  return [...shown].map(([id, pane]) => <Live key={id} pane={pane} />);
}

/** Drawn again only for its own changes, and not for those of the other panes. */
const Live = memo(function Live({ pane }: { pane: LivePane }) {
  const { element, given, setParams, setTitle, setActions } = pane;
  const { kind, ...props } = given;
  const definition = PANES.get(kind);
  return createPortal(
    definition ? (
      <definition.component {...props} setParams={setParams} setTitle={setTitle} setActions={setActions} />
    ) : (
      <p className="empty">이 버전에 없는 창입니다: {kind}</p>
    ),
    element,
  );
});
