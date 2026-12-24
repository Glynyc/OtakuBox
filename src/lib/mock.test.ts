import assert from "node:assert/strict";
import { test } from "node:test";
import { isCode } from "./codes.ts";
import { allAgesLibrary, mockLibrary } from "./mock.ts";

test("the demo library can't be mistaken for real works", () => {
  const codes = [...mockLibrary, ...allAgesLibrary].map((w) => w.code);
  assert.equal(new Set(codes).size, codes.length);
  for (const c of codes) assert.ok(isCode(c) && /^..99\d{6}$/.test(c), c);
});

test("what the README's screenshots add is for all ages", () => {
  for (const w of allAgesLibrary) assert.equal(w.ageRating, "all", w.code);
});
