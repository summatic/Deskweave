import assert from "node:assert/strict";
import test from "node:test";
import type { Task } from "../src/secretary/model.ts";
import { artifactRows, brainRows, findRows } from "../src/side/documents.ts";

const task = {
  id: "t4a3070854b3925b1",
  title: "가입 화면 고치기",
  updated: 5,
  result: { artifact: { title: "결과 보고", path: "결과 보고 t4a3070 v2.md" } },
} as Task;
const file = (path: string, modified_ms: number) => ({ path, modified_ms });

test("a lead's result is listed once, under its title, among the other files", () => {
  const files = [file("결과 보고 t4a3070 v1.md", 1), file("결과 보고 t4a3070 v2.md", 2), file("그림/표.html", 9)];
  assert.deepEqual(
    artifactRows([task, { ...task, id: "t1", result: null }], files).map(({ title, detail, path }) => [title, detail, path]),
    [
      ["표.html", "그림", "그림/표.html"],
      ["결과 보고", "가입 화면 고치기", "결과 보고 t4a3070 v2.md"],
    ],
  );
});

test("the last version stays listed while the next one is made", () => {
  const files = [file("결과 보고 t4a3070 v1.md", 1), file("결과 보고 t4a3070 v2.md", 2)];
  const rows = artifactRows([{ ...task, result: null }], files);
  assert.deepEqual(rows.map(({ path, task }) => [path, task]), [["결과 보고 t4a3070 v2.md", task.id]]);
});

test("documents are found by name, folder or task, however the Mac wrote the name", () => {
  const rows = brainRows([file("회의/첫 회의.md".normalize("NFD"), 1), file("계획.md", 2)]);
  assert.deepEqual(rows.map(({ title }) => title), ["계획.md", "첫 회의.md"]);
  assert.equal(findRows(rows, " 회의/ ").length, 1);
  assert.equal(findRows(artifactRows([task], []), "가입").length, 1);
});
