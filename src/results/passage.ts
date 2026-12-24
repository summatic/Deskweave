/** Finds the lines of a rendered text that a selection or a comment is about. See `lines` in markdown.ts. */

export interface Passage {
  start: number;
  end: number;
  passage: string;
}

function linesOf(block: Element): { start: number; end: number } {
  const [start, end] = block.getAttribute("data-lines")!.split("-").map(Number);
  return { start: start!, end: end! };
}

/** What the user selected in `article`, or null. */
export function selectedPassage(article: Element): Passage | null {
  const selection = window.getSelection();
  if (!selection || selection.isCollapsed || selection.rangeCount === 0) return null;
  const range = selection.getRangeAt(0);
  if (!article.contains(range.commonAncestorContainer)) return null;
  const passage = selection.toString().trim();
  // By its text, because a triple click also selects the empty beginning of the next paragraph.
  const walker = document.createTreeWalker(article, NodeFilter.SHOW_TEXT);
  let start = Infinity;
  let end = 0;
  while (walker.nextNode()) {
    const node = walker.currentNode as Text;
    if (!range.intersectsNode(node)) continue;
    const from = node === range.startContainer ? range.startOffset : 0;
    const to = node === range.endContainer ? range.endOffset : node.length;
    const block = node.data.slice(from, to).trim() && node.parentElement!.closest("[data-lines]");
    if (!block) continue;
    const lines = linesOf(block);
    start = Math.min(start, lines.start);
    end = Math.max(end, lines.end);
  }
  return passage && end > start ? { start, end, passage } : null;
}

/** The smallest blocks of `article` that these lines are in. */
export function blocksAt(article: Element, { start, end }: { start: number; end: number }): Element[] {
  const inside = [...article.querySelectorAll("[data-lines]")].filter((block) => {
    const lines = linesOf(block);
    return lines.start < end && lines.end > start;
  });
  return inside.filter((block) => !inside.some((other) => other !== block && block.contains(other)));
}
