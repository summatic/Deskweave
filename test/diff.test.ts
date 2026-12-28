import assert from "node:assert/strict";
import { test } from "node:test";
import { lastRowOf, linesOf, parsePatch } from "../src/changes/diff.ts";

const HEADER = "diff --git a/a b/a\nindex 1..2 100644\n--- a/a\n+++ b/a\n";

test("rows carry the line numbers of both files", () => {
  const rows = parsePatch(`${HEADER}@@ -1,3 +1,3 @@\n one\n-two\n+2\n three\n@@ -9 +9,2 @@ fn main()\n nine\n+ten\n`);
  assert.deepEqual(rows, [
    { kind: "same", old: 1, new: 1, text: "one" },
    { kind: "removed", old: 2, text: "two" },
    { kind: "added", new: 2, text: "2" },
    { kind: "same", old: 3, new: 3, text: "three" },
    { kind: "gap", text: "fn main()" },
    { kind: "same", old: 9, new: 9, text: "nine" },
    { kind: "added", new: 10, text: "ten" },
  ]);
});

test("changed lines that look like a patch's own markers stay lines", () => {
  const rows = parsePatch(`${HEADER}@@ -1 +1,2 @@\n--- old\n+++ new\n+@@ -5 +5 @@\n\\ No newline at end of file\n`);
  assert.deepEqual(rows.map(({ kind, text }) => [kind, text]), [
    ["removed", "-- old"],
    ["added", "++ new"],
    ["added", "@@ -5 +5 @@"],
    ["note", "파일 끝에 줄바꿈 없음"],
  ]);
});

test("a patch without text has no rows", () => {
  assert.deepEqual(parsePatch("diff --git a/x b/x\nBinary files a/x and b/x differ\n"), []);
  assert.deepEqual(parsePatch("diff --git a/x b/x\nold mode 100644\nnew mode 100755\n"), []);
});

test("a comment names lines of one file, and stands under the last of them", () => {
  const rows = parsePatch(`${HEADER}@@ -1,3 +1,3 @@\n one\n-two\n+2\n three\n@@ -9 +9,2 @@\n nine\n+ten\n`);
  assert.deepEqual(linesOf(rows, 1, 1), { side: "old", from: 2, to: 2, passage: "-two" });
  assert.deepEqual(linesOf(rows, 0, 3), { side: "new", from: 1, to: 3, passage: " one\n-two\n+2\n three" });
  assert.equal(linesOf(rows, 3, 5), null);
  assert.equal(lastRowOf(rows, { side: "old", from: 2, to: 2 }), 1);
  assert.equal(lastRowOf(rows, { side: "new", from: 1, to: 3 }), 3);
});
