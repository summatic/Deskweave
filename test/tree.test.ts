import assert from "node:assert/strict";
import { test } from "node:test";
import { type Folder, foldersOf, nameOf, treeOf } from "../src/documents/tree.ts";

const entry = (path: string) => ({ path, modified_ms: 0 });
const lines = (folder: Folder, room = ""): string[] => [
  ...folder.folders.flatMap((inner) => [`${room}${nameOf(inner.path)}/ ${inner.count}`, ...lines(inner, `${room}  `)]),
  ...folder.documents.map(({ path }) => room + nameOf(path)),
];

test("documents stand in their folders, after the folders beside them", () => {
  const tree = treeOf(["집", "요리", "요리/찌개", "빈 폴더"], ["README.md", "요리/찌개/된장.md", "요리/10월.md", "요리/9월.md", "집/장보기.md"].map(entry));
  assert.deepEqual(lines(tree), [
    "빈 폴더/ 0",
    "요리/ 3",
    "  찌개/ 1",
    "    된장.md",
    "  9월.md",
    "  10월.md",
    "집/ 1",
    "  장보기.md",
    "README.md",
  ]);
});

test("a folder that is not named is made from the documents in it", () => {
  assert.deepEqual(lines(treeOf([], [entry("a/b/c.md")])), ["a/ 1", "  b/ 1", "    c.md"]);
});

test("a path keeps its spelling, and only the name shown is put together", () => {
  const path = "요리/찌개.md".normalize("NFD");
  const [folder] = treeOf([], [entry(path)]).folders;
  assert.equal(folder!.path, "요리".normalize("NFD"));
  assert.equal(nameOf(folder!.path), "요리");
  assert.deepEqual(foldersOf("a/b/c.md"), ["a", "a/b"]);
  assert.deepEqual(foldersOf("c.md"), []);
});
