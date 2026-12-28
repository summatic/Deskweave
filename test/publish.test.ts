import assert from "node:assert/strict";
import { test } from "node:test";
import { type Check, checksText, describe } from "../src/publish/model.ts";

const check = (state: Check["state"]): Check => ({ name: "x", state, url: null });

test("checks are summed up with the failed ones first", () => {
  assert.equal(checksText([]), "아직 검사가 없습니다");
  assert.equal(checksText([check("done"), check("running"), check("failed"), check("done")]), "실패 1 · 검사 중 1 · 통과 2");
  assert.equal(checksText([check("done")]), "통과 1");
});

test("a pull request begins with what the lead found, and says what was not checked", () => {
  const verification = [{ what: "테스트", criterion: "통과", result: "3개 통과" }];
  assert.equal(
    describe({ conclusion: "고쳤습니다.", verification, limits: ["Mac"] }),
    "고쳤습니다.\n\n## 확인한 것\n- 테스트: 3개 통과\n\n## 확인하지 못한 것\n- Mac",
  );
  assert.equal(describe({ conclusion: "고쳤습니다.", verification: [], limits: [] }), "고쳤습니다.");
});
