import { test } from "node:test";
import assert from "node:assert/strict";
import { textMatches } from "./search.ts";

test("matches both titles, ignoring case and character width", () => {
  const t = ["星屑郵便局 ＡＳＭＲ", "Stardust Post Office"];
  for (const q of ["星屑", "郵便局", "stardust", "POST office", "asmr", "ＡＳＭＲ", "office stardust", "星屑 post", "星屑　post", "", "  "])
    assert.ok(textMatches(q, t), q);
  assert.ok(!textMatches("stardust cafe", t));
  assert.ok(textMatches("ガール", ["ｶﾞｰﾙ", null]));
  assert.ok(!textMatches("x", [null]));
});
