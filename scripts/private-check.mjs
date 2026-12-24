// What must never be in something we publish: details of the machine and person that built it.
// Used by scripts/release.mjs (packages) and scripts/rpm-test.mjs.
//
// Looked for: the home folder, the project folder, the username, the computer's name, the git
// email address, and every line of `.private-patterns` (gitignored; one regular expression per
// line, `#` starts a comment) if that file is there.
import { execFileSync } from "node:child_process";
import { existsSync, lstatSync, readdirSync, readFileSync } from "node:fs";
import { homedir, hostname, userInfo } from "node:os";
import { dirname, join, relative, resolve } from "node:path";
import { fileURLToPath } from "node:url";

export const root = resolve(dirname(fileURLToPath(import.meta.url)), "..");

function escape(s) {
  return s.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
}

function gitEmail() {
  try {
    return execFileSync("git", ["config", "user.email"], { cwd: root, encoding: "utf8" }).trim();
  } catch {
    return "";
  }
}

/** `[{ what, re }]`. `what` names the kind of detail, never its value. */
export function patterns() {
  const out = [
    { what: "the home folder", re: new RegExp(escape(homedir())) },
    { what: "the project folder", re: new RegExp(escape(root)) },
    { what: "the username", re: new RegExp(`(?<![A-Za-z0-9])${escape(userInfo().username)}(?![A-Za-z0-9])`) },
  ];
  // "localhost" and the like say nothing about anyone.
  const host = hostname().split(".")[0];
  if (host && !/^(localhost|fedora|builder)$/i.test(host)) {
    out.push({ what: "the computer's name", re: new RegExp(`(?<![A-Za-z0-9])${escape(host)}(?![A-Za-z0-9])`, "i") });
  }
  const email = gitEmail();
  if (email) out.push({ what: "the git email address", re: new RegExp(escape(email), "i") });
  const file = join(root, ".private-patterns");
  if (existsSync(file)) {
    const lines = readFileSync(file, "utf8").split("\n").map((l) => l.trim()).filter((l) => l && !l.startsWith("#"));
    lines.forEach((l, n) => out.push({ what: `.private-patterns, pattern ${n + 1}`, re: new RegExp(l, "i") }));
  }
  return out;
}

/** The kinds of private detail found in `data` (a Buffer or a string). */
export function found(data, list = patterns()) {
  const text = typeof data === "string" ? data : data.toString("latin1");
  return list.filter((p) => p.re.test(text)).map((p) => p.what);
}

/** Every file under `dir` with a private detail in its name or content: `[{ file, what }]`. */
export function foundInTree(dir, list = patterns()) {
  const hits = [];
  const walk = (d) => {
    for (const name of readdirSync(d)) {
      const p = join(d, name);
      const st = lstatSync(p);
      const rel = relative(dir, p);
      for (const what of found(rel, list)) hits.push({ file: rel, what: `${what} (in the name)` });
      if (st.isDirectory()) walk(p);
      else if (st.isFile()) for (const what of found(readFileSync(p), list)) hits.push({ file: rel, what });
    }
  };
  walk(dir);
  return hits;
}
