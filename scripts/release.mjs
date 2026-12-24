#!/usr/bin/env node
// `npm run release`: builds the packages for publishing, the RPM and the AppImage. Only one of
// them: `npm run release -- --bundles rpm` (or `appimage`). Other tauri build arguments go after
// `--` too.
//
// The RPM is built on this machine (Fedora). The AppImage is built in an Ubuntu 22.04 container
// (scripts/appimage.mjs) so it runs on older distributions; the build fails if anything in it
// needs a glibc newer than 2.35 (scripts/glibc-check.mjs), has a licence that can't be shipped
// (scripts/notices.mjs), or if its start scripts set a variable that games would inherit.
//
// The RPM gets the notices of the libraries compiled into the program, in
// /usr/share/licenses/otakubox. The files a release has to offer, with the source code, are then
// collected by `npm run release:files` (scripts/sources.mjs).
//
// Rust embeds source paths in release binaries (panic locations of every dependency), which
// would publish the build machine's home folder and username. RUSTFLAGS remaps them to
// neutral paths, and the result is checked afterwards (scripts/private-check.mjs): the build
// fails if the binary, the package's own details (build host, packager, scripts, file owners)
// or any file inside it names the home folder, the project folder, the username, the
// computer or the git email address.
import { spawn, spawnSync, execFileSync } from "node:child_process";
import { createHash } from "node:crypto";
import { existsSync, mkdtempSync, readdirSync, readFileSync, rmSync } from "node:fs";
import { homedir, tmpdir } from "node:os";
import { basename, join, resolve } from "node:path";
import { appImage, buildAppImage, buildImage, targetDir as appImageTarget } from "./appimage.mjs";
import { MAX_GLIBC, checkTree } from "./glibc-check.mjs";
import { rpmNotices } from "./notices.mjs";
import { found, foundInTree, patterns, root } from "./private-check.mjs";
import { RUNTIME } from "./sources.mjs";

const say = (m) => console.log(`[otakubox] ${m}`);
const fail = (m) => {
  console.error(`\n[otakubox] ${m}`);
  process.exit(1);
};

if (process.platform !== "linux") fail("OtakuBox is built for Linux only.");

const home = homedir();
const cargoHome = process.env.CARGO_HOME ? resolve(root, process.env.CARGO_HOME) : join(home, ".cargo");
// When several prefixes match, rustc applies the last one, so the longest goes last (Cargo's
// home may be inside the project).
const remaps = [
  [home, "/home/builder"],
  [cargoHome, "/build/cargo"],
  [root, "/build/otakubox"],
].sort((a, b) => a[0].length - b[0].length);
const rustflags = [process.env.RUSTFLAGS ?? "", ...remaps.map(([from, to]) => `--remap-path-prefix=${from}=${to}`)]
  .join(" ")
  .trim();

// `--bundles a,b` or `--bundles=a,b` narrows the build; the rest goes to tauri.
const argv = process.argv.slice(2);
let requested = "rpm,appimage";
const extra = [];
for (let i = 0; i < argv.length; i++) {
  if (argv[i] === "--bundles" || argv[i] === "-b") requested = argv[++i] ?? "";
  else if (argv[i].startsWith("--bundles=")) requested = argv[i].slice("--bundles=".length);
  else extra.push(argv[i]);
}
const bundles = requested.split(",").map((b) => b.trim()).filter(Boolean);
const withAppImage = bundles.includes("appimage");
const hostBundles = bundles.filter((b) => b !== "appimage");
if (hostBundles.some((b) => b !== "rpm") || !bundles.length) fail("Only `rpm` and `appimage` can be built.");

for (const [tool, pkg] of [["rpm", "rpm"], ["rpm2cpio", "rpm"], ["cpio", "cpio"], ["readelf", "binutils"], ["strings", "binutils"]]) {
  if (spawnSync(tool, ["--version"], { stdio: "ignore" }).error) fail(`${tool} is needed: sudo dnf install ${pkg}`);
}

// The previous packages, so an old version is never listed or checked in place of a new one.
const rpmDir = join(root, "src-tauri", "target", "release", "bundle", "rpm");
const list = patterns();
const built = [];

if (hostBundles.length) {
  for (const f of existsSync(rpmDir) ? readdirSync(rpmDir) : []) if (f.endsWith(".rpm")) rmSync(join(rpmDir, f));
  const cli = join(root, "node_modules", "@tauri-apps", "cli", "tauri.js");
  const licences = await licenceFiles();
  const args = ["build", "--bundles", hostBundles.join(","), ...extra];
  say(`tauri ${args.join(" ")} (build paths remapped)`);
  args.push("--config", JSON.stringify({ bundle: { linux: { rpm: { files: licences } } } }));
  const env = { ...process.env, RUSTFLAGS: rustflags };
  // A release never uses a data folder named at build time.
  delete env.OTAKUBOX_DATA_DIR;
  const code = await new Promise((done) => {
    const child = spawn(process.execPath, [cli, ...args], { cwd: root, stdio: "inherit", env });
    child.on("error", () => done(1));
    child.on("exit", (c) => done(c ?? 1));
  });
  if (code !== 0) process.exit(code);
  checkBinary(join(root, "src-tauri", "target", "release", "otakubox"));
  const rpms = readdirSync(rpmDir).filter((f) => f.endsWith(".rpm")).map((f) => join(rpmDir, f));
  if (rpms.length !== 1) fail(`Expected one RPM in ${rpmDir}, found ${rpms.length}.`);
  const problems = checkRpm(rpms[0], list);
  const inside = execFileSync("rpm", ["-qpl", rpms[0]], { encoding: "utf8" }).split("\n");
  for (const f of Object.keys(licences)) if (!inside.includes(f)) fail(`${rpms[0]} is missing ${f}.`);
  if (problems.length) fail(`${rpms[0]} has private details in it. Don't publish it.\n  ${problems.join("\n  ")}`);
  say(`${basename(rpms[0])}: its details, scripts, file owners and files checked, nothing private.`);
  built.push(rpms[0]);
}

if (withAppImage) {
  const code = await buildAppImage(extra);
  if (code !== 0) process.exit(code);
  checkBinary(join(appImageTarget, "release", "otakubox"));
  const file = appImage();
  if (!file) fail("No AppImage was built.");
  const problems = await checkAppImage(file, list);
  if (problems.length) fail(`${file} can't be published:\n  ${problems.join("\n  ")}`);
  built.push(file);
}

say("Packages:");
for (const p of built) {
  const sha = createHash("sha256").update(readFileSync(p)).digest("hex");
  console.log(`  ${p}\n    sha256 ${sha}`);
}

/** The licences for the RPM: where each goes → the file made for it. */
async function licenceFiles() {
  const image = await buildImage();
  if (!image) process.exit(1);
  const rust = spawnSync("podman", ["run", "--rm", "--network", "none", image, "bash", "-c", 'cat "$(rustc --print sysroot)/share/doc/rust/COPYRIGHT-library.html"'], { maxBuffer: 64 << 20 });
  if (rust.status !== 0 || rust.stdout.length < 100_000) fail("Rust's notice for its standard library couldn't be read from the build container.");
  const dir = join(root, "src-tauri", "target", "notices");
  const { n, problems } = rpmNotices(dir, rust.stdout);
  if (problems.length) fail(`The RPM's licences need attention:\n  ${problems.join("\n  ")}`);
  say(`Licences: ${n} built-in libraries, all fine to ship under GPL-3.0-or-later.`);
  return Object.fromEntries(readdirSync(dir).map((f) => [`/usr/share/licenses/otakubox/${f}`, join(dir, f)]));
}

function checkBinary(binary) {
  const inBinary = found(readFileSync(binary), list);
  if (inBinary.length) fail(`${binary} still contains ${inBinary.join(", ")}. Don't publish it.`);
  say(`Binary checked: none of ${list.length} private details in it.`);
}

/** The AppImage's content: private details, owners, glibc, and what its start scripts set. */
async function checkAppImage(file, list) {
  const problems = [];
  const name = basename(file);
  const tmp = mkdtempSync(join(tmpdir(), "otakubox-appimage-"));
  try {
    const run = (...a) => spawnSync(file, a, { cwd: tmp, encoding: "utf8", maxBuffer: 64 << 20 });
    const offset = Number(run("--appimage-offset").stdout);
    if (!(offset > 0)) return ["its start can't be read"];
    // Its licences and source were collected for this one runtime.
    const runtime = run("--appimage-version");
    const commit = `${runtime.stdout}${runtime.stderr}`.match(/commit\/([0-9a-f]{7,40})/)?.[1];
    if (!commit || !RUNTIME.startsWith(commit)) problems.push(`its runtime is ${commit ?? "unknown"}, not the one in scripts/sources.mjs: look at what's in it first`);
    if (run("--appimage-extract").status !== 0) return ["it couldn't be unpacked to check it"];
    const dir = join(tmp, "squashfs-root");
    for (const what of found(readFileSync(file).subarray(0, offset), list)) problems.push(`its start contains ${what}`);
    const image = await buildImage();
    // A short name can turn up in Ubuntu's own files by chance (language data has every short
    // word). A hit is only fine if Ubuntu's file of that name has it too.
    let byChance = 0;
    for (const h of foundInTree(dir, list)) {
      if (inUbuntusFile(image, basename(h.file), h.what, list)) byChance++;
      else problems.push(`${h.file} contains ${h.what}`);
    }
    if (byChance) say(`${name}: ${byChance} match in Ubuntu's own files, the same as in the original package.`);

    // Unpacking gives every file to us, so the owners are read from the image itself.
    const listing = spawnSync("podman", ["run", "--rm", "--security-opt", "label=disable", "-v", `${file}:/a:ro`, image, "unsquashfs", "-o", String(offset), "-lln", "/a"], { encoding: "utf8", maxBuffer: 64 << 20 });
    const owners = new Set((listing.stdout ?? "").split("\n").map((l) => l.match(/^[-dlbcps][-rwxsStT]{9}\s+(\d+\/\d+)\s/)?.[1]).filter(Boolean));
    if (!owners.size) problems.push("its file owners couldn't be read");
    for (const o of owners) if (o !== "0/0") problems.push("a file in it belongs to someone other than root");
    if (!problems.length) say(`${name}: its start, file owners and ${listing.stdout.split("\n").length} entries checked, nothing private.`);

    const glibc = checkTree(dir);
    for (const p of glibc.problems) problems.push(`${p.file} needs ${p.version}; at most glibc ${MAX_GLIBC} is allowed`);
    if (!glibc.problems.length) say(`${name}: ${glibc.files} programs and libraries checked, needs glibc ${glibc.highest} (at most ${MAX_GLIBC}).`);

    const vars = startVariables(dir);
    const known = new Set([...readFileSync(join(root, "src-tauri", "src", "outside.rs"), "utf8").match(/APPIMAGE_ENV: &\[&str\] = &\[([^\]]*)\]/)[1].matchAll(/"(\w+)"/g)].map((m) => m[1]));
    const inherited = [...vars].filter(([v, intoAppImage]) => !intoAppImage && !known.has(v)).map(([v]) => v);
    if (inherited.length) problems.push(`its start scripts set ${inherited.join(", ")}, which games would inherit: add them to APPIMAGE_ENV in src-tauri/src/outside.rs`);
    else say(`${name}: its start scripts set ${vars.size} variables, and none reaches games or other programs.`);
  } finally {
    rmSync(tmp, { recursive: true, force: true });
  }
  return problems;
}

/** Whether the file of this name in an Ubuntu package has the same kind of match. */
function inUbuntusFile(image, name, what, list) {
  const script = 'p=$(dpkg -S "*/$1" 2>/dev/null | sed -n "s/^[^:]*:[^ ]* //p" | head -n 1); [ -n "$p" ] && cat "$p"';
  const original = spawnSync("podman", ["run", "--rm", "--network", "none", image, "bash", "-c", script, "bash", name], { maxBuffer: 256 << 20 });
  return original.status === 0 && original.stdout.length > 0 && found(original.stdout, list).includes(what);
}

/** The variables the AppImage's start scripts set, and whether each one's value names the AppImage. */
function startVariables(dir) {
  const vars = new Map();
  const add = (name, value) => vars.set(name, (vars.get(name) ?? true) && /\$\{?APPDIR|%s\/|\$this_dir/.test(value));
  for (const f of readdirSync(join(dir, "apprun-hooks"))) {
    for (const m of readFileSync(join(dir, "apprun-hooks", f), "utf8").matchAll(/^\s*export (\w+)=(.*)$/gm)) add(m[1], m[2]);
  }
  const text = execFileSync("strings", [join(dir, "AppRun.wrapped")], { encoding: "utf8" });
  for (const m of text.matchAll(/^([A-Z][A-Z0-9_]+)=(.+)$/gm)) add(m[1], m[2]);
  // Set by the AppImage's own start, before any script.
  for (const v of ["APPDIR", "APPIMAGE", "ARGV0", "OWD"]) vars.set(v, false);
  return vars;
}

/** Everything an RPM says and holds, checked for private details. Returns what's wrong. */
function checkRpm(file, list) {
  const rpm = (...a) => execFileSync("rpm", ["-qp", ...a, file], { encoding: "utf8", maxBuffer: 256 << 20 });
  const problems = [];
  // The whole header: name, build host, packager, vendor, changelog, scripts, file list.
  for (const what of found(rpm("--xml"), list)) problems.push(`its header names ${what}`);
  for (const what of found(rpm("--scripts", "--triggers"), list)) problems.push(`its scripts name ${what}`);
  const owners = new Set(rpm("--qf", "[%{FILEUSERNAME}:%{FILEGROUPNAME}\n]").split("\n").filter(Boolean));
  for (const o of owners) if (o !== "root:root") problems.push(`a file in it belongs to ${o === "" ? "nobody" : "someone other than root"}`);
  // Tauri's RPMs name no build host or packager. If that changes, look at what they say.
  for (const tag of ["BUILDHOST", "PACKAGER"]) {
    if (rpm("--qf", `%{${tag}}`).trim() !== "(none)") problems.push(`it has a ${tag} now: check it with rpm -qpi`);
  }

  const tmp = mkdtempSync(join(tmpdir(), "otakubox-rpm-"));
  try {
    const cpio = spawnSync("sh", ["-c", 'rpm2cpio "$1" | cpio -idm --quiet', "sh", file], { cwd: tmp, stdio: ["ignore", "ignore", "pipe"] });
    if (cpio.status !== 0) problems.push(`couldn't be unpacked to check its files: ${cpio.stderr}`);
    for (const h of foundInTree(tmp, list)) problems.push(`${h.file} contains ${h.what}`);
  } finally {
    rmSync(tmp, { recursive: true, force: true });
  }
  return problems;
}
