import assert from "node:assert/strict";
import { readdirSync, readFileSync } from "node:fs";
import { test } from "node:test";
import { stateColors, THEMES } from "../src/themes.ts";

const read = (path: string) => readFileSync(new URL(`../src/${path}`, import.meta.url), "utf8");
const files = readdirSync(new URL("../src", import.meta.url), { recursive: true, encoding: "utf8" });
const TOKENS = "design/tokens.css";
/** Comments keep their lines, so that a message names the right one. */
const uncommented = (css: string) => css.replace(/\/\*[^]*?\*\//g, (comment) => comment.replace(/[^\n]/g, " "));
const styles = files.filter((file) => file.endsWith(".css")).map((file) => ({ file, css: uncommented(read(file)) }));
const pages = files.filter((file) => /\.tsx?$/.test(file)).map((file) => ({ file, text: read(file) }));
const tokens = [...uncommented(read(TOKENS)).matchAll(/^ {2}--([\w-]+):/gm)].map(([, name]) => name);

/** Every place outside the tokens where the CSS matches. */
const found = (wrong: RegExp) =>
  styles
    .filter(({ file }) => file !== TOKENS)
    .flatMap(({ file, css }) => css.split("\n").flatMap((line, at) => (wrong.test(line) ? [`src/${file}:${at + 1} ${line.trim()}`] : [])));

test("colours come from the themes and the tokens", () => {
  assert.deepEqual(found(/#[0-9a-f]{3,8}\b(?=[^{]*;)|\b(rgb|hsl|hwb|lab|lch|oklab|oklch)a?\(|: *(white|black)\b/i), []);
  const inPages = pages.filter(({ file, text }) => file !== "themes.ts" && /["'`]#[0-9a-f]{3,8}["'`]/i.test(text));
  assert.deepEqual(inPages.map(({ file }) => file), []);
});

test("sizes of text come from the tokens", () => {
  // `em` is fine for headings in a document, whose size the user sets.
  assert.deepEqual(found(/\bfont(-size)?:[^;]*\d(px|rem|pt)\b/), []);
});

test("text, room, corners and controls keep to a few steps", () => {
  const steps = (start: string) =>
    [...uncommented(read(TOKENS)).matchAll(/^ {2}--([\w-]+): (\d+)px;/gm)].filter(([, name]) => name.startsWith(start)).map(([, , size]) => Number(size));
  assert.deepEqual(steps("font-"), [11, 13, 16, 20]);
  assert.deepEqual(steps("space-"), [4, 8, 12, 16, 24]);
  assert.deepEqual(steps("control"), [32, 24]);
  assert.deepEqual([...new Set(steps("radius-"))], [4, 8, 12]);
});

test("room around and between things comes from the tokens", () => {
  // The parts have measures of their own, and more than 24 pixels is where something stands, not its room.
  const wrong = found(/(^|[ ;{])(gap|(padding|margin)(-[a-z]+)*):(?!.*calc)[^;]*[ (]([2-9]|1\d|2[0-4])px/);
  assert.deepEqual(wrong.filter((place) => !place.startsWith("src/design/parts.css")), []);
});

test("corners come from the tokens", () => {
  // One or two pixels only take the edge off a mark.
  assert.deepEqual(found(/\bborder(-[a-z]+)*-radius:[^;]*\b([3-9]|\d\d+)px/), []);
});

test("what lies over the whole window has a named layer", () => {
  assert.deepEqual(found(/\bz-index: *\d\d/), []);
});

test("every variable that is used is set somewhere, and every token is used", () => {
  const all = [...styles.map(({ css }) => css), ...pages.map(({ text }) => text)].join("\n");
  const used = new Set([...all.matchAll(/var\(--([\w-]+)/g)].map(([, name]) => name));
  const set = new Set([...all.matchAll(/--([\w-]+)["']?\s*[:,]/g)].map(([, name]) => name));
  const fromTheme = [...Object.keys(THEMES[0].colors), ...Object.keys(stateColors(THEMES[0])).map((name) => `state-${name}`)];
  const known = new Set([...set, ...fromTheme]);
  assert.deepEqual([...used].filter((name) => !known.has(name)), []);
  assert.deepEqual(tokens.filter((name) => !used.has(name)), []);
});

test("the parts, and not the panes, say how a chosen or focused button looks", () => {
  assert.deepEqual(found(/color-mix\(/), []);
  const panes = styles.filter(({ file }) => !file.startsWith("design/"));
  const chosen = panes.flatMap(({ file, css }) =>
    [...css.matchAll(/([^{}]*\[aria-(?:pressed|current|expanded)[^{}]*)\{([^}]*)\}/g)]
      .filter(([, , body]) => /\b(background|border|outline)/.test(body))
      .map(([, selector]) => `${file} ${selector.trim()}`),
  );
  assert.deepEqual(chosen, []);
});

test("what is said at once because it went wrong looks like an error", () => {
  const plain = pages.flatMap(({ file, text }) =>
    [...text.matchAll(/<p\b[^>]*role="alert"[^>]*>/g)].filter(([tag]) => !/className="[^"]*\berror\b/.test(tag)).map(([tag]) => `${file} ${tag}`),
  );
  assert.deepEqual(plain, []);
});
