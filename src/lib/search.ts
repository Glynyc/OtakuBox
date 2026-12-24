// The search of the mock backend (pure, tested). The app's own is in src-tauri/src/util.rs,
// with the same rules and test cases.

export const normalize = (s: string) => s.normalize("NFKC").toLowerCase();

/** Every word of `query` appears in at least one of the texts. An empty query matches all. */
export function textMatches(query: string, titles: readonly (string | null)[]): boolean {
  const all = titles.filter((t) => t !== null).map(normalize);
  return normalize(query)
    .split(/\s+/)
    .filter(Boolean)
    .every((word) => all.some((t) => t.includes(word)));
}
