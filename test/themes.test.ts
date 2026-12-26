import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { test } from "node:test";
import { LOOKS, lookFor } from "../src/looks.ts";
import { stateColors, terminalColors, THEMES, themeFor } from "../src/themes.ts";

function luminance(hex: string): number {
  const [r, g, b] = [1, 3, 5].map((at) => {
    const value = Number.parseInt(hex.slice(at, at + 2), 16) / 255;
    return value <= 0.04045 ? value / 12.92 : ((value + 0.055) / 1.055) ** 2.4;
  });
  return 0.2126 * r + 0.7152 * g + 0.0722 * b;
}

function contrast(a: string, b: string): number {
  const [light, dark] = [luminance(a), luminance(b)].sort((x, y) => y - x);
  return (light + 0.05) / (dark + 0.05);
}

/** What CSS's color-mix does in sRGB. */
function mix(a: string, b: string, share: number): string {
  const channels = [1, 3, 5].map((at) => {
    const [x, y] = [a, b].map((hex) => Number.parseInt(hex.slice(at, at + 2), 16));
    return Math.round(x * share + y * (1 - share)).toString(16).padStart(2, "0");
  });
  return `#${channels.join("")}`;
}

const tokens = readFileSync(new URL("../src/design/tokens.css", import.meta.url), "utf8");
const glass = Number(tokens.match(/\[data-look="glass"\] \{\s+--ground: color-mix\(in srgb, var\(--chrome\) (\d+)%/)![1]) / 100;

for (const theme of THEMES) {
  const { name, colors, ansi } = theme;
  test(`${name} keeps text readable`, () => {
    for (const ground of ["bg", "chrome", "raised"] as const) {
      for (const ink of ["text", "muted", "personal", "work", "error"] as const) {
        const ratio = contrast(colors[ink], colors[ground]);
        // Muted and coloured text on a hovered row may be a little weaker.
        const least = ground === "raised" && ink !== "text" ? 3.5 : 4.5;
        assert.ok(ratio >= least, `${ink} on ${ground}: ${ratio.toFixed(2)}`);
      }
    }
  });

  test(`${name} stays readable on glass over the worst desktop`, () => {
    // As if macOS did not soften the desktop at all, which it does.
    const ground = mix(colors.chrome, theme.type === "dark" ? "#ffffff" : "#000000", glass);
    assert.ok(contrast(colors.text, ground) >= 4, `text: ${contrast(colors.text, ground).toFixed(2)}`);
    assert.ok(contrast(colors.muted, ground) >= 2.95, `muted: ${contrast(colors.muted, ground).toFixed(2)}`);
  });

  test(`${name} keeps the states readable and apart`, () => {
    const states = Object.values(stateColors(theme));
    assert.equal(new Set([...states, colors.error, colors.muted]).size, 5);
    for (const ink of states) {
      assert.ok(contrast(ink, colors.bg) >= 4.5 && contrast(ink, colors.chrome) >= 4.5, ink);
      assert.ok(contrast(ink, colors.raised) >= 3.5, ink);
    }
  });

  test(`${name} keeps changed lines readable`, () => {
    const [, red, green] = ansi.split(" ");
    for (const tint of [red, green]) {
      // The shares are those in src/design/tokens.css.
      assert.ok(contrast(colors.text, mix(tint, colors.bg, 0.14)) >= 4.5, `text on ${tint}`);
      for (const ground of [colors.bg, colors.raised]) {
        const ratio = contrast(mix(tint, colors.text, 0.45), ground);
        assert.ok(ratio >= 3.5, `${tint} on ${ground}: ${ratio.toFixed(2)}`);
      }
    }
  });

  test(`${name} has 16 terminal colours`, () => {
    assert.match(ansi, /^(#[0-9a-f]{6} ){15}#[0-9a-f]{6}$/);
    // Programs write comments and hints in bright black.
    assert.ok(contrast(ansi.split(" ")[8], colors.bg) >= 3);
  });
}

test("an unknown look gives the first", () => {
  assert.equal(lookFor(null), LOOKS[0]);
  assert.equal(lookFor("removed-look"), LOOKS[0]);
  assert.equal(lookFor("plain").id, "plain");
});

test("an unknown choice follows the system", () => {
  assert.equal(themeFor("system", true).type, "dark");
  assert.equal(themeFor("removed-theme", false).type, "light");
  assert.equal(themeFor("nord", false).id, "nord");
});

test("bright terminal colours get xterm's names", () => {
  const colors = terminalColors(THEMES[0], "#ffffff");
  assert.equal(colors.brightBlack, THEMES[0].ansi.split(" ")[8]);
});
