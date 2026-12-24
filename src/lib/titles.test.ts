import { test } from "node:test";
import assert from "node:assert/strict";
import { displayTitle, localizedList, secondaryTitle } from "./titles.ts";

const both = { titleJa: "星屑郵便局", titleEn: "Stardust Post Office" };
const jaOnly = { titleJa: "魔女の弟子は眠れない", titleEn: null };

test("English first, with a Japanese fallback", () => {
  assert.equal(displayTitle(both, "en"), "Stardust Post Office");
  assert.equal(displayTitle(jaOnly, "en"), "魔女の弟子は眠れない");
  assert.equal(displayTitle({ titleJa: "あ", titleEn: "  " }, "en"), "あ");
});

test("Japanese first", () => {
  assert.equal(displayTitle(both, "ja"), "星屑郵便局");
});

test("the second line is the other language, when there is one", () => {
  assert.equal(secondaryTitle(both, "en"), "星屑郵便局");
  assert.equal(secondaryTitle(both, "ja"), "Stardust Post Office");
  assert.equal(secondaryTitle(jaOnly, "en"), null);
  assert.equal(secondaryTitle(jaOnly, "ja"), null);
  assert.equal(secondaryTitle({ titleJa: "Same", titleEn: "Same" }, "en"), null);
});

test("a title set by hand comes first in both languages", () => {
  const w = { ...both, customTitle: " Mine " };
  assert.equal(displayTitle(w, "en"), "Mine");
  assert.equal(displayTitle(w, "ja"), "Mine");
  assert.equal(secondaryTitle(w, "en"), "Stardust Post Office");
  assert.equal(secondaryTitle(w, "ja"), "星屑郵便局");
  assert.equal(displayTitle({ ...both, customTitle: null }, "ja"), "星屑郵便局");
});

test("tags fall back to Japanese", () => {
  assert.deepEqual(localizedList(["雨"], ["Rain"], "en"), ["Rain"]);
  assert.deepEqual(localizedList(["雨"], [], "en"), ["雨"]);
  assert.deepEqual(localizedList(["雨"], ["Rain"], "ja"), ["雨"]);
});
