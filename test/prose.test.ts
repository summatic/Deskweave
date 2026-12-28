import assert from "node:assert/strict";
import { test } from "node:test";
import { proseHtml } from "../src/prose-html.ts";

/** The addresses that can be clicked. */
const links = (html: string) => [...html.matchAll(/<a href="([^"]*)"/g)].map(([, href]) => decodeURI(href!));

test("what an agent wrote is shown as Markdown", () => {
  const html = proseHtml("# 결과\n\n**0.2초**입니다.\n다음 줄\n\n> 인용\n\n- 하나\n\n```sh\nnpm test\n```\n\n|a|b|\n|-|-|\n|1|2|");
  for (const part of ["<h1>결과</h1>", "<strong>0.2초</strong>입니다.<br>", "<blockquote>", "<li>하나</li>", "<pre><code", "<td>1</td>"]) {
    assert.ok(html.includes(part), `${part}\n${html}`);
  }
});

test("bold words end before a Korean particle, also after a mark", () => {
  assert.match(proseHtml('이것은 **"저장"**을 뜻합니다'), /<strong>&quot;저장&quot;<\/strong>을/);
  assert.match(proseHtml("답은**(가)**입니다"), /답은<strong>\(가\)<\/strong>입니다/);
  assert.doesNotMatch(proseHtml("2 * 3 * 4"), /<em>/);
});

test("addresses become links without the particle after them", () => {
  for (const asTyped of [false, true]) {
    const of = (text: string) => links(proseHtml(text, asTyped));
    assert.deepEqual(of("https://e.com/pull/1을 보고 https://e.com입니다."), ["https://e.com/pull/1", "https://e.com"]);
    assert.deepEqual(of("https://ko.wikipedia.org/wiki/서울 (https://e.com/a_b_c)에서"), ["https://ko.wikipedia.org/wiki/서울", "https://e.com/a_b_c"]);
    assert.deepEqual(of("README.md, example.com, me@example.com"), []);
  }
  assert.deepEqual(links(proseHtml("**https://e.com/a**를")), ["https://e.com/a"]);
});

test("only what the app can open looks like a link, and it says where it leads", () => {
  const text = "[a](javascript:x()) [b](http://e.com) [c](src/a.ts) file:///etc http://localhost:3000";
  assert.deepEqual(links(proseHtml(text)), []);
  assert.match(proseHtml('[https://bank.example](https://e.com/x "https://bank.example")'), /<a href="https:\/\/e.com\/x" title="https:\/\/e.com\/x">/);
});

test("nothing from the text runs or loads", () => {
  const text = '<script>x()</script> <img src=x onerror=x()> ![" onerror="x()](https://e.com/t.gif)';
  for (const asTyped of [false, true]) assert.doesNotMatch(proseHtml(text, asTyped), /<script|<img|" onerror="/);
});

test("the line after a quote is not a part of it", () => {
  for (const asTyped of [false, true]) {
    assert.match(proseHtml("> 묻는 말\n> 둘째 줄\n답", asTyped), /둘째 줄<\/p>\s*<\/blockquote>\s*<p>답<\/p>/);
  }
});

test("the user's words stay as they were typed", () => {
  const text = "2*3*4 __init__ C:\\*\n  들여쓴 줄\n1. 하나\n# 제목 &amp;";
  assert.equal(proseHtml(text, true), `<p>${text.replace("&", "&amp;")}</p>\n`);
  assert.match(proseHtml("```\n  a\n```\n`b`", true), /<pre><code>  a\n<\/code><\/pre>\n<p><code>b<\/code><\/p>/);
});
