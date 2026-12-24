#!/usr/bin/env node
// `npm run test:rpm`: tries the built RPM in a clean Fedora container (rootless Podman), the
// way someone who has none of our build tools would get it.
//
//   1. `dnf install` of the RPM from Fedora's own repositories only (`fedora` and `updates`),
//      so nothing but its declared dependencies comes in.
//   2. `ldd`: every library the program needs is there.
//   3. The GStreamer elements the player uses exist, and `pactl` runs.
//   4. A generated one-second file of every format the player lists (media/tracks.rs) is
//      decoded with the player's own pipeline, into a file whose size is checked.
//
// The test files are made here with ffmpeg (tones and a test picture, nothing else). The
// container gets the RPM and those files read-only, and nothing of the project.
import { spawnSync } from "node:child_process";
import { existsSync, mkdtempSync, readdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { root } from "./private-check.mjs";
import { decodeAll, makeTestFiles } from "./test-media.mjs";

const fail = (m) => {
  console.error(`[otakubox] ${m}`);
  process.exit(1);
};

const rpmDir = join(root, "src-tauri", "target", "release", "bundle", "rpm");
const rpms = existsSync(rpmDir) ? readdirSync(rpmDir).filter((f) => f.endsWith(".rpm")) : [];
if (rpms.length !== 1) fail(`Expected one RPM in ${rpmDir}, found ${rpms.length}. Run \`npm run release\` first (and delete old ones).`);
for (const [tool, pkg] of [["podman", "podman"], ["ffmpeg", "ffmpeg-free"]]) {
  if (spawnSync(tool, ["--version"], { stdio: "ignore" }).error) fail(`${tool} is needed: sudo dnf install ${pkg}`);
}

// The same Fedora as this machine, or the newest if this isn't Fedora.
const os = existsSync("/etc/os-release") ? readFileSync("/etc/os-release", "utf8") : "";
const version = /^ID=fedora$/m.test(os) ? (os.match(/^VERSION_ID=(\d+)$/m)?.[1] ?? "latest") : "latest";
const image = process.env.OTAKUBOX_FEDORA_IMAGE || `registry.fedoraproject.org/fedora:${version}`;

const work = mkdtempSync(join(tmpdir(), "otakubox-rpmtest-"));
let status = 1;
try {
  const files = join(work, "files");
  makeTestFiles(files);

  // The player's pipeline (media/sound.rs), with a file in place of the sound output.
  const inside = `
set -u
dnf -y --repo=fedora --repo=updates install /rpm/${rpms[0]} > /tmp/dnf.log 2>&1 || { tail -n 40 /tmp/dnf.log; echo "RESULT install FAILED"; exit 0; }
echo "RESULT install ok $(rpm -qf /usr/bin/otakubox)"
echo "INFO packages installed with it: $(grep -c '^ *Installing\\|^ Installing' /tmp/dnf.log || true) lines; $(rpm -qa | wc -l) packages in the container"
echo "INFO Fedora $(. /etc/os-release; echo $VERSION_ID), GStreamer $(gst-inspect-1.0 --version | sed -n 2p)"
missing=$(ldd /usr/bin/otakubox | grep 'not found' || true)
if [ -n "$missing" ]; then echo "$missing"; echo "RESULT libraries FAILED"; else echo "RESULT libraries ok $(ldd /usr/bin/otakubox | wc -l)"; fi
for e in playbin3 pulsesink audiobuffersplit scaletempo audioconvert audioresample volume; do
  if gst-inspect-1.0 --exists $e; then echo "RESULT element:$e ok"; else echo "RESULT element:$e FAILED"; fi
done
if pactl --version > /dev/null 2>&1; then echo "RESULT pactl ok"; else echo "RESULT pactl FAILED"; fi
${decodeAll()}
`;
  writeFileSync(join(work, "test.sh"), inside);
  console.log(`[otakubox] Installing ${rpms[0]} in a clean ${image} container…`);
  const run = spawnSync(
    "podman",
    [
      "run", "--rm", "--security-opt", "label=disable",
      "-v", `${rpmDir}:/rpm:ro`,
      "-v", `${files}:/files:ro`,
      "-v", `${join(work, "test.sh")}:/test.sh:ro`,
      image, "bash", "/test.sh",
    ],
    { encoding: "utf8", maxBuffer: 64 << 20 },
  );
  const out = `${run.stdout ?? ""}`;
  const results = out.split("\n").filter((l) => l.startsWith("RESULT "));
  const failed = results.filter((l) => l.includes(" FAILED"));
  for (const l of out.split("\n")) if (/^(RESULT|INFO|WHY) /.test(l)) console.log(`  ${l}`);
  if (run.status !== 0 || !results.length) {
    console.error(run.stderr);
    fail("The container didn't finish the test.");
  }
  console.log(`[otakubox] ${results.length - failed.length} of ${results.length} checks passed.`);
  status = failed.length ? 1 : 0;
} finally {
  rmSync(work, { recursive: true, force: true });
}
process.exit(status);
