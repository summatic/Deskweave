import assert from "node:assert/strict";
import { test } from "node:test";
import { renderMarkdown } from "../src/documents/markdown.ts";
import { compare } from "../src/results/compare.ts";
import { latestResults, taskOfFile } from "../src/results/model.ts";
import type { Task } from "../src/secretary/model.ts";

const show = (before: string, after: string) =>
  compare(before, after).map((block) =>
    block.kind === "same"
      ? `=${block.lines.length}`
      : `${block.kind === "added" ? "+" : "-"}${block.parts.map(({ text, changed }) => (changed ? `[${text}]` : text)).join("")}`,
  );

test("a reworded line shows only the words that differ", () => {
  assert.deepEqual(show("# 제목\n\n값은 3만 원입니다.\n\n끝", "# 제목\n\n값은 5만 원입니다.\n\n끝"), [
    "=2",
    "-값은 [3]만 원입니다.",
    "+값은 [5]만 원입니다.",
    "=2",
  ]);
});

test("a Korean sentence with another ending is still the same sentence", () => {
  assert.deepEqual(show("요금은 월 900원입니다.", "요금은 월 900원이고 첫 달은 무료입니다."), [
    "-요금은 월 900[원입니다].",
    "+요금은 월 900[원이고 첫 달은 무료입니다].",
  ]);
});

test("lines with little in common are replaced as a whole", () => {
  assert.deepEqual(show("a\n사과를 산다\nb", "a\n회의는 내일 열린다\nb"), ["=1", "-[사과를 산다]", "+[회의는 내일 열린다]", "=1"]);
});

test("added and removed lines keep their place", () => {
  assert.deepEqual(show("a\nb\nc", "a\nx\nb"), ["=1", "+[x]", "=1", "-[c]"]);
  assert.deepEqual(show("a\nb\n", "a\nb"), ["=2"]);
});

test("two long texts without anything in common are still compared", () => {
  const long = (word: string) => Array.from({ length: 3000 }, (_, at) => `${word}${at}`).join("\n");
  assert.equal(compare(long("a"), long("b")).length, 6000);
});

test("each block says which lines it comes from, and only when asked", () => {
  const text = "# 제목\n\n첫 문단\n둘째 줄\n\n- 하나\n- 둘\n\n```\ncode\n```\n";
  const html = renderMarkdown("artifacts", "a.md", text, { lines: true });
  for (const part of ['<h1 data-lines="0-1">', '<p data-lines="2-4">', '<li data-lines="5-6">', '<code data-lines="8-11">']) {
    assert.ok(html.includes(part), `${part}: ${html}`);
  }
  assert.doesNotMatch(renderMarkdown("artifacts", "a.md", text), /data-lines/);
});

test("only the latest version of a result is listed", () => {
  const tasks = [{ id: "t0123456789abcdef" }] as Task[];
  const file = (path: string, modified_ms: number) => ({ path, modified_ms });
  const files = [
    file("보고 t012345 v1.md", 1),
    file("고친 보고 t012345 v2.md", 2),
    file("다른 일 tfffffff v1.md", 1),
    file("메모.md", 1),
  ];
  assert.deepEqual(latestResults(files, tasks), files.slice(1));
  assert.equal(taskOfFile(tasks, files[0]!.path), tasks[0]);
  assert.equal(taskOfFile(tasks, files[3]!.path), undefined);
});
