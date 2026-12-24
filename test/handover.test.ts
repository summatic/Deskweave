import assert from "node:assert/strict";
import { test } from "node:test";
import { choiceName, type Handover, handoverText, holdText } from "../src/secretary/model.ts";

const claude = { agent: "claude", model: "opus", effort: "" } as const;
const codex = { agent: "codex", model: "", effort: "" } as const;

test("a hold says when it goes on only if that is known", () => {
  assert.equal(holdText({ reason: "다 썼습니다.", until: null }), "다 썼습니다.");
  assert.match(holdText({ reason: "다 썼습니다.", until: Date.now() }), /^다 썼습니다\. .+에 초기화되면 이어서 합니다\.$/);
});

test("a change of the lead names both and counts them", () => {
  const first: Handover = { from: claude, to: codex, reason: "", at: Date.now() };
  assert.equal(choiceName(codex), "Codex");
  assert.equal(handoverText([]), "");
  assert.match(handoverText([first]), /^리드가 opus에서 Codex로 바뀜 \(.+\)$/);
  assert.match(handoverText([first, { ...first, from: codex, to: claude }]), /Codex에서 opus로 .+ · 모두 2번 바뀜$/);
});
