import { parseAst } from "rolldown/parseAst";

/**
 * Finds the Korean that the source writes, and puts the English next to it. The source itself stays plain Korean,
 * so nobody has to mark a text to have it translated.
 */

/** English for each Korean text. `text @src/file.tsx` is for that file only, where one word means two things. */
export type Catalog = Record<string, string | null>;

export interface Found {
  key: string;
  line: number;
}

interface Node {
  type: string;
  start: number;
  end: number;
  [field: string]: any;
}

interface Edit {
  start: number;
  end: number;
  text: string;
}

/** Dates are written the Korean way by naming the language, so its name counts as Korean too. */
const KOREAN = /[가-힣]|^ko-KR$/;
/** These hold a value. Everything else of TypeScript is only about types. */
const TYPED = ["TSAsExpression", "TSSatisfiesExpression", "TSNonNullExpression"];
const RUNTIME = "/src/language.ts";

export function translated(code: string, file: string, catalog: Catalog): { code: string; found: Found[] } {
  const found: Found[] = [];
  const apply = (from: number, to: number, edits: Edit[]) => {
    let text = "";
    let at = from;
    for (const edit of edits) {
      text += code.slice(at, edit.start) + edit.text;
      at = edit.end;
    }
    return text + code.slice(at, to);
  };
  const inner = (node: Node) => apply(node.start, node.end, walk(node));
  const call = (name: string, key: string, at: number, values: Node[]) => {
    found.push({ key, line: code.slice(0, at).split("\n").length });
    const english = catalog[`${key} @${file}`] ?? catalog[key] ?? key;
    return `${name}(${[JSON.stringify(key), JSON.stringify(english), ...values.map(inner)].join(", ")})`;
  };

  function walk(node: Node): Edit[] {
    const edit = (text: string) => [{ start: node.start, end: node.end, text }];
    if (node.type.startsWith("TS") && !TYPED.includes(node.type)) return [];
    if (node.type === "ImportDeclaration" || node.type === "TaggedTemplateExpression") return [];
    if (node.type === "Literal") {
      return typeof node.value === "string" && KOREAN.test(node.value) ? edit(call("__say", node.value, node.start, [])) : [];
    }
    if (node.type === "TemplateLiteral") {
      const texts: string[] = node.quasis.map((part: Node) => part.value.cooked);
      if (!texts.some((text) => KOREAN.test(text))) return node.expressions.flatMap(walk);
      const key = texts.map((text, at) => (at ? `{${at - 1}}${text}` : text)).join("");
      return edit(call("__say", key, node.start, node.expressions));
    }
    if (node.type === "JSXAttribute") {
      const edits = node.value ? walk(node.value) : [];
      return node.value?.type === "Literal" ? edits.map((it) => ({ ...it, text: `{${it.text}}` })) : edits;
    }
    if (node.type === "JSXElement" || node.type === "JSXFragment") {
      const opening = node.type === "JSXElement" ? walk(node.openingElement) : [];
      return [...opening, ...children(node.children)];
    }
    const parts = Object.entries(node).flatMap(([field, value]) =>
      field === "key" && node.type === "Property" && !node.computed ? [] : value,
    );
    return parts
      .filter((part): part is Node => typeof part?.type === "string")
      .flatMap(walk)
      .sort((a, b) => a.start - b.start);
  }

  /** A sentence with values or marked words in it is one text, because English may want them in another order. */
  function children(all: Node[]): Edit[] {
    const parts = all.map((node) => ({ node, text: textOf(node) }));
    if (!parts.some(({ text }) => text !== undefined && KOREAN.test(text))) return all.flatMap(walk);
    // What only stands beside the sentence, such as an icon or a badge, stays out of it. A particle touches its word.
    const beside = (inward: (node: Node) => string) => ({ node, text }: (typeof parts)[number]) =>
      text === undefined ? isBeside(node) && /\s|[<{]/.test(inward(node)) : !text.trim();
    const first = parts.findIndex((part) => !beside((node) => code[node.end])(part));
    const last = parts.findLastIndex((part) => !beside((node) => code[node.start - 1])(part));
    const values: Node[] = [];
    const sentence = parts
      .slice(first, last + 1)
      .map(({ node, text }) => text ?? `{${values.push(node.type === "JSXExpressionContainer" ? node.expression : node) - 1}}`)
      .join("");
    const key = sentence.trim();
    const [before, after] = sentence.split(key).map((space) => (space ? '{" "}' : ""));
    const text = call(values.length ? "__sayAll" : "__say", key, parts[first].node.start, values);
    return [
      ...all.slice(0, first).flatMap(walk),
      { start: parts[first].node.start, end: parts[last].node.end, text: `${before}{${text}}${after}` },
      ...all.slice(last + 1).flatMap(walk),
    ];
  }

  const edits = walk(parseAst(code, { lang: file.endsWith("x") ? "tsx" : "ts" }) as unknown as Node);
  if (!edits.length) return { code, found };
  // On the first line, so that the lines keep their numbers.
  return { code: `import { say as __say, sayAll as __sayAll } from "${RUNTIME}";${apply(0, code.length, edits)}`, found };
}

const isBeside = (node: Node) =>
  node.type === "JSXElement" ||
  node.type === "JSXFragment" ||
  ["LogicalExpression", "ConditionalExpression", "CallExpression"].includes(node.expression.type);

/** What React shows for a child that is only text. Undefined for the others. */
function textOf(node: Node): string | undefined {
  if (node.type === "JSXExpressionContainer") {
    if (node.expression.type === "JSXEmptyExpression") return "";
    return typeof node.expression.value === "string" ? node.expression.value : undefined;
  }
  if (node.type !== "JSXText") return undefined;
  const lines: string[] = node.value.split("\n");
  return lines
    .map((line, at) => (at ? line.trimStart() : line))
    .map((line, at) => (at < lines.length - 1 ? line.trimEnd() : line))
    .filter(Boolean)
    .join(" ");
}

const escapes: Record<string, string> = { n: "\n", t: "\t", r: "\r", '"': '"', "\\": "\\", "0": "\0" };

/** The Korean in the strings of the core. Its tests at the end of each file do not count, nor texts of several lines, which agents read. */
export function coreStrings(rust: string): Found[] {
  const code = rust.split(/^#\[cfg\(test\)\]\nmod /m)[0];
  const tokens = /\/\/.*|r#"([^]*?)"#|"((?:[^"\\]|\\[^])*)"|'(?:[^'\\\n]|\\.)'/g;
  return [...code.matchAll(tokens)].flatMap((token) => {
    const [, raw, plain = ""] = token;
    const text = raw ?? plain.replace(/\\(?:\n\s*|(.))/g, (_, mark) => (mark ? (escapes[mark] ?? mark) : ""));
    if (!/[가-힣]/.test(text) || text.includes("\n")) return [];
    let values = 0;
    const key = text.replace(/\{\{|\}\}|\{[^{}]*\}/g, (part) => (part === "{{" ? "{" : part === "}}" ? "}" : `{${values++}}`));
    return [{ key, line: code.slice(0, token.index).split("\n").length }];
  });
}
