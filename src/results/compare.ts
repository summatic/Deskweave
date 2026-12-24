/** Compares two versions of a result. No DOM here, so that the tests can check it. */

export interface Part {
  text: string;
  changed: boolean;
}

export type Block =
  /** Lines that both versions have. */
  | { kind: "same"; lines: string[] }
  /** One line. If it stands for a line of the other version, only the words that differ are `changed`. */
  | { kind: "removed" | "added"; parts: Part[] };

type Step = { kind: "same" | "removed" | "added"; text: string };

/** Two texts without any common part would need a table of this many cells. Beyond it, all counts as changed. */
const MOST_CELLS = 4_000_000;
/** How much of two lines has to be the same for one to be a new wording of the other. */
const ALIKE = 0.3;

/** The shortest way from `before` to `after`, removed ones first. */
function steps(before: string[], after: string[]): Step[] {
  let start = 0;
  while (start < before.length && start < after.length && before[start] === after[start]) start++;
  let tail = 0;
  const most = Math.min(before.length, after.length) - start;
  while (tail < most && before.at(-1 - tail) === after.at(-1 - tail)) tail++;

  const old = before.slice(start, before.length - tail);
  const next = after.slice(start, after.length - tail);
  const same = (texts: string[]) => texts.map((text): Step => ({ kind: "same", text }));
  return [...same(before.slice(0, start)), ...middle(old, next), ...same(before.slice(before.length - tail))];
}

function middle(old: string[], next: string[]): Step[] {
  const result: Step[] = [];
  let i = 0;
  let j = 0;
  if (old.length * next.length <= MOST_CELLS) {
    // common[i * width + j] is how much old[i..] and next[j..] have in common.
    const width = next.length + 1;
    const common = new Uint32Array((old.length + 1) * width);
    for (let i = old.length - 1; i >= 0; i--) {
      for (let j = next.length - 1; j >= 0; j--) {
        common[i * width + j] =
          old[i] === next[j]
            ? common[(i + 1) * width + j + 1]! + 1
            : Math.max(common[(i + 1) * width + j]!, common[i * width + j + 1]!);
      }
    }
    while (i < old.length && j < next.length) {
      if (old[i] === next[j]) {
        result.push({ kind: "same", text: old[i++]! });
        j++;
      } else if (common[(i + 1) * width + j]! >= common[i * width + j + 1]!) {
        result.push({ kind: "removed", text: old[i++]! });
      } else {
        result.push({ kind: "added", text: next[j++]! });
      }
    }
  }
  for (; i < old.length; i++) result.push({ kind: "removed", text: old[i]! });
  for (; j < next.length; j++) result.push({ kind: "added", text: next[j]! });
  return result;
}

// Numbers apart from letters, because Korean writes units and endings right after them.
const words = (line: string) => line.match(/\p{N}+|\p{L}+|\s+|./gu) ?? [];

/** The parts of both lines, or null if they have too little in common. */
function reworded(before: string, after: string): { removed: Part[]; added: Part[] } | null {
  const all = steps(words(before), words(after));
  const kept = all.reduce((sum, { kind, text }) => sum + (kind === "same" ? text.trim().length : 0), 0);
  if (kept < ALIKE * Math.max(before.trim().length, after.trim().length)) return null;
  const side = (skipped: Step["kind"]) => {
    const parts: Part[] = [];
    for (const { kind, text } of all) {
      if (kind === skipped) continue;
      const changed = kind !== "same";
      const last = parts.at(-1);
      if (last?.changed === changed) last.text += text;
      else parts.push({ text, changed });
    }
    return parts;
  };
  return { removed: side("added"), added: side("removed") };
}

export function compare(before: string, after: string): Block[] {
  const blocks: Block[] = [];
  let removed: string[] = [];
  let added: string[] = [];
  const whole = (text: string): Part[] => [{ text, changed: true }];
  const flush = () => {
    for (let at = 0; at < Math.max(removed.length, added.length); at++) {
      const [old, next] = [removed[at], added[at]];
      const pair = old !== undefined && next !== undefined ? reworded(old, next) : null;
      if (old !== undefined) blocks.push({ kind: "removed", parts: pair?.removed ?? whole(old) });
      if (next !== undefined) blocks.push({ kind: "added", parts: pair?.added ?? whole(next) });
    }
    removed = [];
    added = [];
  };
  for (const { kind, text } of steps(before.trimEnd().split("\n"), after.trimEnd().split("\n"))) {
    if (kind === "removed") removed.push(text);
    else if (kind === "added") added.push(text);
    else {
      flush();
      const last = blocks.at(-1);
      if (last?.kind === "same") last.lines.push(text);
      else blocks.push({ kind: "same", lines: [text] });
    }
  }
  flush();
  return blocks;
}
