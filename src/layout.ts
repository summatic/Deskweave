import { invoke } from "@tauri-apps/api/core";
import type { SerializedDockview } from "dockview-react";

export interface Profile {
  id: string;
  name: string;
  /** Null until the profile is first shown. */
  panes: SerializedDockview | null;
}

export interface Layout {
  active: string;
  profiles: Profile[];
}

/** What a dockview panel of this app carries, and so what the saved layout holds for each pane. */
export interface PaneState {
  kind: string;
  params: object;
}

export function newId(): string {
  return Date.now().toString(36) + Math.random().toString(36).slice(2, 8);
}

export function newProfile(name: string): Profile {
  return { id: newId(), name, panes: null };
}

export function defaultLayout(): Layout {
  const profile = newProfile("기본");
  return { active: profile.id, profiles: [profile] };
}

export function panesOf(profile: Profile): PaneState[] {
  return Object.values(profile.panes?.panels ?? {}).map((panel) => panel.params as PaneState);
}

/** Whether a pane shows what `params` asks for. A pane may carry more than that. */
export function shows(pane: PaneState, kind: string, params: object): boolean {
  const own = pane.params as Record<string, unknown>;
  return pane.kind === kind && Object.entries(params).every(([name, value]) => own[name] === value);
}

/** The profile that has such a pane, the active one if it does. */
export function profileShowing(layout: Layout, kind: string, params: object): Profile | undefined {
  const active = layout.profiles.filter((profile) => profile.id === layout.active);
  return [...active, ...layout.profiles].find((profile) =>
    panesOf(profile).some((pane) => shows(pane, kind, params)),
  );
}

export function withoutProfile(layout: Layout, id: string): Layout {
  const index = layout.profiles.findIndex((profile) => profile.id === id);
  const profiles = layout.profiles.filter((profile) => profile.id !== id);
  if (index < 0 || profiles.length === 0) return layout;
  const neighbour = profiles[Math.min(index, profiles.length - 1)];
  return { active: layout.active === id ? neighbour.id : layout.active, profiles };
}

export const loadLayout = () => invoke<Layout | null>("load_layout");
export const saveLayout = (layout: Layout) => invoke<void>("save_layout", { layout });
