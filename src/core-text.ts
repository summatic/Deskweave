import english from "../locale/core.en.json" with { type: "json" };

/** What the core answers is Korean, also when the page is not. No DOM here, for the tests. */

const exact = new Map(Object.entries(english).flatMap(([korean, text]) => (text === null ? [] : [[korean, text] as const])));
/** Shorter ones would also match what the user or an agent wrote. */
const LEAST_LENGTH = 5;

interface Pattern {
  pattern: RegExp;
  text: string;
}

let patterns: Pattern[] | undefined;

function makePatterns(): Pattern[] {
  const lengthOf = (korean: string) => korean.replace(/\{\d+\}|\s/g, "").length;
  return [...exact]
    .filter(([korean]) => /\{\d+\}/.test(korean) && lengthOf(korean) >= LEAST_LENGTH)
    .sort(([a], [b]) => lengthOf(b) - lengthOf(a))
    .map(([korean, text]) => {
      const parts = korean.split(/\{\d+\}/).map((part) => part.replace(/[.*+?^${}()|[\]\\]/g, "\\$&"));
      return { pattern: new RegExp(`^${parts.join("([^]*?)")}$`), text };
    });
}

/** Puts values into a text. `{0|file|files}` is a word that follows the number. */
export const filled = (text: string, values: readonly unknown[]): string =>
  text.replace(/\{(\d+)(?:\|([^|{}]*)\|([^|{}]*))?\}/g, (_, at, one, many) =>
    one === undefined ? String(values[at]) : String(values[at]) === "1" ? one : many,
  );

/** The text as it is if the core did not write it. */
export function inEnglish(text: string): string {
  const known = exact.get(text);
  if (known !== undefined || !/[가-힣]/.test(text)) return known ?? text;
  patterns ??= makePatterns();
  for (const { pattern, text: english } of patterns) {
    const match = pattern.exec(text);
    // What was put in can come from the core too, such as the reason after a colon.
    if (match) return filled(english, match.slice(1).map(inEnglish));
  }
  return text;
}

/** Where an answer holds the core's own words. The other fields can be what the user or an agent wrote. */
const FIELDS = new Set(["problem", "problems", "reason", "error", "detail", "warnings"]);

export function answerInEnglish(value: unknown, own = false): unknown {
  if (typeof value === "string") return own ? inEnglish(value) : value;
  if (Array.isArray(value)) return value.map((part) => answerInEnglish(part, own));
  if (value === null || typeof value !== "object" || value instanceof ArrayBuffer || ArrayBuffer.isView(value)) return value;
  return Object.fromEntries(Object.entries(value).map(([name, part]) => [name, answerInEnglish(part, own || FIELDS.has(name))]));
}
