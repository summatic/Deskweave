import assert from "node:assert/strict";
import { test } from "node:test";
import { deviceKey, fit, type Input, InputQueue, pictureSize, readPicture, WheelFinger } from "../src/device/model.ts";

const touch = (x: number, down: boolean, moved = false): Input => ({ kind: "touch", x, y: 0, down, moved });
const text = (text: string): Input => ({ kind: "text", text });

test("the screen keeps its shape in any box, and small pictures are not asked for larger", () => {
  assert.deepEqual(fit([2560, 1600], 800, 800), [800, 500]);
  assert.deepEqual(fit([1080, 2400], 800, 800), [360, 800]);
  assert.deepEqual(pictureSize([2560, 1600], [800, 500], 2), [1600, 1000]);
  assert.deepEqual(pictureSize([2560, 1600], [1200, 750], 2), [1600, 1000]);
  assert.deepEqual(pictureSize([540, 1200], [540, 1200], 2), [540, 1200]);
});

test("a picture is read as the app writes it, and an empty answer is none", () => {
  const bytes = new Uint8Array(12 + 8);
  new DataView(bytes.buffer).setUint32(0, 7, true);
  new DataView(bytes.buffer).setUint32(4, 2, true);
  new DataView(bytes.buffer).setUint32(8, 1, true);
  bytes[12] = 9;
  const picture = readPicture(bytes.buffer)!;
  assert.deepEqual([picture.number, picture.width, picture.height, picture.pixels.length, picture.pixels[0]], [7, 2, 1, 8, 9]);
  assert.equal(readPicture(new ArrayBuffer(0)), null);
});

test("waiting moves and texts are joined, and the start and end of a touch stay", async () => {
  const sent: Input[] = [];
  let release = () => {};
  const first = new Promise<void>((resolve) => (release = resolve));
  const queue = new InputQueue(async (input) => {
    sent.push(input);
    if (sent.length === 1) await first;
  });
  const inputs = [touch(0, true), touch(0.1, true, true), touch(0.2, true, true), touch(0.2, false)];
  for (const input of [...inputs, text("안"), text("녕"), { kind: "key", key: "Enter" } as const, text("!")]) queue.push(input);
  assert.equal(sent.length, 1);
  release();
  await new Promise((resolve) => setTimeout(resolve));
  assert.deepEqual(sent, [inputs[0], inputs[2], inputs[3], text("안녕"), { kind: "key", key: "Enter" }, text("!")]);
});

test("scrolling down moves a finger up, and it is lifted at the edge", () => {
  const sent: Input[] = [];
  const finger = new WheelFinger((input) => sent.push(input));
  const seen = () => sent.splice(0).map((input) => input.kind === "touch" && [input.y, input.down]);
  finger.scroll(0.5, 0.5, 0, 0.25);
  assert.deepEqual(seen(), [[0.5, true], [0.25, true]]);
  finger.scroll(0.5, 0.5, 0, 0.25);
  assert.deepEqual(seen(), [[0, true], [0, false]]);
  finger.scroll(0.5, 0.5, 0, -0.25);
  finger.end();
  finger.end();
  assert.deepEqual(seen(), [[0.5, true], [0.75, true], [0.75, false]]);
});

test("only keys that the device has are passed on", () => {
  assert.equal(deviceKey("Escape"), "GoBack");
  assert.equal(deviceKey("a"), undefined);
  assert.equal(deviceKey("toString"), undefined);
});
