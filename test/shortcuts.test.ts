import assert from "node:assert/strict";
import test from "node:test";
import { commandOf } from "../src/shortcuts.ts";

const press = (code: string, held: object = {}) =>
  commandOf({ code, metaKey: true, ctrlKey: false, altKey: false, shiftKey: false, ...held });

test("shift tells two commands on one key apart", () => {
  assert.deepEqual([press("KeyD"), press("KeyD", { shiftKey: true })], ["right", "below"]);
  assert.deepEqual([press("KeyJ"), press("KeyJ", { shiftKey: true })], ["work", "side"]);
});

test("keys that belong to the terminal or the text are left alone", () => {
  assert.equal(press("KeyW", { metaKey: false, ctrlKey: true }), undefined);
  assert.equal(press("Enter"), undefined);
  assert.equal(press("KeyC"), undefined);
  assert.equal(press("KeyT", { altKey: true }), undefined);
});
