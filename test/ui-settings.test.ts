import assert from "node:assert/strict";
import { test } from "node:test";
import { DEFAULTS, readSettings, sendsNow, terminalOptions } from "../src/ui-settings.ts";

test("saved settings keep what is usable and fill in the rest", () => {
  assert.deepEqual(readSettings(null), DEFAULTS);
  assert.deepEqual(readSettings("{"), DEFAULTS);
  assert.deepEqual(readSettings("null"), DEFAULTS);
  const saved = JSON.stringify({ hangulFix: false, terminalSize: 900, cursorStyle: "bar", copyOnSelect: "yes", old: 1 });
  assert.deepEqual(readSettings(saved), { ...DEFAULTS, hangulFix: false, cursorStyle: "bar" });
});

test("the user's font comes before the app's own and cannot break out of its quotes", () => {
  const font = (terminalFont: string) => terminalOptions({ ...DEFAULTS, terminalFont }).fontFamily;
  assert.match(font(""), /^Menlo, /);
  assert.match(font(' D2Coding" '), /^"D2Coding", Menlo, /);
});

test("Enter sends or begins a new line, as chosen", () => {
  const press = (keys: { shiftKey?: boolean; metaKey?: boolean }, enterSends: boolean) =>
    sendsNow({ key: "Enter", shiftKey: false, metaKey: false, ...keys }, enterSends);
  assert.deepEqual([press({}, true), press({ shiftKey: true }, true)], [true, false]);
  assert.deepEqual([press({}, false), press({ metaKey: true }, false)], [false, true]);
  assert.equal(sendsNow({ key: "a", shiftKey: false, metaKey: true }, false), false);
});
