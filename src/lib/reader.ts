// The reader's page layout, moves and limits (pure, tested).
import type { BookInfo, Direction, Fit, Layout, View, WorkType } from "./types.ts";

export type Size = readonly [number, number];

/** For a page whose size isn't known. */
export const USUAL: Size = [3, 4];
export const MIN_ZOOM = 0.25;
export const MAX_ZOOM = 8;
/**
 * Decoded pages kept at once, in bytes. Four 27-megapixel pages take the webview close to 1 GB
 * (measured), so this is about that.
 */
export const MEMORY = 440e6;

export function defaultView(type: WorkType): View {
  return { layout: "single", direction: type === "cg" ? "ltr" : "rtl", fit: "height", zoom: 1, coverOffset: true };
}

/** What the user chose for this work, and the default for the rest. */
export function viewFor(type: WorkType, saved: BookInfo["view"]): View {
  const own = Object.fromEntries(Object.entries(saved).filter(([, v]) => v !== null));
  return { ...defaultView(type), ...own };
}

/** The pages shown together, in reading order. Wide pages stand alone: they're often a spread already. */
export function spreads(sizes: readonly Size[], layout: Layout, coverOffset: boolean): number[][] {
  if (layout !== "double") return sizes.map((_, n) => [n]);
  const wide = (n: number) => sizes[n][0] > sizes[n][1];
  const out: number[][] = [];
  for (let n = 0; n < sizes.length; ) {
    const pair = !(coverOffset && n === 0) && n + 1 < sizes.length && !wide(n) && !wide(n + 1);
    out.push(pair ? [n, n + 1] : [n]);
    n += pair ? 2 : 1;
  }
  return out;
}

export function spreadOf(list: readonly number[][], page: number): number {
  return Math.max(0, list.findIndex((s) => s.includes(page)));
}

/** Left to right on screen. */
export function onScreen(spread: readonly number[], direction: Direction): number[] {
  return direction === "rtl" ? [...spread].reverse() : [...spread];
}

/** Forward (1) or back (-1), for a side of the screen. */
export function toward(side: "left" | "right", direction: Direction): 1 | -1 {
  return (side === "left") === (direction === "rtl") ? 1 : -1;
}

/** Which third of the window a click is in. */
export function zone(x: number, width: number): "left" | "middle" | "right" {
  return x < width / 3 ? "left" : x > (width * 2) / 3 ? "right" : "middle";
}

/** Sizes in CSS pixels for pages shown side by side, all equally high. */
export function boxes(pages: readonly Size[], fit: Fit, zoom: number, view: Size, pixelRatio = 1): [number, number][] {
  const high = Math.max(...pages.map((p) => p[1]));
  const natural = pages.map(([w, h]): [number, number] => [(w * high) / h, high]);
  const wide = natural.reduce((n, [w]) => n + w, 0);
  const byWidth = view[0] / wide;
  // Fit height never makes a page wider than the window.
  const scale = zoom * (fit === "width" ? byWidth : fit === "height" ? Math.min(view[1] / high, byWidth) : 1 / pixelRatio);
  return natural.map(([w, h]) => [w * scale, h * scale]);
}

export function clampZoom(z: number): number {
  return Math.min(MAX_ZOOM, Math.max(MIN_ZOOM, Math.round(z * 100) / 100));
}

/**
 * The pages to have ready, most urgent first: what's on screen (always, however large), two
 * views ahead, one behind.
 */
export function wanted(list: readonly number[][], shown: readonly number[], sizes: readonly Size[], limit = MEMORY): number[] {
  const bytes = (n: number) => sizes[n][0] * sizes[n][1] * 4;
  const out = [...new Set(shown.flatMap((s) => list[s] ?? []))];
  let used = out.reduce((n, p) => n + bytes(p), 0);
  const [first, last] = [Math.min(...shown), Math.max(...shown)];
  for (const s of [last + 1, last + 2, first - 1]) {
    for (const p of list[s] ?? []) {
      if (used + bytes(p) > limit) return out;
      used += bytes(p);
      out.push(p);
    }
  }
  return out;
}

/** Where each page starts in the vertical layout, and the end. */
export function tops(heights: readonly number[]): number[] {
  const out = [0];
  for (const h of heights) out.push(out[out.length - 1] + h);
  return out;
}

/** The page at `y`. */
export function pageAt(tops: readonly number[], y: number): number {
  let [lo, hi] = [0, Math.max(0, tops.length - 2)];
  while (lo < hi) {
    const mid = (lo + hi + 1) >> 1;
    if (tops[mid] <= y) lo = mid;
    else hi = mid - 1;
  }
  return lo;
}

/** The page to show in another version: the same one if they match, or else where the user was. */
export function pageInOther(page: number, pages: number, other: { pages: number; resume: number | null }): number {
  return other.pages === pages ? page : (other.resume ?? 0);
}

/** "Read", "View", or where to go on. */
export function readLabel(type: WorkType, version: { pages: number; resume: number | null } | null): string {
  if (version?.resume) return `Continue · page ${version.resume + 1} of ${version.pages}`;
  return type === "cg" ? "View" : "Read";
}
