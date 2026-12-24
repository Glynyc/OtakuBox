#!/usr/bin/env node
// `npm run release:files`, after `npm run release`: puts everything a release needs to offer in
// .release/ (gitignored): the RPM, the AppImage, SHA256SUMS, and the source code that has to be
// offered beside them.
//
// Why: whoever offers a program under the GPL or LGPL also has to offer the exact source it was
// built from, for as long as the program is offered. For version 2.1 of the LGPL it has to be in
// the same place, and Ubuntu's mirrors drop old versions. So a release carries the source itself:
//
//   ubuntu/<package>_<version>/   Ubuntu's source packages of every library in the AppImage, with
//                                 Ubuntu's patches and build settings (debian/rules). FFmpeg's too.
//   ffmpeg/                       how our FFmpeg was configured, and the Containerfile that built it
//   appimage-start/               the AppImage's runtime and the LGPL and BSD parts compiled into it
//   crates/, npm/                 the libraries compiled into OtakuBox itself (RPM and AppImage)
//
// OtakuBox's own source is the public repository at the release's tag; GitHub adds it to the
// release by itself.
//
// Everything is checked: Ubuntu's files against their .dsc, crates against Cargo.lock, npm
// packages against package-lock.json, the runtime's parts against the sums below. Downloads are
// kept in .container/sources, so a second run only fetches what's new.
import { spawnSync, execFileSync } from "node:child_process";
import { createHash } from "node:crypto";
import { copyFileSync, cpSync, existsSync, linkSync, mkdirSync, readdirSync, readFileSync, renameSync, rmSync, statSync, writeFileSync } from "node:fs";
import { basename, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { appImage, buildImage, bundleDir } from "./appimage.mjs";
import { PAGE_PACKAGES, RELEASE, SOURCES } from "./notices.mjs";
import { found, patterns, root } from "./private-check.mjs";

/**
 * The AppImage runtime we've looked at, and what's compiled into it. scripts/release.mjs stops if
 * the AppImage has another one: then read its scripts/common/install-dependencies.sh, and update
 * this and container/appimage-start-licenses.txt.
 */
export const RUNTIME = "fedfad51acc2860b2916a1eef32ba4a500ff31ef";
const RUNTIME_SOURCES = [
  [`type2-runtime-${RUNTIME}.tar.gz`, `https://github.com/AppImage/type2-runtime/archive/${RUNTIME}.tar.gz`, null],
  ["fuse-3.15.0.tar.xz", "https://github.com/libfuse/libfuse/releases/download/fuse-3.15.0/fuse-3.15.0.tar.xz", "70589cfd5e1cff7ccd6ac91c86c01be340b227285c5e200baa284e401eea2ca0"],
  ["squashfuse-0.5.2.tar.gz", "https://github.com/vasi/squashfuse/archive/0.5.2.tar.gz", "db0238c5981dabbd80ee09ae15387f390091668ca060a7bc38047912491443d3"],
];

const hash = (data, how = "sha256", as = "hex") => createHash(how).update(data).digest(as);

/** The source packages named in THIRD-PARTY.txt: `[{ name, version }]`, each once. */
export function sourcePackages(thirdParty) {
  const seen = new Map();
  for (const m of thirdParty.matchAll(/^ {2}source: https:\/\/launchpad\.net\/ubuntu\/\+source\/([^/\s]+)\/(\S+)$/gm)) {
    const p = { name: m[1], version: decodeURIComponent(m[2]) };
    seen.set(`${p.name} ${p.version}`, p);
  }
  return [...seen.values()].sort((a, b) => (a.name < b.name ? -1 : 1));
}

/** The files a .dsc lists, with their SHA-256. */
export function dscFiles(dsc) {
  const block = dsc.match(/^Checksums-Sha256:\s*\n((?: .*\n?)+)/m)?.[1] ?? "";
  return [...block.matchAll(/^ ([0-9a-f]{64}) \d+ (\S+)$/gm)].map((m) => ({ sha256: m[1], name: m[2] }));
}

/** What's wrong with a downloaded source package, or null. */
function wrongPackage(dir) {
  if (!existsSync(dir)) return "missing";
  const dsc = readdirSync(dir).filter((f) => f.endsWith(".dsc"));
  if (dsc.length !== 1) return "no .dsc";
  const files = dscFiles(readFileSync(join(dir, dsc[0]), "utf8"));
  if (!files.length) return "its .dsc lists no files";
  for (const f of files) {
    if (!existsSync(join(dir, f.name))) return `${f.name} is missing`;
    if (hash(readFileSync(join(dir, f.name))) !== f.sha256) return `${f.name} doesn't match its .dsc`;
  }
  return null;
}

const say = (m) => console.log(`[otakubox] ${m}`);
function fail(m) {
  console.error(`\n[otakubox] ${m}`);
  process.exit(1);
}

/** Runs `job` for each item, a few at a time. */
async function each(items, atOnce, job) {
  const todo = [...items];
  await Promise.all(Array.from({ length: atOnce }, async () => {
    while (todo.length) await job(todo.shift());
  }));
}

/** Downloads `url` to `file` unless it's there, and checks it with `right(data)`. */
async function fetchTo(file, url, right) {
  if (existsSync(file) && right(readFileSync(file))) return;
  const answer = await fetch(url, { headers: { "User-Agent": "otakubox-release-script" } });
  if (!answer.ok) fail(`${url}: HTTP ${answer.status}`);
  const data = Buffer.from(await answer.arrayBuffer());
  if (!right(data)) fail(`${url}: the file isn't the expected one`);
  writeFileSync(`${file}.part`, data);
  renameSync(`${file}.part`, file);
}

/** For the release page: whoever downloads a package has to see where its source is. */
const PAGE = (version) => `First public release. OtakuBox is a Linux library app for DLsite works. It is unofficial and not affiliated with DLsite.

- **Fedora:** \`otakubox-${version}-1.x86_64.rpm\`
- **Other distributions:** \`otakubox_${version}_amd64.AppImage\` (needs glibc 2.35 or newer)

The [README](https://github.com/Glynyc/OtakuBox/blob/v${version}/README.md) has the install steps and known issues.

**Source code:** OtakuBox's own is "Source code" below. That of the other free software in the packages is \`${SOURCES}\`. You don't need either to use OtakuBox.
`;

const README = (packages, crates) => `Source code for the OtakuBox packages
=====================================

This belongs to the OtakuBox RPM and AppImage at ${RELEASE}
OtakuBox's own source is the repository at that tag ("Source code" on the same page), under the
GNU General Public License, version 3 or later. This archive has the source of everything else in
the packages, in the exact versions used. All of it can be used, changed and shared under each
part's own licence.

ubuntu/           The libraries in the AppImage: ${packages} source packages from Ubuntu 22.04, as Ubuntu
                  published them. To build one: dpkg-source -x <name>.dsc, then dpkg-buildpackage
                  in its folder. The build settings are in its debian/rules.
ffmpeg/           The AppImage's FFmpeg was built by OtakuBox from ubuntu/ffmpeg_*, with Ubuntu's
                  patches, sound decoders only. appimage.Containerfile has the exact commands and
                  configure.txt what they set up.
appimage-start/   The AppImage's runtime (type2-runtime), and libfuse and squashfuse, which are
                  compiled into it. Its scripts/ and patches/ show how. The rest of it (musl, zlib,
                  Zstandard, mimalloc) is Alpine Linux 3.21's, under licences that only ask for
                  their notices, which are in the AppImage.
crates/           The Rust libraries compiled into OtakuBox: ${crates} original files from crates.io. Cargo
                  downloads the same ones by itself, checked against src-tauri/Cargo.lock.
npm/              The JavaScript libraries built into OtakuBox's page, from npmjs.com.

To build the packages, see CONTRIBUTING.md in OtakuBox's source: "npm run release" uses exactly
these versions. A changed library can be put into the AppImage by unpacking it
(--appimage-extract), replacing the file under squashfs-root/usr/lib, and running
squashfs-root/AppRun.
`;

async function main() {
  const { version } = JSON.parse(readFileSync(join(root, "package.json"), "utf8"));
  const rpm = join(root, "src-tauri", "target", "release", "bundle", "rpm", `otakubox-${version}-1.x86_64.rpm`);
  const app = appImage();
  if (!existsSync(rpm) || !app) fail("The RPM or the AppImage isn't there. Run `npm run release` first.");
  const share = join(bundleDir, "otakubox.AppDir", "usr", "share", "doc");
  if (!existsSync(share)) fail(`${share} is missing: run \`npm run release\` again.`);
  const image = await buildImage();
  if (!image) process.exit(1);

  const cache = join(root, ".container", "sources");
  for (const d of ["ubuntu", "crates", "npm", "appimage-start"]) mkdirSync(join(cache, d), { recursive: true });

  // Ubuntu's source packages: from Ubuntu (apt checks the signatures), or from Launchpad, which
  // keeps the versions that Ubuntu's mirrors have dropped.
  const packages = sourcePackages(readFileSync(join(share, "otakubox", "THIRD-PARTY.txt"), "utf8"));
  if (packages.length < 50) fail(`Only ${packages.length} source packages in THIRD-PARTY.txt; something is wrong with it.`);
  const folder = (p) => `${p.name}_${p.version.replace(":", "%3A")}`;
  const missing = packages.filter((p) => wrongPackage(join(cache, "ubuntu", folder(p))));
  if (missing.length) {
    say(`Downloading ${missing.length} of ${packages.length} Ubuntu source packages…`);
    const script = `
set -u
apt-get update > /dev/null 2>&1
get() {
  rm -rf "/out/$1"; mkdir -p "/out/$1"; cd "/out/$1"
  apt-get -o APT::Sandbox::User=root source --download-only "$2=$3" > /dev/null 2>&1 && ls *.dsc > /dev/null 2>&1 && return
  rm -f ./*
  base="https://launchpad.net/ubuntu/+archive/primary/+sourcefiles/$2/$(printf %s "$3" | sed 's/:/%3A/')"
  dsc="$2_$(printf %s "$3" | sed 's/^[0-9]*://').dsc"
  curl -fsSLO --retry 3 "$base/$dsc" || return
  sed -n '/^Checksums-Sha256:/,/^[^ ]/s/^ [0-9a-f]* [0-9]* //p' "$dsc" | while read -r f; do curl -fsSL --retry 3 -o "$f" "$base/$f"; done
  echo "[otakubox]   $2 $3: from Launchpad"
}
export -f get
xargs -P 6 -L 1 bash -c 'get "$@"' _
`;
    const run = spawnSync("podman", ["run", "--rm", "-i", "--security-opt", "label=disable", "-v", `${join(cache, "ubuntu")}:/out`, image, "bash", "-c", script], {
      input: missing.map((p) => `${folder(p)} ${p.name} ${p.version}\n`).join(""), stdio: ["pipe", "inherit", "inherit"],
    });
    if (run.status !== 0) say("Some downloads failed; checking what's there…");
  }
  const bad = packages.map((p) => [p, wrongPackage(join(cache, "ubuntu", folder(p)))]).filter(([, w]) => w);
  if (bad.length) fail(`These source packages aren't complete:\n  ${bad.map(([p, w]) => `${p.name} ${p.version}: ${w}`).join("\n  ")}`);

  for (const [name, url, sum] of RUNTIME_SOURCES) await fetchTo(join(cache, "appimage-start", name), url, (d) => (sum ? hash(d) === sum : d.length > 10_000));

  // The crates of a Linux build, with those that only run during it.
  const lock = readFileSync(join(root, "src-tauri", "Cargo.lock"), "utf8");
  const sums = new Map([...lock.matchAll(/name = "([^"]+)"\nversion = "([^"]+)"\nsource = "registry[^"]*"\nchecksum = "([0-9a-f]{64})"/g)].map((m) => [`${m[1]}-${m[2]}`, m[3]]));
  const meta = JSON.parse(execFileSync("cargo", ["metadata", "--format-version", "1", "--locked", "--filter-platform", "x86_64-unknown-linux-gnu"], { cwd: join(root, "src-tauri"), encoding: "utf8", maxBuffer: 256 << 20 }));
  const inBuild = new Set(meta.resolve.nodes.map((n) => n.id));
  const crates = meta.packages.filter((p) => p.source && inBuild.has(p.id)).map((p) => ({ name: p.name, id: `${p.name}-${p.version}`, version: p.version }));
  for (const c of crates) if (!sums.has(c.id)) fail(`${c.id} isn't in Cargo.lock with a checksum.`);
  await each(crates, 4, (c) => fetchTo(join(cache, "crates", `${c.id}.crate`), `https://static.crates.io/crates/${c.name}/${c.id}.crate`, (d) => hash(d) === sums.get(c.id)));

  const npm = JSON.parse(readFileSync(join(root, "package-lock.json"), "utf8")).packages;
  const page = PAGE_PACKAGES.map((n) => ({ ...npm[`node_modules/${n}`], file: `${n.replace(/^@/, "").replace("/", "-")}-${npm[`node_modules/${n}`].version}.tgz` }));
  for (const p of page) await fetchTo(join(cache, "npm", p.file), p.resolved, (d) => `sha512-${hash(d, "sha512", "base64")}` === p.integrity);

  // Everything of this release, and nothing left over from an older one.
  const out = join(root, ".release");
  rmSync(out, { recursive: true, force: true });
  const top = basename(SOURCES, ".tar");
  const tree = join(out, top);
  mkdirSync(tree, { recursive: true });
  const put = (from, to) => {
    mkdirSync(join(tree, to), { recursive: true });
    linkSync(from, join(tree, to, basename(from)));
  };
  for (const p of packages) for (const f of readdirSync(join(cache, "ubuntu", folder(p)))) put(join(cache, "ubuntu", folder(p), f), `ubuntu/${folder(p)}`);
  for (const c of crates) put(join(cache, "crates", `${c.id}.crate`), "crates");
  for (const p of page) put(join(cache, "npm", p.file), "npm");
  for (const [name] of RUNTIME_SOURCES) put(join(cache, "appimage-start", name), "appimage-start");
  cpSync(join(share, "ffmpeg"), join(tree, "ffmpeg"), { recursive: true });
  copyFileSync(join(root, "container", "appimage.Containerfile"), join(tree, "ffmpeg", "appimage.Containerfile"));
  copyFileSync(join(share, "otakubox", "THIRD-PARTY.txt"), join(tree, "THIRD-PARTY.txt"));
  writeFileSync(join(tree, "README.txt"), README(packages.length, crates.length));
  // Only what we wrote: the rest is other people's published files.
  for (const f of ["README.txt", "THIRD-PARTY.txt", "ffmpeg/configure.txt", "ffmpeg/appimage.Containerfile"]) {
    const what = found(readFileSync(join(tree, f)), patterns());
    if (what.length) fail(`${f} in the source archive contains ${what.join(", ")}.`);
  }
  const tar = join(out, SOURCES);
  execFileSync("tar", ["--sort=name", "--owner=0", "--group=0", "--numeric-owner", "--mode=u=rwX,go=rX", "--mtime=@0", "-cf", tar, "-C", out, top]);
  rmSync(tree, { recursive: true });

  copyFileSync(rpm, join(out, basename(rpm)));
  copyFileSync(app, join(out, basename(app)));
  const files = [basename(rpm), basename(app), SOURCES];
  writeFileSync(join(out, "SHA256SUMS"), files.map((f) => `${hash(readFileSync(join(out, f)))}  ${f}\n`).join(""));

  writeFileSync(join(out, "release-page.md"), PAGE(version));

  const size = statSync(tar).size;
  if (size >= 2 ** 31) fail(`${SOURCES} is too large for a GitHub release (2 GB per file).`);
  say(`Source: ${packages.length} Ubuntu packages, the AppImage's runtime, ${crates.length} crates and ${page.length} npm packages, all checked.`);
  say(`To upload, all from ${out}:`);
  for (const f of [...files, "SHA256SUMS"]) console.log(`  ${f}  (${(statSync(join(out, f)).size / 1e6).toFixed(1)} MB)`);
  say("release-page.md is the text for the release page; it isn't uploaded.");
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) await main();
