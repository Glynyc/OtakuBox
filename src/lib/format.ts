/** "2026-03-14" → "14 Mar 2026" in the system locale; "—" when there's no date. */
export function formatDate(iso?: string | null): string {
  if (!iso) return "—";
  const m = /^(\d{4})-(\d{2})-(\d{2})/.exec(iso);
  // Built from its parts: `new Date("2026-03-14")` is UTC midnight, the day before in some zones.
  const d = m ? new Date(Number(m[1]), Number(m[2]) - 1, Number(m[3])) : new Date(iso);
  if (Number.isNaN(d.getTime())) return iso;
  return d.toLocaleDateString(undefined, { year: "numeric", month: "short", day: "numeric" });
}

/** Roughly how long fetching takes: two or three requests per work, 2 s apart. */
export function fetchTime(works: number): string {
  const minutes = Math.ceil((works * 6) / 60);
  if (minutes < 90) return `about ${minutes} minute${minutes === 1 ? "" : "s"}`;
  return `about ${Math.round(minutes / 60)} hours`;
}

/** Playtime: "3 h 20 min", "12 min", "under a minute". */
export function playtime(seconds: number): string {
  const min = Math.floor(seconds / 60);
  if (min < 1) return "under a minute";
  const h = Math.floor(min / 60);
  return h ? `${h} h${min % 60 ? ` ${min % 60} min` : ""}` : `${min} min`;
}

/** DLsite's ID from a name's key (`i:RG99001`), to tell two with the same name apart. */
export function nameId(key: string): string {
  return key.startsWith("i:") ? key.slice(2) : "no DLsite ID";
}

/** A running clock: "0:42", "1:05:09". */
export function clock(seconds: number): string {
  const s = Math.max(0, Math.floor(seconds));
  const two = (n: number) => String(n).padStart(2, "0");
  const h = Math.floor(s / 3600);
  const m = Math.floor(s / 60) % 60;
  return h ? `${h}:${two(m)}:${two(s % 60)}` : `${m}:${two(s % 60)}`;
}
