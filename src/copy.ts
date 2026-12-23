/** Herdr redraws whole rows, so selected lines end in padding spaces that nobody typed. */
export function trimSelection(text: string): string {
  return text.replace(/[ \u00a0]+$/gm, "");
}

/** Herdr unwraps this and adds the markers back only if the program asked for them. */
export function asPaste(text: string): string {
  const body = text.replaceAll("\x1b[201~", "").replace(/\r?\n/g, "\r");
  return `\x1b[200~${body}\x1b[201~`;
}
