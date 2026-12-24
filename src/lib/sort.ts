// The library's order (pure, tested). The page sorts, not SQLite: the browser engine knows the
// Japanese and English order of names (ICU).
import { displayTitle, localized } from "./titles.ts";
import type { SortKey, TitleLanguage, WorkSummary } from "./types.ts";

export const SORTS: readonly { key: SortKey; label: string }[] = [
  { key: "title", label: "Title" },
  { key: "circle", label: "Circle" },
  { key: "added", label: "Date added" },
  { key: "released", label: "Release date" },
  { key: "bought", label: "Purchase date" },
  { key: "opened", label: "Last opened" },
];

const isName = (key: SortKey) => key === "title" || key === "circle";

/** The direction in words: names start A to Z, dates newest first. */
export function directionLabel(key: SortKey, reversed: boolean): string {
  if (isName(key)) return reversed ? "Z to A" : "A to Z";
  return reversed ? "Oldest first" : "Newest first";
}

// Japanese rules for both languages: they order Latin letters exactly as English does, and put
// the kanji of titles without an English one in the usual (JIS) order. "Vol 2" is before "Vol 10".
const names = new Intl.Collator("ja", { numeric: true });

/** Works without a value go last in both directions; ties go by title, then product code. */
export function sortWorks(works: readonly WorkSummary[], key: SortKey, reversed: boolean, lang: TitleLanguage): WorkSummary[] {
  const time = (iso: string | null) => {
    const t = iso ? Date.parse(iso) : NaN;
    return Number.isNaN(t) ? null : t;
  };
  const value = (w: WorkSummary, title: string): string | number | null => {
    switch (key) {
      // Shown by its code alone: it has no title.
      case "title": return title === w.code ? null : title;
      case "circle": return (w.circleNames && localized(w.circleNames.ja, w.circleNames.en, lang).trim()) || null;
      case "added": return time(w.dateAdded);
      case "released": return time(w.releaseDate);
      case "bought": return time(w.dateBought);
      case "opened": return time(w.lastOpened);
    }
  };
  const all = works.map((work) => {
    const title = displayTitle(work, lang).trim();
    return { work, title, value: value(work, title) };
  });
  const way = (isName(key) ? 1 : -1) * (reversed ? -1 : 1);
  all.sort((a, b) => {
    if ((a.value === null) !== (b.value === null)) return a.value === null ? 1 : -1;
    const first = typeof a.value === "string" ? names.compare(a.value, b.value as string) : ((a.value as number) ?? 0) - ((b.value as number) ?? 0);
    return way * first || names.compare(a.title, b.title) || (a.work.code < b.work.code ? -1 : a.work.code > b.work.code ? 1 : 0);
  });
  return all.map((x) => x.work);
}
