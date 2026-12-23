import assert from "node:assert/strict";
import { test } from "node:test";
import { asPaste, trimSelection } from "../src/copy.ts";
import { WheelLines } from "../src/wheel.ts";

test("copied lines lose padding but keep indentation and blank lines", () => {
  assert.equal(trimSelection("  안녕   \n\n끝  "), "  안녕\n\n끝");
});

test("pasted text cannot end the paste early", () => {
  assert.equal(asPaste("a\nb\x1b[201~c"), "\x1b[200~a\rbc\x1b[201~");
});

test("small trackpad movements add up to whole lines", () => {
  const wheel = new WheelLines();
  assert.equal(wheel.add(10, 0, 16, 24), 0);
  assert.equal(wheel.add(10, 0, 16, 24), 1);
  assert.equal(wheel.add(-10, 0, 16, 24), 0);
  assert.equal(wheel.add(3, 1, 16, 24), 3);
});
