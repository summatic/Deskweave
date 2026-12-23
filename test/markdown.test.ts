import assert from "node:assert/strict";
import { test } from "node:test";
import { documentUrl, renderMarkdown, resolveLink } from "../src/documents/markdown.ts";

test("scripts in a document stay text", () => {
  const html = renderMarkdown(
    "brain",
    "a.md",
    '<script>x()</script> <img src=x onerror=x()> [a](javascript:x()) ![" onerror="x()](p.png)',
  );
  assert.doesNotMatch(html, /<script|<img src=x|href="javascript|" onerror="/);
});

test("images load from the document's own folder, outside images become links", () => {
  const html = renderMarkdown("brain", "회의/a.md", "![그림](../img/b%20c.png) ![x](https://e.com/t.gif)");
  assert.match(html, /<img src="brain:\/\/localhost\/img\/b%20c.png" alt="그림">/);
  assert.match(html, /<a href="https:\/\/e.com\/t.gif">x<\/a>/);
});

test("links resolve against the document and cannot leave the folder", () => {
  assert.deepEqual(resolveLink("brain", "회의/a.md", "../노트 #1.md".replace("#", "%23")), {
    kind: "document",
    path: "노트 #1.md",
  });
  assert.deepEqual(resolveLink("brain", "a.md", "../../../work/b.md"), {
    kind: "document",
    path: "work/b.md",
  });
  assert.deepEqual(resolveLink("brain", "a.md", "https://e.com/"), {
    kind: "external",
    url: "https://e.com/",
  });
  assert.equal(resolveLink("brain", "a.md", "%E0%A4%A"), null);
});

test("special characters in file names survive the address", () => {
  const path = "a b/50% #1?.html";
  assert.deepEqual(resolveLink("artifacts", "x", documentUrl("artifacts", path)), {
    kind: "document",
    path,
  });
});

test("front matter is shown as written, not as a heading", () => {
  const html = renderMarkdown("brain", "a.md", "---\ntitle: <b>\n---\n# 제목\n");
  assert.equal(html, '<pre class="front-matter">title: &lt;b&gt;</pre><h1>제목</h1>\n');
});
