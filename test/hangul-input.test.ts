import assert from "node:assert/strict";
import { test } from "node:test";
import { HangulInput } from "../src/hangul-input.ts";

function setup(enabled = true) {
  const host = new EventTarget();
  const log: string[] = [];
  let preview = "";
  new HangulInput(host, {
    send: (text) => log.push(text),
    preview: (text) => (preview = text),
    enabled: () => enabled,
  });
  // Stands in for xterm: it only sees events that were not stopped.
  const fire = (type: string, fields: object) => {
    const event = Object.assign(new Event(type, { cancelable: true }), fields);
    let stopped = false;
    event.stopPropagation = () => (stopped = true);
    host.dispatchEvent(event);
    return !stopped;
  };
  const input = (inputType: string, data: string | null) => {
    if (fire("input", { inputType, data })) log.push(`xterm:${inputType}:${data}`);
    fire("keydown", { key: "Process", keyCode: 229 });
  };
  const key = (name: string, keyCode: number) => fire("keydown", { key: name, keyCode });
  return { log, input, key, fire, preview: () => preview };
}

test("sends whole syllables from WebKit's insert and replace sequence", () => {
  const { log, input, key, preview } = setup();
  input("insertText", "ㅇ");
  input("insertReplacementText", "아");
  input("insertReplacementText", "안");
  assert.equal(preview(), "안");
  input("insertText", "ㄴ");
  input("insertReplacementText", "녀");
  input("insertReplacementText", "녕");
  key("Enter", 13);
  assert.deepEqual(log, ["안", "녕"]);
  assert.equal(preview(), "");
});

test("keeps the syllable that lost its final consonant to the next one", () => {
  const { log, input, key } = setup();
  input("insertText", "ㄱ");
  input("insertReplacementText", "가");
  input("insertReplacementText", "간");
  input("insertReplacementText", "가");
  input("insertText", "나");
  key("Enter", 13);
  assert.deepEqual(log, ["가", "나"]);
});

test("Shift inside a syllable does not split it", () => {
  const { log, input, key } = setup();
  input("insertText", "ㅎ");
  input("insertReplacementText", "해");
  key("Shift", 16);
  input("insertReplacementText", "했");
  key("Enter", 13);
  assert.deepEqual(log, ["했"]);
});

test("Backspace shrinks and then drops the held syllable", () => {
  const { log, input, key } = setup();
  input("insertText", "ㅎ");
  input("insertReplacementText", "하");
  input("insertReplacementText", "ㅎ");
  input("deleteContentBackward", null);
  key("Enter", 13);
  assert.deepEqual(log, []);
});

test("other text follows the held syllable", () => {
  const { log, input } = setup();
  input("insertText", "네");
  input("insertText", "!");
  assert.deepEqual(log, ["네", "xterm:insertText:!"]);
});

test("losing focus sends the held syllable", () => {
  const { log, input, fire } = setup();
  input("insertText", "네");
  fire("blur", {});
  assert.deepEqual(log, ["네"]);
});

test("leaves real composition events to xterm", () => {
  const { log, fire, input } = setup();
  fire("compositionstart", {});
  input("insertText", "한");
  assert.deepEqual(log, ["xterm:insertText:한"]);
});

test("does nothing when turned off", () => {
  const { log, input } = setup(false);
  input("insertText", "ㅇ");
  assert.deepEqual(log, ["xterm:insertText:ㅇ"]);
});
