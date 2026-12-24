import assert from "node:assert/strict";
import { test } from "node:test";
import { directionLabel, SORTS, sortWorks } from "./sort.ts";
import type { SortKey, TitleLanguage, WorkSummary } from "./types.ts";

const work = (n: number, more: Partial<WorkSummary> = {}): WorkSummary => ({
  id: n, code: `RJ990000${String(n).padStart(2, "0")}`, workType: "voice", typeKnown: true, ageRating: "all", titleJa: `題${n}`, titleEn: null, customTitle: null,
  circle: "", circleEn: null, circleNames: null, releaseDate: null, dateAdded: "2026-01-01T00:00:00Z", dateBought: null, lastOpened: null, cover: null,
  installCount: 0, fetchState: "ok", finished: false, owned: false, playOnly: false, fromPurchases: false, ...more,
});
const order = (works: WorkSummary[], key: SortKey, reversed = false, lang: TitleLanguage = "en") => sortWorks(works, key, reversed, lang).map((w) => w.id);
/** The same whatever order they came in. */
function always(works: WorkSummary[], key: SortKey, reversed: boolean, want: number[], lang: TitleLanguage = "en") {
  for (const list of [works, [...works].reverse(), [...works.slice(2), ...works.slice(0, 2)]]) assert.deepEqual(order(list, key, reversed, lang), want, `${key} ${reversed}`);
}

test("titles follow the language, not character codes", () => {
  const works = [
    work(1, { titleJa: "雨の音", titleEn: "Zebra Rain" }),
    work(2, { titleJa: "カフェ", titleEn: "apple café" }),
    work(3, { titleJa: "がっこう", titleEn: "Émile" }),
    work(4, { titleJa: "かがみ", titleEn: "Vol 10" }),
    work(5, { titleJa: "青い空", titleEn: "Vol 2" }),
    work(6, { titleJa: "東京", customTitle: "banana" }),
  ];
  always(works, "title", false, [2, 6, 3, 5, 4, 1]);
  always(works, "title", true, [1, 4, 5, 3, 6, 2]);
  // Katakana and hiragana together, voiced ones beside their plain ones, then kanji.
  always(works, "title", false, [6, 4, 3, 2, 1, 5], "ja");
});

test("a work without the value is last in both directions", () => {
  const works = [
    work(1, { titleJa: "RJ99000001", releaseDate: null }),
    work(2, { titleJa: "B", releaseDate: "2024-05-01", lastOpened: "2026-03-01T00:00:00Z" }),
    work(3, { titleJa: "A", releaseDate: "2025-05-01", dateBought: "2025-03-04T12:00:00.000000Z" }),
    work(4, { titleJa: "RJ99000004", titleEn: "RJ99000004" }),
  ];
  always(works, "title", false, [3, 2, 1, 4]);
  always(works, "title", true, [2, 3, 1, 4]);
  always(works, "released", false, [3, 2, 1, 4]);
  always(works, "released", true, [2, 3, 1, 4]);
  always(works, "bought", false, [3, 2, 1, 4]);
  always(works, "bought", true, [3, 2, 1, 4]);
  always(works, "opened", false, [2, 3, 1, 4]);
});

test("ties go by title, then code, in both directions", () => {
  const works = [work(1, { titleJa: "B" }), work(2, { titleJa: "A" }), work(3, { titleJa: "A" }), work(4, { titleJa: "C", dateAdded: "2026-01-02T00:00:00Z" })];
  always(works, "added", false, [4, 2, 3, 1]);
  always(works, "added", true, [2, 3, 1, 4]);
  always(works, "title", true, [4, 1, 2, 3]);
});

test("one circle stays together, whichever of its names a work gives", () => {
  const komorebi = { ja: "こもれび音声", en: "Komorebi Audio" };
  const works = [
    work(1, { circle: "こもれび音声", circleNames: komorebi }),
    work(2, { circle: "Atelier Nagi", circleNames: { ja: "Atelier Nagi", en: null } }),
    work(3, { circle: "こもれび音声", circleEn: "Komorebi Audio", circleNames: komorebi }),
    work(4, { circle: "Yoimachi", circleNames: { ja: "Yoimachi", en: null } }),
    work(5),
  ];
  always(works, "circle", false, [2, 1, 3, 4, 5]);
  always(works, "circle", true, [4, 1, 3, 2, 5]);
  always(works, "circle", false, [2, 4, 1, 3, 5], "ja");
});

test("directions in words, and every order once", () => {
  assert.equal(directionLabel("circle", false), "A to Z");
  assert.equal(directionLabel("title", true), "Z to A");
  assert.equal(directionLabel("added", false), "Newest first");
  assert.equal(directionLabel("opened", true), "Oldest first");
  assert.equal(new Set(SORTS.map((s) => s.key)).size, 6);
});
