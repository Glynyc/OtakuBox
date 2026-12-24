// Placeholder covers: deterministic 4:3 SVG gradients with simple shapes, as data URIs.
// For mock works, and later for works whose real cover isn't cached. No external assets.

const W = 560;
const H = 420;

function rng(seed: number) {
  let s = seed >>> 0;
  return () => {
    s = (s * 1664525 + 1013904223) >>> 0;
    return s / 0x100000000;
  };
}

function esc(s: string) {
  return s.replace(/[&<>"]/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;" })[c]!);
}

/** Full-width characters (kana, kanji, full-width forms) take about twice the room of Latin ones. */
const width = (s: string) => [...s].reduce((n, c) => n + (c.charCodeAt(0) > 0x2e7f ? 2 : 1), 0);

/** Up to three lines of about `max` Latin characters. Breaks at spaces, or inside words that have none (Japanese). */
export function wrap(title: string, max = 22): string[] {
  const lines: string[] = [];
  let line = "";
  const push = () => {
    if (line) lines.push(line);
    line = "";
  };
  for (const word of title.split(/\s+/).filter(Boolean)) {
    if (line && width(line) + 1 + width(word) > max) push();
    if (width(word) <= max) {
      line = line ? `${line} ${word}` : word;
      continue;
    }
    for (const ch of word) {
      if (width(line) + width(ch) > max) push();
      line += ch;
    }
  }
  push();
  if (lines.length > 3) return [...lines.slice(0, 2), `${lines[2]}…`];
  return lines;
}

export function makeCover(title: string, hueA: number, hueB: number, seed: number): string {
  const r = rng(seed);
  const circles = Array.from({ length: 7 }, () => {
    const cx = Math.round(r() * W);
    const cy = Math.round(r() * H);
    const rad = Math.round(30 + r() * 130);
    const op = (0.08 + r() * 0.22).toFixed(2);
    return `<circle cx="${cx}" cy="${cy}" r="${rad}" fill="hsl(${hueB} 80% 80%)" opacity="${op}"/>`;
  }).join("");
  const wrapped = wrap(title);
  const lines = wrapped.map((l, i) => `<tspan x="30" dy="${i === 0 ? 0 : 40}">${esc(l)}</tspan>`).join("");

  const svg = `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 ${W} ${H}">
<defs>
<linearGradient id="g" x1="0" y1="0" x2="0.8" y2="1">
<stop offset="0" stop-color="hsl(${hueA} 55% 52%)"/>
<stop offset="1" stop-color="hsl(${hueB} 50% 18%)"/>
</linearGradient>
<linearGradient id="f" x1="0" y1="0" x2="0" y2="1">
<stop offset="0.35" stop-color="#000" stop-opacity="0"/>
<stop offset="1" stop-color="#000" stop-opacity="0.65"/>
</linearGradient>
</defs>
<rect width="${W}" height="${H}" fill="url(#g)"/>
${circles}
<rect width="${W}" height="${H}" fill="url(#f)"/>
<text x="30" y="${H - 34 - (wrapped.length - 1) * 40}" fill="#fff" font-family="'Noto Sans CJK JP', 'Noto Sans', sans-serif" font-size="32" font-weight="700">${lines}</text>
</svg>`;
  return `data:image/svg+xml;charset=utf-8,${encodeURIComponent(svg)}`;
}

function hash(s: string): number {
  let h = 2166136261;
  for (let i = 0; i < s.length; i++) h = Math.imul(h ^ s.charCodeAt(i), 16777619);
  return h >>> 0;
}

const cache = new Map<string, string>();

/** A placeholder cover derived from the title. */
export function coverFor(title: string): string {
  let c = cache.get(title);
  if (!c) {
    const h = hash(title);
    const hueA = h % 360;
    c = makeCover(title, hueA, (hueA + 40 + ((h >> 9) % 80)) % 360, h);
    cache.set(title, c);
  }
  return c;
}
