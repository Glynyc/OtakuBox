import { test } from "node:test";
import assert from "node:assert/strict";
import { dlsiteUrl, findCodes, isCode, playUrl } from "./codes.ts";
import { mockLibrary } from "./mock.ts";

test("finds codes in folder names", () => {
  assert.deepEqual(findCodes("[Circle] Some Title (RJ99000001)"), ["RJ99000001"]);
  assert.deepEqual(findCodes("rj990001 extras"), ["RJ990001"]);
  assert.deepEqual(findCodes("VJ99000002_BJ99000003 RE99000004"), ["VJ99000002", "BJ99000003", "RE99000004"]);
});

test("a pasted list gives each code once", () => {
  assert.deepEqual(findCodes("RJ99000001, RJ99000002\nrj99000001"), ["RJ99000001", "RJ99000002"]);
});

test("too few or too many digits, or a code inside a word, is not a code", () => {
  assert.deepEqual(findCodes("RJ12345"), []);
  assert.deepEqual(findCodes("RJ123456789"), []);
  assert.deepEqual(findCodes("CARJ99000001"), []);
  assert.deepEqual(findCodes("no code here"), []);
});

test("isCode takes only a whole, upper-case code", () => {
  assert.equal(isCode("RJ99000001"), true);
  assert.equal(isCode("rj99000001"), false);
  assert.equal(isCode("RJ99000001.zip"), false);
  assert.equal(isCode("XX99000001"), false);
});

test("the DLsite link is built only from a valid code", () => {
  assert.equal(dlsiteUrl("RJ99000001"), "https://www.dlsite.com/home/work/=/product_id/RJ99000001.html");
  assert.equal(dlsiteUrl("../evil"), null);
});

test("every mock code is unique, valid and in the reserved 99 range", () => {
  const codes = mockLibrary.map((w) => w.code);
  assert.equal(new Set(codes).size, codes.length);
  for (const c of codes) assert.match(c, /^(RJ|VJ|BJ|RE)99\d{6}$/);
});

test("DLsite Play links only ever hold a product code", () => {
  assert.equal(playUrl("RJ99000001"), "https://play.dlsite.com/work/RJ99000001/tree");
  assert.equal(playUrl("../x"), "https://play.dlsite.com/");
});
