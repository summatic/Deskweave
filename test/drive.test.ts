import assert from "node:assert/strict";
import { test } from "node:test";
import { type DriveFile, isMarkdown, kindOf, limitOf } from "../src/drive/model.ts";

const file = (name: string, mime: string, editable = false): DriveFile => ({
  id: "1",
  name,
  mime,
  modified: "",
  link: "",
  folder: false,
  editable,
});

test("a file tells what it is and what cannot be done with it here", () => {
  const doc = file("계획", "application/vnd.google-apps.document");
  const note = file("메모.md", "application/octet-stream", true);
  const picture = file("a", "image/png");
  assert.deepEqual([doc, note, picture].map(kindOf), ["Google 문서", "MD", "그림"]);
  assert.deepEqual([doc, note, picture].map(isMarkdown), [true, true, false]);
  assert.match(limitOf(doc, true), /읽기만/);
  assert.equal(limitOf(note, true), "");
  assert.match(limitOf(picture, false), /글이 아닌/);
  assert.match(limitOf({ ...note, editable: false }, true), /권한/);
});
