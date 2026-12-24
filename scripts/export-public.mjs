#!/usr/bin/env node
// `npm run export:public`: writes the public source tree to .public-staging/ from HEAD: tracked
// files only, minus the private working notes below. Then it checks every exported file, and
// fails if it finds
//   1. details of this machine and its user, or a line of `.private-patterns` (gitignored; one
//      regular expression per line, `#` for comments). Without that file nothing is exported.
//   2. a DLsite product code or circle ID that doesn't start with 99: all of ours are invented.
//   3. a code, title, circle, voice actor, collection or folder name of the library in dev-data,
//      if there is one (a copy is read, never dev-data itself).
//
// Ordinary words can be somebody's name too. `.public-allowlist` (gitignored) has the names from
// step 3 that are fine, one per line, exactly as shown. Matches are shown in this terminal only.
// `-- --count` shows how many there are and where, without the names.
//
// Committing and pushing the export is left to the maintainer.
import { execFileSync } from "node:child_process";
import { copyFileSync, existsSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync, statSync } from "node:fs";
import { tmpdir } from "node:os";
import { basename, join, relative, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { patterns, root } from "./private-check.mjs";

/** Private working notes, never published. */
const PRIVATE = ["CLAUDE.md", "PLAN.md"];

/** The product codes and circle IDs in `text` that could be real ones. */
export function realCodes(text) {
  return [...new Set(text.match(/(?<![A-Za-z0-9])(?:RJ|VJ|BJ|RE|RG|VG|BG)\d{5,8}(?![A-Za-z0-9])/gi) ?? [])]
    .filter((c) => !/^..99/.test(c))
    // Too short or too long for a code, in the tests that say so.
    .filter((c) => !/^(RJ|VJ|BJ|RE)\d{5}$/i.test(c));
}

/** The one form names are compared in: width, case and runs of spaces don't matter. */
const plain = (s) => s.normalize("NFKC").toLowerCase().replace(/\s+/g, " ").trim();

/** Which of `names` are in `text`. Latin letters and digits have to match as whole words. */
export function namesIn(text, names) {
  const t = plain(text);
  const word = /[a-z0-9]/;
  return names.filter((name) => {
    const n = plain(name);
    if (!n) return false;
    for (let at = t.indexOf(n); at >= 0; at = t.indexOf(n, at + 1)) {
      const before = word.test(n[0]) && word.test(t[at - 1] ?? "");
      const after = word.test(n.at(-1)) && word.test(t[at + n.length] ?? "");
      if (!before && !after) return true;
    }
    return false;
  });
}

function lines(file) {
  if (!existsSync(file)) return null;
  return readFileSync(file, "utf8").split("\n").map((l) => l.trim()).filter((l) => l && !l.startsWith("#"));
}

/** Every name in the library that says what's in it, from a copy of the database. */
async function libraryNames(dataDir) {
  const { DatabaseSync } = await import("node:sqlite");
  const tmp = mkdtempSync(join(tmpdir(), "otakubox-export-"));
  try {
    for (const f of ["library.sqlite", "library.sqlite-wal"]) if (existsSync(join(dataDir, f))) copyFileSync(join(dataDir, f), join(tmp, f));
    const db = new DatabaseSync(join(tmp, "library.sqlite"));
    const names = new Set();
    const add = (v) => typeof v === "string" && v.trim() && names.add(v.trim());
    const read = (table, columns, lists = []) => {
      for (const row of db.prepare(`SELECT ${[...columns, ...lists].join(", ")} FROM ${table}`).all()) {
        for (const c of columns) add(row[c]);
        for (const c of lists) if (row[c]) JSON.parse(row[c]).forEach(add);
      }
    };
    read("works", ["code", "custom_title", "custom_circle"], ["custom_voice_actors"]);
    read("dlsite_works", ["code", "title_ja", "title_en", "circle_ja", "circle_en", "circle_id"], ["voice_actors"]);
    read("purchases", ["code", "title_ja", "title_en", "circle_ja", "circle_en"], ["voice_actors"]);
    read("collections", ["name"]);
    for (const t of ["installs", "library_roots"]) for (const r of db.prepare(`SELECT path_display AS p FROM ${t}`).all()) add(basename(r.p));
    db.close();
    return [...names];
  } finally {
    rmSync(tmp, { recursive: true, force: true });
  }
}

const say = (m) => console.log(`[otakubox] ${m}`);
function fail(m) {
  console.error(`\n[otakubox] ${m}`);
  process.exit(1);
}

async function main() {
  const countOnly = process.argv.includes("--count");
  const out = join(root, ".public-staging");
  const own = lines(join(root, ".private-patterns"));
  if (!own?.length) {
    fail(
      `${join(root, ".private-patterns")} ${own ? "has no patterns in it" : "is missing"}, so the export can't be checked. Nothing was exported.\n` +
        "  Put one regular expression per line in it (`#` starts a comment): your email addresses, account\n" +
        "  names, real name, computer names, and anything else that must never be published.",
    );
  }
  if (existsSync(out) && readdirSync(out).length) fail(`${out} isn't empty. Move or delete it first.`);
  if (execFileSync("git", ["status", "--porcelain"], { cwd: root, encoding: "utf8" }).trim()) say("Note: uncommitted changes and new files aren't exported (the export is HEAD).");

  mkdirSync(out, { recursive: true });
  const archive = execFileSync("git", ["archive", "--format=tar", "HEAD"], { cwd: root, maxBuffer: 1 << 30 });
  execFileSync("tar", ["-x", "-C", out], { input: archive });
  for (const f of PRIVATE) rmSync(join(out, f), { force: true });

  const files = [];
  (function walk(dir) {
    for (const e of readdirSync(dir)) {
      const p = join(dir, e);
      if (statSync(p).isDirectory()) walk(p);
      else files.push(p);
    }
  })(out);

  const machine = patterns();
  const dataDir = join(root, "dev-data");
  const names = existsSync(join(dataDir, "library.sqlite")) ? await libraryNames(dataDir) : null;
  const allowed = new Set(lines(join(root, ".public-allowlist")) ?? []);
  const compared = (names ?? []).filter((n) => !allowed.has(n));

  const hits = [];
  for (const file of files) {
    const rel = relative(out, file);
    const data = readFileSync(file);
    // A NUL byte: a picture or the like, which only gets the first check.
    const text = data.includes(0) ? null : `${rel}\n${data.toString("utf8")}`;
    const raw = `${rel}\n${data.toString("latin1")}\n${text ?? ""}`;
    for (const p of machine) if (p.re.test(raw)) hits.push({ rel, what: p.what });
    if (text === null) continue;
    for (const c of realCodes(text)) hits.push({ rel, what: "a code that doesn't start with 99", value: c });
    for (const n of namesIn(text, compared)) hits.push({ rel, what: "a name in your library", value: n });
  }

  if (hits.length) {
    rmSync(out, { recursive: true, force: true });
    if (countOnly) {
      const groups = new Map();
      for (const h of hits) groups.set(`${h.rel}: ${h.what}`, (groups.get(`${h.rel}: ${h.what}`) ?? 0) + 1);
      fail(`${hits.length} matches (${new Set(hits.map((h) => h.value).filter(Boolean)).size} different names or codes). Nothing was exported.\n  ${[...groups].map(([g, n]) => `${g} (${n})`).join("\n  ")}`);
    }
    const byValue = new Map();
    for (const h of hits) byValue.set(h.value ? `${h.what}: ${h.value}` : h.what, [...(byValue.get(h.value ? `${h.what}: ${h.value}` : h.what) ?? []), h.rel]);
    fail(
      `Nothing was exported: these have to be looked at first.\n${[...byValue].map(([w, f]) => `\n  ${w}\n      in ${f.slice(0, 5).join(", ")}${f.length > 5 ? ` and ${f.length - 5} more` : ""}`).join("")}\n\n` +
        "  A name in your library that's only an ordinary word here: add it to .public-allowlist, exactly as\n  shown. Anything else has to be taken out of the source.",
    );
  }
  say(`Exported ${files.length} files of HEAD to ${out}, without ${PRIVATE.join(" and ")}.`);
  say(`Checked: ${machine.length} private details, product codes, ${names ? `and ${names.length} names of your library (${names.length - compared.length} allowed)` : "but no library to compare with (dev-data has none)"}. No matches.`);
  say("Pictures can't be checked: look at docs/screenshots yourself.");
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) await main();
