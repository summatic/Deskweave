import MarkdownIt from "markdown-it";

export type Source = "brain" | "artifacts";

const SCHEME: Record<Source, string> = { brain: "brain:", artifacts: "artifact:" };

/** The address src-tauri/src/documents.rs serves this file at. */
export function documentUrl(source: Source, path: string): string {
  return `${SCHEME[source]}//localhost/${path.split("/").map(encodeURIComponent).join("/")}`;
}

export type LinkTarget = { kind: "document"; path: string } | { kind: "external"; url: string };

/** Where a link inside the document at `path` leads. Null if it is not a usable address. */
export function resolveLink(source: Source, path: string, href: string): LinkTarget | null {
  try {
    const url = new URL(href, documentUrl(source, path));
    return url.protocol === SCHEME[source]
      ? { kind: "document", path: decodeURIComponent(url.pathname.slice(1)) }
      : { kind: "external", url: url.href };
  } catch {
    return null;
  }
}

// Agents write these files too. With `html: false` the output holds only tags markdown-it makes.
const markdown = new MarkdownIt({ html: false, linkify: true });
const { escapeHtml } = markdown.utils;

markdown.renderer.rules.image = (tokens, index, options, env, renderer) => {
  const token = tokens[index]!;
  const src = String(token.attrGet("src") ?? "");
  const alt = escapeHtml(renderer.renderInlineAsText(token.children ?? [], options, env));
  if (src.startsWith("data:")) return `<img src="${escapeHtml(src)}" alt="${alt}">`;
  const { source, path } = env as { source: Source; path: string };
  const target = resolveLink(source, path, src);
  // The app loads nothing from the network, so an outside image becomes a link to it.
  if (target?.kind !== "document") return `<a href="${escapeHtml(src)}">${alt || escapeHtml(src)}</a>`;
  return `<img src="${escapeHtml(documentUrl(source, target.path))}" alt="${alt}">`;
};

// Which lines of the text a block comes from, so that the user can comment on it.
markdown.core.ruler.push("lines", ({ env, tokens }) => {
  if (!(env as { lines?: boolean }).lines) return;
  for (const token of tokens) {
    if (token.map && token.nesting >= 0) token.attrSet("data-lines", token.map.join("-"));
  }
});

const FRONT_MATTER = /^---\r?\n([\s\S]*?)\r?\n---[ \t]*(?:\r?\n|$)/;

/** With `lines`, each block says in `data-lines` which lines it comes from, from 0 and without the last one. */
export function renderMarkdown(source: Source, path: string, text: string, { lines = false } = {}): string {
  const properties = FRONT_MATTER.exec(text);
  const body = markdown.render(properties ? text.slice(properties[0].length) : text, { source, path, lines });
  return properties ? `<pre class="front-matter">${escapeHtml(properties[1]!)}</pre>${body}` : body;
}
