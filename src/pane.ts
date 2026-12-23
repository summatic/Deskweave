import type { ComponentType } from "react";

export interface SpaceInfo {
  id: string;
  title: string;
  root: string;
}

/**
 * What a pane gets from the app. `Params` has to be JSON, because it is saved with the layout.
 * The functions stay the same on every render.
 */
export interface PaneProps<Params extends object = object> {
  space: SpaceInfo;
  /** False behind another tab or in a folded right panel. Pause polling then. */
  visible: boolean;
  /** True for the one pane that the user is working in. */
  active: boolean;
  /** Empty when the pane is first opened from the menu. */
  params: Partial<Params>;
  setParams(change: Partial<Params>): void;
  setTitle(title: string): void;
  /** Opens another pane, or shows the one that already has these params. `kind` is its file name in src/panes. */
  open(kind: string, params?: object): void;
  /** Goes to the pane that already shows this, in any profile, or opens one. */
  reveal(kind: string, params: object): void;
  /** Shows a message at the top of the window. An empty string hides it. */
  notify(message: string): void;
}

export interface PaneDefinition<Params extends object = object> {
  title: string;
  /** Where a new pane opens. It can be dragged anywhere afterwards. */
  area: "main" | "side";
  component: ComponentType<PaneProps<Params>>;
  /** Cleans up after the user closes the pane for good. May return a message to show. */
  onClose?(params: Partial<Params>): Promise<string | void>;
}

/**
 * Registers a pane. To add one, create src/panes/<kind>.tsx whose default export is
 * `definePane({ title, area, component })`. The app finds the file by itself.
 *
 * The component fills its host, which has a definite height. It is unmounted when its tab is closed
 * or the profile changes, so anything worth keeping goes in `params` or in the core.
 */
export function definePane<Params extends object = object>(
  definition: PaneDefinition<Params>,
): PaneDefinition<Params> {
  return definition;
}
