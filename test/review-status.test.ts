import assert from "node:assert/strict";
import { test } from "node:test";
import { missionState, statusName } from "../src/panes/agents-model.ts";
import { phaseOf } from "../src/workflows/model.ts";

test("a result that needs approval waits for the user, and a rejected one has stopped", () => {
  assert.equal(phaseOf({ status: "waiting_review" }, { status: "waiting_review", finished_at: null }), "feedback");
  assert.equal(phaseOf({ status: "rejected" }, { status: "rejected", finished_at: 1 }), "failed");
  assert.equal(phaseOf({ status: "pending" }, { status: "rejected", finished_at: 1 }), "waiting");
  assert.equal(phaseOf({ status: "pending" }, { status: "canceled", finished_at: 1 }), "failed");
  assert.deepEqual(["waiting_review", "held", "paused", "rejected"].map(missionState), ["feedback", "waiting", "waiting", "failed"]);
  assert.equal(statusName("rejected"), "실패 · 반려함");
});
