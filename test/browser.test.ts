import assert from "node:assert/strict";
import { test } from "node:test";
import { type BrowserView, stateText } from "../src/browser/model.ts";

test("one line says whether the browser is on and where the user signed in", () => {
  const view: BrowserView = { on: true, sites: [], asked: [], lightpanda: true, chrome: true, window: { state: "closed" }, problem: null };
  assert.equal(stateText({ ...view, on: false }), null);
  assert.equal(stateText(view), "켜짐");
  assert.equal(stateText({ ...view, sites: [{ host: "example.com", since: 0 }] }), "켜짐 · 로그인 1곳");
});
