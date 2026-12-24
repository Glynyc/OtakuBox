import assert from "node:assert/strict";
import { test } from "node:test";
import { clock, nameId, playtime } from "./format.ts";

test("playtime", () => {
  assert.equal(playtime(0), "under a minute");
  assert.equal(playtime(59), "under a minute");
  assert.equal(playtime(60), "1 min");
  assert.equal(playtime(3600), "1 h");
  assert.equal(playtime(12_060), "3 h 21 min");
});

test("nameId", () => {
  assert.equal(nameId("i:RG99001"), "RG99001");
  assert.equal(nameId("n:i:x"), "no DLsite ID");
});

test("clock", () => {
  assert.equal(clock(-1), "0:00");
  assert.equal(clock(42.9), "0:42");
  assert.equal(clock(3909), "1:05:09");
});
