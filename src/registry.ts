import type { PaneDefinition } from "./pane.ts";

const files = import.meta.glob<PaneDefinition>("./panes/*.tsx", { eager: true, import: "default" });

export const PANES = new Map(
  Object.entries(files).map(([path, pane]) => [path.slice("./panes/".length, -".tsx".length), pane]),
);
