import { test } from "node:test";
import assert from "node:assert/strict";
import { WORK_TYPES, ageLabel, countByType, isWorkType, workTypeInfo } from "./worktype.ts";
import { mockLibrary } from "./mock.ts";

test("the filter bar lists the six types in their order", () => {
  assert.deepEqual(WORK_TYPES.map((t) => t.label), ["Game", "Voice/ASMR", "Manga", "CG/Illustration", "Video", "Other"]);
});

test("the open button changes with the work type", () => {
  assert.deepEqual(
    WORK_TYPES.map((t) => [t.type, t.openLabel]),
    [["game", "Play"], ["voice", "Listen"], ["manga", "Read"], ["cg", "View"], ["video", "Watch"], ["other", "Open folder"]],
  );
  assert.equal(new Set(WORK_TYPES.map((t) => t.openIcon)).size, WORK_TYPES.length);
});

test("an unknown type is treated as Other", () => {
  assert.equal(workTypeInfo("podcast" as never).type, "other");
  assert.equal(isWorkType("voice"), true);
  assert.equal(isWorkType("podcast"), false);
  assert.equal(isWorkType(null), false);
});

test("counts per type add up to the library", () => {
  const counts = countByType(mockLibrary);
  assert.equal(Object.values(counts).reduce((a, b) => a + b, 0), mockLibrary.length);
  for (const t of WORK_TYPES) assert.ok(counts[t.type] > 0, `the demo library has no ${t.label}`);
});

test("age labels", () => {
  assert.deepEqual([ageLabel("all"), ageLabel("r15"), ageLabel("r18")], ["All ages", "R-15", "R-18"]);
});
