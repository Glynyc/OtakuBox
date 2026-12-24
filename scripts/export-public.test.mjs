import assert from "node:assert/strict";
import { test } from "node:test";
import { namesIn, realCodes } from "./export-public.mjs";

// Put together here, so this file has no such code in it.
const code = (letters, digits) => letters + digits;

test("finds codes that could be real", () => {
  const real = [code("RJ", "012345"), code("VJ", "01234567"), code("RG", "12345")];
  assert.deepEqual(realCodes(`a ${real[0]} b/${real[1]}.zip (${real[2]}) RJ99000001 RG99001`), real);
  assert.deepEqual(realCodes(`x${real[0]} ${real[0]}9999 RJ12345`), []);
});

test("finds names, whatever their case and width", () => {
  assert.deepEqual(namesIn("By ＫＯＭＯＲＥＢＩ  audio.", ["Komorebi Audio"]), ["Komorebi Audio"]);
  assert.deepEqual(namesIn("雨音喫茶で過ごす午後", ["喫茶"]), ["喫茶"]);
  // Inside another word, it isn't that name.
  assert.deepEqual(namesIn("a mirror", ["Mir", "iro"]), []);
  assert.deepEqual(namesIn("mirrors, mir", ["Mir"]), ["Mir"]);
});
