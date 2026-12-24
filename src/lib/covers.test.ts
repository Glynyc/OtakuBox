import { test } from "node:test";
import assert from "node:assert/strict";
import { coverFor, wrap } from "./covers.ts";

test("wraps at spaces", () => {
  assert.deepEqual(wrap("The Promise on Sakura Hill", 22), ["The Promise on Sakura", "Hill"]);
});

test("wraps Japanese, which has no spaces, by width", () => {
  const lines = wrap("図書委員の先輩とふたりきりの放課後", 22);
  assert.ok(lines.length > 1);
  for (const l of lines) assert.ok([...l].length <= 12);
});

test("a long title is cut to three lines with an ellipsis", () => {
  const lines = wrap("word ".repeat(40), 22);
  assert.equal(lines.length, 3);
  assert.ok(lines[2].endsWith("…"));
});

test("the same title always gives the same 4:3 cover", () => {
  const a = coverFor("Stardust Post Office");
  assert.equal(a, coverFor("Stardust Post Office"));
  assert.notEqual(a, coverFor("The Cat Bakery"));
  assert.ok(decodeURIComponent(a).includes('viewBox="0 0 560 420"'));
});
