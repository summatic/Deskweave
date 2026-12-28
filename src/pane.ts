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
  /** False behind another tab or in a folded part of the window. Pause polling then. */
  visible: boolean;
  /** True for the one pane that the user is working in. */
  active: boolean;
  /** Empty when the pane is first opened from the menu. */
  params: Partial<Params>;
  setParams(change: Partial<Params>): void;
  setTitle(title: string): void;
  /** What can be done with the pane, for the menu of its tab. */
  setActions(actions: PaneAction[]): void;
  /** Shows another pane with these params, in a new tab if none fits. `kind` is its file name in src/panes. */
  open(kind: string, params?: object): void;
  /** Shows a message at the top of the window. An empty string hides it. */
  notify(message: string): void;
}

export interface PaneAction {
  label: string;
  /** Explains it, if the label does not say enough. */
  title?: string;
  run(): void;
}

export interface PaneDefinition<Params extends object = object> {
  title: string;
  /** The param that tells two panes of this kind apart. Without one, the window has a single pane of the kind. */
  key?: keyof Params & string;
  /** False if the pane shows nothing without params, so that only other parts of the app open it. */
  listed?: boolean;
  /** The pane can be moved and not closed, because the window is of no use without it. */
  stays?: true;
  component: ComponentType<PaneProps<Params>>;
  /** Called before the user's click closes the pane. What it returns is asked first. */
  beforeClose?(params: Partial<Params>): Promise<CloseQuestion | void>;
}

export interface CloseQuestion {
  text: string;
  /** Ends what the pane shows. The user can also close the pane alone. */
  endLabel: string;
  end(): Promise<void>;
}

/**
 * Registers a pane. To add one, create src/panes/<kind>.tsx whose default export is
 * `definePane({ title, component })`. The app finds the file by itself.
 *
 * The component fills its host, which has a definite height. It is unmounted when its tab or
 * the work area is closed, so anything worth keeping goes in `params` or in the core.
 */
export function definePane<Params extends object = object>(
  definition: PaneDefinition<Params>,
): PaneDefinition<Params> {
  return definition;
}
