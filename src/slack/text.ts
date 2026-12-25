export type Piece =
  | { kind: "text" | "code" | "mention"; text: string }
  | { kind: "link"; text: string; url: string }
  | { kind: "bold" | "italic" | "strike"; children: Piece[] };

const STYLES = { "*": "bold", _: "italic", "~": "strike" } as const;

// Alternatives in order: code block, inline code, <link or mention>, styled text.
const MARKUP =
  /```\n?([\s\S]+?)\n?```|`([^`\n]+)`|<([^<>\n]+)>|(?<![\p{L}\p{N}])(\*\*?|_|~)(?=\S)([^\n]*?\S)\4(?![\p{L}\p{N}])/gu;

/** Splits Slack's message markup into pieces that can be shown without inserting any HTML. */
export function parseSlackText(source: string): Piece[] {
  const pieces: Piece[] = [];
  let end = 0;
  for (const match of source.matchAll(MARKUP)) {
    if (match.index > end) pieces.push({ kind: "text", text: decode(source.slice(end, match.index)) });
    end = match.index + match[0].length;
    const [, block, inline, reference, mark, styled] = match;
    if (reference !== undefined) pieces.push(parseReference(reference));
    else if (styled !== undefined) {
      pieces.push({ kind: STYLES[mark[0] as keyof typeof STYLES], children: parseSlackText(styled) });
    } else pieces.push({ kind: "code", text: decode(block ?? inline) });
  }
  if (end < source.length) pieces.push({ kind: "text", text: decode(source.slice(end)) });
  return pieces;
}

/** The words without their styles, for places that show them plain. */
export const plainText = (source: string): string => parseSlackText(source).map(wordsOf).join("");

const wordsOf = (piece: Piece): string => ("children" in piece ? piece.children.map(wordsOf).join("") : piece.text);

function parseReference(reference: string): Piece {
  const bar = reference.indexOf("|");
  const target = bar < 0 ? reference : reference.slice(0, bar);
  const label = decode(bar < 0 ? "" : reference.slice(bar + 1));
  switch (target[0]) {
    case "@":
      return { kind: "mention", text: `@${label || target.slice(1)}` };
    case "#":
      return { kind: "mention", text: `#${label || target.slice(1)}` };
    case "!": // <!here>, <!subteam^S1|@team>, <!date^…|fallback>
      return { kind: "mention", text: label || `@${target.slice(1)}` };
    default:
      return { kind: "link", text: label || decode(target), url: decode(target) };
  }
}

function decode(text: string): string {
  return text.replaceAll("&lt;", "<").replaceAll("&gt;", ">").replaceAll("&amp;", "&");
}
