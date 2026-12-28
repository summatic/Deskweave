import MarkdownIt from "markdown-it";

/** What Korean puts right after a word. In `https://e.com/1을` it is not part of the address. */
const PARTICLE =
  /(?<=[\x21-\x7e])(?:은|는|이|가|을|를|의|에|에는|에도|에서|에서는|에서도|로|으로|로는|으로는|로도|으로도|와|과|랑|이랑|도|만|나|이나|까지|부터|처럼|보다|란|이란|라고|이라고|라는|이라는|고|이고|며|이며|인데|입니다|이에요|예요|이다)$/;

const withoutParticle = (address: string) => {
  const word = address.replace(PARTICLE, "");
  return word === address ? address : word.replace(/["'*`,.:;!?]+$/, "");
};

function prepare(markdown: InstanceType<typeof MarkdownIt>) {
  // The app opens only https, and what cannot be opened must not look like a link.
  markdown.validateLink = (url) => /^https:\/\//i.test(url);

  const { linkify } = markdown;
  // Names of files such as README.md would become addresses.
  linkify.set({ fuzzyLink: false, fuzzyEmail: false });
  type Match = NonNullable<ReturnType<typeof linkify.matchAtStart>>;
  const trim = (match: Match): Match => {
    const url = withoutParticle(match.url);
    const cut = match.url.length - url.length;
    if (cut === 0) return match;
    return Object.assign(match, { url, text: match.text.slice(0, -cut), raw: match.raw.slice(0, -cut), lastIndex: match.lastIndex - cut });
  };
  const match = linkify.match.bind(linkify);
  const matchAtStart = linkify.matchAtStart.bind(linkify);
  linkify.match = (text) => match(text)?.map(trim) ?? null;
  linkify.matchAtStart = (text) => {
    const found = matchAtStart(text);
    return found && trim(found);
  };

  // Markdown takes the line after a quote as a part of it. In a chat that line is the answer to the quote.
  markdown.block.ruler.before("paragraph", "quote_end", (state, _start, _end, silent) => silent && state.parentType === "blockquote", { alt: ["blockquote"] });

  // The words of a link can name another address than the one it leads to.
  markdown.renderer.rules.link_open = (tokens, index, options, _env, renderer) => {
    const token = tokens[index]!;
    token.attrSet("title", markdown.normalizeLinkText(String(token.attrGet("href"))));
    return renderer.renderToken(tokens, index, options);
  };
  return markdown;
}

// With `html: false` the output holds only tags markdown-it makes.
const written = prepare(new MarkdownIt({ html: false, linkify: true, breaks: true }));
const { escapeHtml } = written.utils;

// The app loads nothing from the network, so an image becomes a link to it.
written.renderer.rules.image = (tokens, index, options, env, renderer) => {
  const token = tokens[index]!;
  const src = escapeHtml(String(token.attrGet("src")));
  return `<a href="${src}" title="${src}">${escapeHtml(renderer.renderInlineAsText(token.children ?? [], options, env)) || src}</a>`;
};

// Markdown does not end `**"말"**은`, because no space follows. Korean writes its particles without one.
const HANGUL = /[\u3131-\u318e\uac00-\ud7a3]/;
written.inline.State = class extends written.inline.State {
  override scanDelims(start: number, canSplitWord: boolean) {
    const found = super.scanDelims(start, canSplitWord);
    const before = this.src[start - 1] ?? " ";
    const after = this.src[start + found.length] ?? " ";
    if (this.src[start] === "_") return found;
    return {
      ...found,
      can_open: found.can_open || (HANGUL.test(before) && !/\s/.test(after)),
      can_close: found.can_close || (HANGUL.test(after) && !/\s/.test(before)),
    };
  }
};

/** Only quotes, code and addresses, so that everything else stays as it was typed. */
const typed = prepare(new MarkdownIt("zero", { linkify: true })).enable(["blockquote", "fence", "backticks", "linkify"]);

/** What an agent wrote in Markdown, or with `asTyped` what the user typed, as HTML that is safe to show. */
export const proseHtml = (text: string, asTyped = false): string => (asTyped ? typed : written).render(text);
