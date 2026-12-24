#!/usr/bin/env node
// Writes the notices for everything third-party in the packages, and stops the build if
// something in them can't be shipped under GPL-3.0-or-later or hasn't been looked at.
//
// For the AppImage, inside the build container (scripts/appimage.mjs): `node scripts/notices.mjs <AppDir>`.
// For the RPM, on this machine (scripts/release.mjs): `rpmNotices`. It only needs those of the
// program itself, because its other libraries are Fedora's own packages.
//
// In the AppImage:
//   usr/share/doc/otakubox/THIRD-PARTY.txt   every library and plugin, its licence and its source
//   usr/share/doc/otakubox/PROGRAM-LICENSES.txt  the libraries compiled into OtakuBox itself
//   usr/share/doc/otakubox/RUST-LICENSES.html  Rust's standard library, also compiled into it
//   usr/share/doc/otakubox/APPIMAGE-LICENSES.txt  the AppImage's own start
//   usr/share/doc/otakubox/LICENSE           OtakuBox's own
//   usr/share/doc/<package>/copyright        each Ubuntu package's own notice
//   usr/share/common-licenses/               the licence texts those notices refer to
import { execFileSync } from "node:child_process";
import { copyFileSync, cpSync, existsSync, lstatSync, mkdirSync, readdirSync, readFileSync, writeFileSync } from "node:fs";
import { basename, dirname, join, relative, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const root = resolve(dirname(fileURLToPath(import.meta.url)), "..");
const { version } = JSON.parse(readFileSync(join(root, "package.json"), "utf8"));
/** Where the packages and their source are offered, side by side. */
export const RELEASE = `https://github.com/Glynyc/OtakuBox/releases/tag/v${version}`;
export const SOURCES = `otakubox-${version}-sources.tar`;
/** The npm packages that end up in the page (scripts/notices.test.mjs checks the list). */
export const PAGE_PACKAGES = ["@tauri-apps/api", "esm-env", "svelte"];

/**
 * What `linuxdeploy-plugin-gstreamer` writes, in our own words: that project has no licence, so
 * its script can't be shipped.
 */
const GSTREAMER_HOOK = `# Part of OtakuBox (GPL-3.0-or-later). The AppImage's own GStreamer, and nothing of the system's:
# a plugin made for another GStreamer version could crash this one.
export GST_PLUGIN_PATH_1_0="\${APPDIR}/usr/lib/gstreamer-1.0"
export GST_PLUGIN_SYSTEM_PATH_1_0="\${APPDIR}/usr/lib/gstreamer-1.0"
export GST_PLUGIN_SCANNER_1_0="\${APPDIR}/usr/lib/gstreamer1.0/gstreamer-1.0/gst-plugin-scanner"
export GST_PTP_HELPER_1_0="\${APPDIR}/usr/lib/gstreamer1.0/gstreamer-1.0/gst-ptp-helper"
export GST_REGISTRY_REUSE_PLUGIN_SCANNER="no"
`;

/** Packages whose notice isn't in Debian's machine-readable form, read by hand. */
export const PLAIN = {
  "libatk1.0-0": "LGPL-2.0-or-later",
  "libatomic1": "GPL-3.0-or-later with GCC runtime exception",
  "libavahi-client3": "LGPL-2.1-or-later",
  "libavahi-common3": "LGPL-2.1-or-later",
  "libcairo-gobject2": "LGPL-2.1 or MPL-1.1",
  "libcairo2": "LGPL-2.1 or MPL-1.1",
  "libdw1": "LGPL-3.0-or-later or GPL-2.0-or-later",
  "libwayland-cursor0": "MIT (X11)",
  "libwayland-egl1": "MIT (X11)",
  "libwayland-server0": "MIT (X11)",
  "gir1.2-atk-1.0": "LGPL-2.0-or-later",
  "libglib2.0-dev": "LGPL-2.1-or-later",
  "libelf1": "LGPL-3.0-or-later or GPL-2.0-or-later",
  "libffi8": "MIT",
  "libgcrypt20": "LGPL-2.1-or-later",
  "libglib2.0-0": "LGPL-2.1-or-later",
  "libgnutls30": "LGPL-2.1-or-later",
  "libgomp1": "GPL-3.0-or-later with GCC runtime exception",
  "libgssapi-krb5-2": "MIT (Kerberos)",
  "libk5crypto3": "MIT (Kerberos)",
  "libkrb5-3": "MIT (Kerberos)",
  "libkrb5support0": "MIT (Kerberos)",
  "libjpeg-turbo8": "IJG, BSD-3-Clause and Zlib",
  "libogg0": "BSD-3-Clause",
  "libopus0": "BSD-3-Clause",
  "liborc-0.4-0": "BSD-2-Clause and BSD-3-Clause",
  "libpcre2-8-0": "BSD-3-Clause",
  "libpcre3": "BSD-3-Clause",
  "libpixman-1-0": "MIT",
  "libproxy1v5": "LGPL-2.1-or-later",
  "libselinux1": "public domain",
  "libsnappy1v5": "BSD-3-Clause",
  "libspeex1": "BSD-3-Clause",
  "libtasn1-6": "LGPL-2.1-or-later",
  "libtiff5": "libtiff (MIT-like)",
  "libwebp7": "BSD-3-Clause",
  "libwebpdemux2": "BSD-3-Clause",
  "libwebpmux3": "BSD-3-Clause",
  "libxslt1.1": "MIT",
  "libxkbcommon0": "MIT",
};
for (const p of ["libxau6", "libxcb-randr0", "libxcb-render0", "libxcb-shm0", "libxcomposite1", "libxcursor1", "libxdamage1", "libxdmcp6", "libxext6", "libxfixes3", "libxi6", "libxinerama1", "libxrandr2", "libxrender1"]) PLAIN[p] = "MIT (X11)";

/**
 * Licences that can't be combined with GPL-3.0-or-later, or that need a look: GPL version 2
 * only, advertising clauses, MPL 1.1 alone, non-free ones.
 */
const STRICT = /^(GPL-2|GPL-2\.0|GPL-2 with.*|BSD-4-clause.*|.*advertising.*|MPL-1\.[01]|CC-BY.*|custom|other.*|noderivs|.*non-?free.*|SWL|cipic|listen.*)$/i;

/** Packages with such a licence somewhere in their source, and why the file we ship is fine. */
export const REVIEWED = {
  "libapparmor1": "GPL-2 only: AppArmor profiles, not the library (LGPL-2.1+)",
  "libatk-bridge2.0-0": "GPL-2: the Debian packaging only",
  "libatspi2.0-0": "GPL-2: the Debian packaging only",
  "libblkid1": "GPL-2 only and BSD-4-clause: util-linux's command-line tools, not libblkid (LGPL-2.1+)",
  "libmount1": "GPL-2 only and BSD-4-clause: util-linux's command-line tools, not libmount (LGPL-2.1+)",
  "libbz2-1.0": "GPL-2: the Debian packaging only",
  "libevdev2": "GPL-2: a kernel header with its syscall exception; the library is MIT",
  "libhogweed6": "GPL-2: a manual page of a tool",
  "libnettle8": "GPL-2: a manual page of a tool",
  "liblz4-1": "GPL-2: example programs; the library is BSD-2-Clause",
  "liblzma5": "GPL-2: a Doxygen file; the library is public domain",
  "libsystemd0": "GPL-2: kernel headers with their syscall exception; the library is LGPL-2.1+",
  "libudev1": "GPL-2: kernel headers with their syscall exception; the library is LGPL-2.1+",
  "libzstd1": "dual-licensed: BSD-3-Clause or GPL-2; used under BSD-3-Clause",
  "libgtk-3-0": "SWL: the Tk text widget's permissive licence; the others are Windows headers",
  "libgtk-3-common": "SWL: the Tk text widget's permissive licence; the others are Windows headers",
  "gir1.2-gtk-3.0": "SWL: the Tk text widget's permissive licence; the others are Windows headers",
  "librsvg2-2": "CC-BY-3.0: an example of a library it uses, not built",
  "librsvg2-common": "CC-BY-3.0: an example of a library it uses, not built",
  "librsvg2-dev": "CC-BY-3.0: an example of a library it uses, not built",
  "gir1.2-rsvg-2.0": "CC-BY-3.0: an example of a library it uses, not built",
  "libbsd0": "BSD-4-clause: manual pages, not the library",
  "gstreamer1.0-plugins-bad": "MPL-1.1 alone: the DVD plugin, which isn't in the AppImage",
  "libgstreamer-plugins-bad1.0-0": "MPL-1.1 alone: the DVD plugin, which isn't in the AppImage",
  "libpulse0": "permissive notices on parts of the sound server",
  "libpng16-16": "advertising clause: example programs, also offered under GPL-2+",
  "libcap2": "dual-licensed: BSD-3-Clause or GPL-2; used under BSD-3-Clause",
  "libwebkit2gtk-4.1-0": "BSD-4-clause-valgrind: Valgrind's header, whose fourth clause isn't about advertising",
  "libjavascriptcoregtk-4.1-0": "BSD-4-clause-valgrind: Valgrind's header, whose fourth clause isn't about advertising",
};

/** What isn't from an Ubuntu package. */
const OTHERS = [
  { files: /^usr\/lib\/lib(avcodec|avformat|avutil|avfilter|swresample|swscale)\.so/, name: "FFmpeg", dir: "/opt/ffmpeg/share" },
];
const OURS = /^(usr\/bin\/otakubox|usr\/share\/icons\/hicolor\/.*otakubox\.png|usr\/share\/applications\/otakubox\.desktop|otakubox\.(png|desktop)|\.DirIcon)$/;
/** Made during the build from files that are listed anyway. */
const GENERATED = /(gschemas\.compiled|giomodule\.cache|immodules\.cache|loaders\.cache)$/;
const START = /^(AppRun|AppRun\.wrapped|apprun-hooks\/.*)$/;

/** The licence names of a machine-readable notice, or null if it isn't one. */
export function licences(text) {
  if (!/^Format:/m.test(text.slice(0, 2000)) || !/^Files:/m.test(text)) return null;
  const names = new Set();
  for (const stanza of text.split(/\n\s*\n/)) {
    if (!/^Files:/m.test(stanza) || /^Files:\s*debian\/\*\s*$/m.test(stanza)) continue;
    const l = stanza.match(/^License:[ \t]*(\S.*)$/im)?.[1].trim();
    if (l) names.add(l);
  }
  return names.size ? [...names].sort() : null;
}

/** The names that need a look. "A or B" is fine when one side is. */
export function strict(names) {
  return names.filter((n) => n.split(/\s+(?:or|\|)\s+/i).every((side) => side.split(/\s*(?:,|\band\b)\s*/i).some((part) => STRICT.test(part.trim()))));
}

function walk(dir, base = dir, out = []) {
  for (const n of readdirSync(dir)) {
    const p = join(dir, n);
    if (lstatSync(p).isDirectory()) walk(p, base, out);
    else out.push(relative(base, p));
  }
  return out;
}

function main(appDir) {
  const problems = [];
  // Which package has a file of this name.
  const owners = new Map();
  const info = "/var/lib/dpkg/info";
  for (const f of readdirSync(info).filter((f) => f.endsWith(".list"))) {
    const pkg = f.slice(0, -5).replace(/:.*$/, "");
    for (const line of readFileSync(join(info, f), "utf8").split("\n")) {
      const name = basename(line);
      if (!name) continue;
      const old = owners.get(name);
      if (!old || (old.endsWith("-dev") && !pkg.endsWith("-dev"))) owners.set(name, pkg);
    }
  }

  const packages = new Map(); // package → files
  const others = new Map();
  for (const f of walk(appDir)) {
    if (/^usr\/share\/(doc|common-licenses)\//.test(f) || OURS.test(f) || GENERATED.test(f) || START.test(f)) continue;
    const other = OTHERS.find((o) => o.files.test(f));
    const key = other ? other.name : owners.get(basename(f));
    if (!key) {
      problems.push(`${f}: no package has it`);
      continue;
    }
    const map = other ? others : packages;
    map.set(key, [...(map.get(key) ?? []), f]);
  }

  const doc = join(appDir, "usr", "share", "doc");
  const own = join(doc, "otakubox");
  mkdirSync(own, { recursive: true });
  cpSync("/usr/share/common-licenses", join(appDir, "usr", "share", "common-licenses"), { recursive: true, dereference: true });

  const lines = [];
  for (const [pkg, files] of [...packages].sort()) {
    const notice = `/usr/share/doc/${pkg}/copyright`;
    if (!existsSync(notice)) {
      problems.push(`${pkg}: has no notice`);
      continue;
    }
    const names = PLAIN[pkg] ? [PLAIN[pkg]] : licences(readFileSync(notice, "utf8"));
    if (!names) {
      problems.push(`${pkg}: its licence has to be read by hand (${notice}), then added to PLAIN`);
      continue;
    }
    const odd = PLAIN[pkg] ? [] : strict(names);
    if (odd.length && !REVIEWED[pkg]) problems.push(`${pkg}: ${odd.join("; ")} needs a look, then a reason in REVIEWED`);
    mkdirSync(join(doc, pkg), { recursive: true });
    copyFileSync(notice, join(doc, pkg, "copyright"));
    const [version, source] = execFileSync("dpkg-query", ["-W", "-f", "${Version}\t${source:Package} ${source:Version}\n", pkg], { encoding: "utf8" }).split("\n")[0].split("\t");
    const [src, srcVersion] = source.split(" ");
    const libs = files.filter((f) => /\.so/.test(f) || f.includes("gst-")).map((f) => basename(f));
    lines.push(
      `${pkg} ${version}`,
      `  licences in its source: ${names.join("; ")}`,
      ...(odd.length ? [`  note: ${REVIEWED[pkg]}`] : []),
      `  files: ${libs.length ? libs.join(" ") : `${files.length} data files`}`,
      `  source: https://launchpad.net/ubuntu/+source/${src}/${srcVersion.replace(/^\d+:/, (e) => encodeURIComponent(e))}`,
      "",
    );
  }

  const ffmpeg = others.get("FFmpeg") ?? [];
  if (packages.has("libzvbi0")) problems.push("libzvbi0 is GPL version 2 only in part: Ubuntu's own FFmpeg was bundled instead of ours");
  if (ffmpeg.length) {
    const share = "/opt/ffmpeg/share";
    const version = readFileSync(join(share, "version"), "utf8").trim();
    mkdirSync(join(doc, "ffmpeg"), { recursive: true });
    for (const f of ["copyright", "COPYING.LGPLv2.1", "configure.txt"]) copyFileSync(join(share, f), join(doc, "ffmpeg", f));
    lines.push(
      `FFmpeg ${version}, built by OtakuBox with sound decoders only`,
      "  licence: LGPL-2.1-or-later (no GPL parts; see doc/ffmpeg/configure.txt)",
      `  files: ${ffmpeg.map((f) => basename(f)).join(" ")}`,
      `  source: https://launchpad.net/ubuntu/+source/ffmpeg/${encodeURIComponent(version)}`,
      "  build commands: container/appimage.Containerfile in OtakuBox's source",
      "",
    );
  } else problems.push("our own FFmpeg isn't in the AppImage");

  writeFileSync(join(appDir, "apprun-hooks", "linuxdeploy-plugin-gstreamer.sh"), GSTREAMER_HOOK);
  copyFileSync(join(root, "container", "appimage-start-licenses.txt"), join(own, "APPIMAGE-LICENSES.txt"));
  const program = programLicences(own, problems);
  rustLicences(own, problems);
  writeFileSync(
    join(own, "THIRD-PARTY.txt"),
    `Third-party software in the OtakuBox AppImage
=============================================

OtakuBox is free software under the GNU General Public License, version 3 or later (LICENSE,
beside this file). Its source: https://github.com/Glynyc/OtakuBox

The AppImage also holds the software below. Each package's full notice is in
usr/share/doc/<package>/copyright, and the licence texts are in usr/share/common-licenses/. To
read them, run the AppImage with --appimage-extract.

The source code of everything here, in exactly these versions, is offered free of charge in the
same place as the AppImage: ${SOURCES} at
${RELEASE}
How each part was built is in there too. (The "source" addresses below are Ubuntu's own copies.)

The libraries are Ubuntu 22.04's builds, except FFmpeg. Packing them only set where they look for
each other and removed debugging symbols. The licences listed are all those named in a package's
source, including ones that only cover its tools or tests.

The libraries compiled into the program itself (${program} of them) are in PROGRAM-LICENSES.txt, and
those of Rust's standard library in RUST-LICENSES.html. The start of the AppImage (its runtime,
AppRun and apprun-hooks) comes from the AppImage project and linuxdeploy, under the MIT licence;
the runtime contains libfuse (LGPL-2.1) and other libraries. All of it is in APPIMAGE-LICENSES.txt.
apprun-hooks/linuxdeploy-plugin-gstreamer.sh is OtakuBox's own.

---------------------------------------------------------------------------

${lines.join("\n")}`,
  );
  copyFileSync(join(root, "LICENSE"), join(own, "LICENSE"));

  if (problems.length) {
    console.error(`[otakubox] The AppImage's licences need attention:\n  ${problems.join("\n  ")}`);
    process.exit(1);
  }
  console.log(`[otakubox] Licences: ${packages.size} Ubuntu packages, FFmpeg and ${program} built-in libraries, all fine to ship under GPL-3.0-or-later.`);
}

/** Licences of what's compiled into the program: Rust crates and the page's JavaScript. */
const FINE = /^(MIT|MIT-0|Apache-2\.0|Apache-2\.0 WITH LLVM-exception|BSD-[123]-Clause|0BSD|ISC|Zlib|Unicode-3\.0|Unlicense|CC0-1\.0|BSL-1\.0|MPL-2\.0|CDLA-Permissive-2\.0|LGPL-2\.1-or-later|GPL-3\.0-or-later)$/;
export function fine(spdx) {
  return spdx.replace(/[()]/g, "").split(/ AND /).every((all) => all.split(/ OR |\s*\/\s*/).some((one) => FINE.test(one.trim())));
}

/** The licence files of a library, also those of what it has copied from others. */
function licenceFiles(dir, deep = true) {
  const out = [];
  for (const f of readdirSync(dir).sort()) {
    const p = join(dir, f);
    if (lstatSync(p).isDirectory()) {
      if (deep && !/^(node_modules|tests?|benches|examples|docs?|target|\.git)$/.test(f)) out.push(...licenceFiles(p));
    } else if (/^(licen[sc]e|copying|unlicense|notice|copyright)/i.test(f) && !/\.(rs|js|ts|toml|json|cmake|py)$/i.test(f)) out.push(p);
  }
  return out;
}

/** Rust's own notice for its standard library, which is in every Rust program. */
function rustLicences(dir, problems) {
  const file = join(execFileSync("rustc", ["--print", "sysroot"], { encoding: "utf8" }).trim(), "share", "doc", "rust", "COPYRIGHT-library.html");
  if (existsSync(file)) copyFileSync(file, join(dir, "RUST-LICENSES.html"));
  else problems.push(`Rust's notice for its standard library is missing (${file})`);
}

/**
 * The notices the RPM needs, into `dir`; returns what's wrong. Fedora's Rust leaves the libraries
 * inside the standard library out of its notice, so `rustNotice` is the build container's.
 */
export function rpmNotices(dir, rustNotice) {
  const problems = [];
  mkdirSync(dir, { recursive: true });
  const n = programLicences(dir, problems);
  writeFileSync(join(dir, "RUST-LICENSES.html"), rustNotice);
  copyFileSync(join(root, "LICENSE"), join(dir, "LICENSE"));
  return { n, problems };
}

function programLicences(dir, problems) {
  const meta = JSON.parse(
    execFileSync("cargo", ["metadata", "--format-version", "1", "--locked", "--filter-platform", "x86_64-unknown-linux-gnu"], {
      cwd: join(root, "src-tauri"), encoding: "utf8", maxBuffer: 256 << 20,
    }),
  );
  const nodes = new Map(meta.resolve.nodes.map((n) => [n.id, n]));
  const used = new Set();
  const todo = [meta.resolve.root];
  while (todo.length) {
    const id = todo.pop();
    if (used.has(id)) continue;
    used.add(id);
    for (const d of nodes.get(id).deps) if (d.dep_kinds.some((k) => k.kind === null)) todo.push(d.pkg);
  }
  const list = meta.packages
    .filter((p) => used.has(p.id) && p.id !== meta.resolve.root)
    .map((p) => ({ name: `${p.name} ${p.version}`, licence: p.license ?? "", dir: dirname(p.manifest_path), authors: p.authors, home: p.repository ?? `https://crates.io/crates/${p.name}` }));
  for (const n of PAGE_PACKAGES) {
    const dir = join(root, "node_modules", n);
    const p = JSON.parse(readFileSync(join(dir, "package.json"), "utf8"));
    list.push({ name: `${n} ${p.version}`, licence: p.license, dir, authors: ["its contributors"], home: `https://www.npmjs.com/package/${n}` });
  }
  const texts = new Map(); // text → the libraries it's for
  const own = (l) => licenceFiles(l.dir).map((f) => readFileSync(f, "utf8").replace(/\r/g, "").trim()).filter(Boolean);
  // The full text of a licence, as one of the other libraries has it.
  const textOf = (spdx) => {
    const start = { "MPL-2.0": /^Mozilla Public License Version 2\.0/i, "Apache-2.0": /^\s*Apache License\s+Version 2\.0/ }[spdx];
    if (!start) return null;
    for (const l of list) for (const t of own(l)) if (start.test(t)) return t;
    return null;
  };
  for (const l of list) {
    if (!fine(l.licence)) problems.push(`${l.name}: "${l.licence}" needs a look`);
    const found = own(l);
    // Some leave the text out of their package; their notice is then their authors' names.
    if (!found.length) {
      const who = l.authors.join(", ") || `the ${l.name} contributors`;
      if (/MIT/.test(l.licence)) found.push(MIT(who));
      else if (l.licence === "BSD-3-Clause") found.push(BSD3(who));
      else {
        const text = textOf(l.licence);
        if (text) found.push(`Copyright (c) ${who}\n\n${text}`);
        else problems.push(`${l.name}: its package has no licence text, and "${l.licence}" isn't one we have`);
      }
    }
    for (const t of found) texts.set(t, [...(texts.get(t) ?? []), l.name]);
  }
  writeFileSync(
    join(dir, "PROGRAM-LICENSES.txt"),
    `Libraries compiled into OtakuBox
================================

OtakuBox is free software under the GNU General Public License, version 3 or later. Its source
code and that of these libraries, in exactly these versions, is offered free of charge in the same
place as the packages: ${SOURCES} and the source of OtakuBox itself, at
${RELEASE}

${list.map((l) => `${l.name}: ${l.licence}\n    ${l.home}`).join("\n")}


Their notices
=============

${[...texts].map(([t, names]) => `${"-".repeat(75)}\nFor: ${[...new Set(names)].join(", ")}\n\n${t}\n`).join("\n")}`,
  );
  return list.length;
}

function BSD3(who) {
  return `Copyright (c) ${who}

Redistribution and use in source and binary forms, with or without modification, are permitted
provided that the following conditions are met:

1. Redistributions of source code must retain the above copyright notice, this list of conditions
   and the following disclaimer.
2. Redistributions in binary form must reproduce the above copyright notice, this list of
   conditions and the following disclaimer in the documentation and/or other materials provided
   with the distribution.
3. Neither the name of the copyright holder nor the names of its contributors may be used to
   endorse or promote products derived from this software without specific prior written permission.

THIS SOFTWARE IS PROVIDED BY THE COPYRIGHT HOLDERS AND CONTRIBUTORS "AS IS" AND ANY EXPRESS OR
IMPLIED WARRANTIES, INCLUDING, BUT NOT LIMITED TO, THE IMPLIED WARRANTIES OF MERCHANTABILITY AND
FITNESS FOR A PARTICULAR PURPOSE ARE DISCLAIMED. IN NO EVENT SHALL THE COPYRIGHT HOLDER OR
CONTRIBUTORS BE LIABLE FOR ANY DIRECT, INDIRECT, INCIDENTAL, SPECIAL, EXEMPLARY, OR CONSEQUENTIAL
DAMAGES (INCLUDING, BUT NOT LIMITED TO, PROCUREMENT OF SUBSTITUTE GOODS OR SERVICES; LOSS OF USE,
DATA, OR PROFITS; OR BUSINESS INTERRUPTION) HOWEVER CAUSED AND ON ANY THEORY OF LIABILITY, WHETHER
IN CONTRACT, STRICT LIABILITY, OR TORT (INCLUDING NEGLIGENCE OR OTHERWISE) ARISING IN ANY WAY OUT
OF THE USE OF THIS SOFTWARE, EVEN IF ADVISED OF THE POSSIBILITY OF SUCH DAMAGE.`;
}

function MIT(who) {
  return `Copyright (c) ${who}

Permission is hereby granted, free of charge, to any person obtaining a copy of this software and
associated documentation files (the "Software"), to deal in the Software without restriction,
including without limitation the rights to use, copy, modify, merge, publish, distribute,
sublicense, and/or sell copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all copies or
substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR IMPLIED, INCLUDING BUT
NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND
NONINFRINGEMENT. IN NO EVENT SHALL THE AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM,
DAMAGES OR OTHER LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM, OUT
OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE SOFTWARE.`;
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) main(resolve(process.argv[2]));
