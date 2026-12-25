import assert from "node:assert/strict";
import { test } from "node:test";
import { follows } from "../src/days.ts";

const at = (time: string) => Date.parse(`2026-12-${time}`);

test("a name is shown again for somebody else, after a silence and on a new day", () => {
  const first = { by: "다라", at: at("25T14:00") };
  const next = (by: string, time: string) => follows(first, { by, at: at(time) });
  assert.deepEqual(follows(undefined, first), { newDay: true, goesOn: false });
  assert.deepEqual(next("다라", "25T14:04"), { newDay: false, goesOn: true });
  assert.deepEqual(next("마바", "25T14:04"), { newDay: false, goesOn: false });
  assert.deepEqual(next("다라", "25T14:05"), { newDay: false, goesOn: false });
  assert.deepEqual(follows({ by: "다라", at: at("25T23:59") }, { by: "다라", at: at("26T00:01") }), { newDay: true, goesOn: false });
});
