import assert from "node:assert/strict";
import { test } from "node:test";
import { clockText, minutesOf, sizeText } from "../src/settings/preferences.ts";

test("times go to a time field and back", () => {
  for (const [minutes, text] of [[0, "00:00"], [485, "08:05"], [1439, "23:59"]] as const) {
    assert.equal(clockText(minutes), text);
    assert.equal(minutesOf(text), minutes);
  }
  assert.equal(minutesOf(""), null);
});

test("sizes use the Mac's units", () => {
  assert.deepEqual([0, 4096, 12_400_000, 2_340_000_000].map(sizeText), ["0KB", "5KB", "12MB", "2.3GB"]);
});
