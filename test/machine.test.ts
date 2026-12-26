import assert from "node:assert/strict";
import { test } from "node:test";
import { hostOf, type MachineView, menuText, newTerminalOn, portOf } from "../src/machine/model.ts";
import { type Sources, terminalTitle, workItems } from "../src/work/items.ts";

test("a terminal says which machine it is on, unless it is this one", () => {
  assert.equal(terminalTitle("w1:p3"), "터미널 3");
  assert.equal(terminalTitle("me@studio.local/w1:p3"), "me@studio.local 터미널 3");
  assert.equal(terminalTitle(newTerminalOn("studio")), "studio 터미널");
  assert.equal(hostOf("w1:p3"), null);
});

test("delegated work says where it runs only if that is another machine", () => {
  const mission = { id: "m1", workflow_id: "deskweave-ask", status: "RUNNING", title: "a", created_at: 1, started_at: null, finished_at: null };
  const detail = (place: string | null) => {
    const sources = { tasks: [], workflows: [], missions: [mission], place, terminals: [], agents: [], documents: [], listing: [] };
    return workItems(sources as unknown as Sources)[0].detail;
  };
  assert.equal(detail("studio"), "맡긴 작업 · studio");
  assert.equal(detail(null), "맡긴 작업");
});

test("the menu names the machine while it is there", () => {
  const view = (state: MachineView["state"]) => ({ machine: { host: "studio", work: false, ports: [] }, state }) as unknown as MachineView;
  assert.deepEqual([null, view("connected"), view("lost")].map(menuText), ["연결 안 됨", "studio", "끊김"]);
});

test("only ports that a user's program can have are taken", () => {
  assert.deepEqual(["3000", " 65535 ", "80", "65536", "3000x", ""].map(portOf), [3000, 65535, null, null, null, null]);
});
