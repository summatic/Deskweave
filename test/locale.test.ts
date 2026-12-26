import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { test } from "node:test";
import { CORE, coreKeys, SCREEN, screenKeys } from "../locale/sources.ts";
import { type Catalog, coreStrings, translated } from "../locale/strings.ts";
import { answerInEnglish, filled, inEnglish } from "../src/core-text.ts";

const screen = JSON.parse(readFileSync(SCREEN, "utf8")) as Catalog;
const core = JSON.parse(readFileSync(CORE, "utf8")) as Catalog;
const valuesOf = (text: string) => [...new Set([...text.matchAll(/\{(\d+)/g)].map(([, at]) => at))].sort();

test("every Korean text has its English (npm run locale adds what is missing)", () => {
  const wanting = (catalog: Catalog, noneIsFine: boolean) =>
    ({ key }: { key: string }) => !(catalog[key] || (noneIsFine && catalog[key] === null));
  const missing = [...screenKeys().filter(wanting(screen, false)), ...coreKeys().filter(wanting(core, true))];
  assert.deepEqual(missing.map(({ file, line, key }) => `${file}:${line} ${key}`), []);
});

test("the English has the same values as the Korean, and no Korean", () => {
  const all = [...Object.entries(screen), ...Object.entries(core)].filter(([, text]) => text !== null) as [string, string][];
  assert.deepEqual(all.filter(([korean, text]) => String(valuesOf(korean)) !== String(valuesOf(text))), []);
  // The name of the language is in that language.
  assert.deepEqual(all.filter(([korean, text]) => korean !== "한국어" && /[가-힣]/.test(text)), []);
});

const built = (code: string, catalog: Catalog = {}) => translated(code, "src/a.tsx", catalog).code.replace(/^import .*?;/, "");

test("the build puts the English beside a text", () => {
  assert.equal(built('const a = "저장";', { 저장: "Save" }), 'const a = __say("저장", "Save");');
  assert.equal(built('const a = "저장";', { 저장: "Save", "저장 @src/a.tsx": "Keep" }), 'const a = __say("저장", "Keep");');
  assert.equal(built("const a = `${n}개 중 ${m}개`;", {}), 'const a = __say("{0}개 중 {1}개", "{0}개 중 {1}개", n, m);');
  assert.equal(built('const a = <b title="이름" />;'), 'const a = <b title={__say("이름", "이름")} />;');
});

test("types, names of fields and other texts stay as they are", () => {
  const code = 'type A = "가"; const a = { "가": 1, b: "x" };';
  assert.equal(built(code), code);
});

test("a sentence stays whole, without what only stands beside it", () => {
  assert.equal(built("const a = <p>작업 {n}개</p>;"), 'const a = <p>{__sayAll("작업 {0}개", "작업 {0}개", n)}</p>;');
  assert.equal(built("const a = <p><a>목록</a>에서 고릅니다</p>;"), 'const a = <p>{__sayAll("{0}에서 고릅니다", "{0}에서 고릅니다", <a>{__say("목록", "목록")}</a>)}</p>;');
  assert.equal(built("const a = <p>\n  <Icon />\n  이름\n</p>;"), 'const a = <p>\n  <Icon />{__say("이름", "이름")}</p>;');
  assert.equal(built("const a = <p>패널 {n > 0 && <b />}</p>;"), 'const a = <p>{__say("패널", "패널")}{" "}{n > 0 && <b />}</p>;');
});

test("strings of the core are found, without comments and tests", () => {
  const rust = '// "주석"\nlet a = format!("{name}: \\"없음\\" \\\n    {err}");\n#[cfg(test)]\nmod tests { "시험" }';
  assert.deepEqual(coreStrings(rust), [{ key: '{0}: "없음" {1}', line: 2 }]);
});

test("a word follows its number", () => {
  assert.equal(filled("{0} {0|file|files}", [1]), "1 file");
  assert.equal(filled("{0} {0|file|files}", [2]), "2 files");
});

test("the core's own words become English, also inside one another", () => {
  assert.equal(inEnglish("알 수 없는 창입니다."), "Unknown window.");
  assert.equal(inEnglish("‘검토’ 노드: 할 일을 적어 주세요."), "Node “검토”: Write what to do.");
  assert.equal(inEnglish("git을 실행하지 못했습니다: No such file (os error 2)"), "Could not run git: No such file (os error 2)");
  assert.equal(inEnglish("이 문제의 답"), "이 문제의 답");
});

test("what the user or an agent wrote is left alone", () => {
  const answer = { title: "실패했습니다.", problem: "실패했습니다.", items: [{ text: "워크플로우", error: { text: "실패했습니다.", at: 1 } }] };
  assert.deepEqual(answerInEnglish(answer), {
    title: "실패했습니다.",
    problem: "It failed.",
    items: [{ text: "워크플로우", error: { text: "It failed.", at: 1 } }],
  });
});
