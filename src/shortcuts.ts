/** What the keys do in the window. The titles of buttons and menus show the same ones. */
export type Command =
  | "settings"
  | "work"
  | "side"
  | "terminal"
  | "close"
  | "previous"
  | "next"
  | "right"
  | "below"
  | "large";

/** By place on the keyboard and not by letter, which is another one while Korean is typed. */
const KEYS: Record<Command, { code: string; shift?: true; shown: string }> = {
  settings: { code: "Comma", shown: "⌘," },
  work: { code: "KeyJ", shown: "⌘J" },
  side: { code: "KeyJ", shift: true, shown: "⇧⌘J" },
  terminal: { code: "KeyT", shown: "⌘T" },
  close: { code: "KeyW", shown: "⌘W" },
  previous: { code: "BracketLeft", shift: true, shown: "⇧⌘[" },
  next: { code: "BracketRight", shift: true, shown: "⇧⌘]" },
  right: { code: "KeyD", shown: "⌘D" },
  below: { code: "KeyD", shift: true, shown: "⇧⌘D" },
  large: { code: "Enter", shift: true, shown: "⇧⌘↩" },
};

type Keys = Pick<KeyboardEvent, "code" | "metaKey" | "ctrlKey" | "altKey" | "shiftKey">;

export function commandOf({ code, metaKey, ctrlKey, altKey, shiftKey }: Keys): Command | undefined {
  if (!metaKey || ctrlKey || altKey) return undefined;
  const found = Object.entries(KEYS).find(([, key]) => key.code === code && (key.shift ?? false) === shiftKey);
  return found?.[0] as Command | undefined;
}

export const keysOf = (command: Command) => KEYS[command].shown;
export const withKeys = (title: string, command: Command) => `${title} (${keysOf(command)})`;
