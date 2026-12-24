import { test } from "node:test";
import assert from "node:assert/strict";
import { coverBlur } from "./blur.ts";

test("only R-18 covers blur, and only when the setting is on", () => {
  assert.equal(coverBlur("r18", true), "r18");
  assert.equal(coverBlur("r18", false), null);
  assert.equal(coverBlur("r15", true), null);
  assert.equal(coverBlur("all", true), null);
});

test("an image with an unknown rating is blurred too, a placeholder isn't", () => {
  assert.equal(coverBlur(null, true, true), "r18");
  assert.equal(coverBlur(null, true, false), null);
  assert.equal(coverBlur(null, false, true), null);
});
