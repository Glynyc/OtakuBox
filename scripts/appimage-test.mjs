#!/usr/bin/env node
// `npm run test:appimage`: tries the built AppImage where nothing it needs is installed.
//
// In a clean Ubuntu 22.04 container (the oldest system it's for), without GStreamer or WebKit:
//   1. `ldd`: every library is in the AppImage, or is one that every desktop has (HOST). Those
//      are then installed, and nothing may be missing.
//   2. The player's elements are in its own GStreamer.
//   3. The same files as in `npm run test:rpm` decode with its own GStreamer: every sound and
//      video format of media/tracks.rs. `gst-launch-1.0` comes from the build image, because the
//      AppImage has no such tool; the libraries and plugins it uses are the AppImage's.
//   4. OtakuBox itself starts on a virtual screen, with an empty data folder, and its page loads.
// In the build container, with only the AppImage's plugins and libraries:
//   5. The player's own tests that use the real GStreamer (`cargo test real_`).
//   6. Started by the AppImage's own start scripts, a program that OtakuBox starts gets the
//      environment from before them (`outside.rs`), so games never see the AppImage's GStreamer.
//
// Nothing here opens a window on your screen or makes a sound.
import { spawn, spawnSync } from "node:child_process";
import { chmodSync, mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { basename, join } from "node:path";
import { appImage, buildImage, inContainer } from "./appimage.mjs";
import { decodeAll, makeTestFiles } from "./test-media.mjs";

const fail = (m) => {
  console.error(`[otakubox] ${m}`);
  process.exit(1);
};

/**
 * Libraries that are left to the system on purpose (linuxdeploy's list): the graphics driver's
 * own, and ones that have to match the desktop. Each is on every desktop with X11 or XWayland.
 */
const HOST = /^(libGL|libEGL|libGLX|libGLdispatch|libGLESv2|libOpenGL|libgbm|libdrm|libX11|libX11-xcb|libxcb|libxcb-dri[23]|libwayland-client|libfontconfig|libfreetype|libharfbuzz|libfribidi|libasound|libz|libexpat|libgpg-error|libcom_err|libstdc\+\+|libgcc_s|libuuid|libthai|libgmp|libp11-kit|libusb-1\.0|libjack)\.so/;

const file = appImage();
if (!file) fail("There's no AppImage. Run `npm run release -- --bundles appimage` first.");
for (const [tool, pkg] of [["podman", "podman"], ["ffmpeg", "ffmpeg-free"]]) {
  if (spawnSync(tool, ["--version"], { stdio: "ignore" }).error) fail(`${tool} is needed: sudo dnf install ${pkg}`);
}
const image = await buildImage();
if (!image) process.exit(1);

const run = (args) =>
  new Promise((done) => {
    let out = "";
    const child = spawn("podman", args, { stdio: ["ignore", "pipe", "pipe"] });
    child.stdout.on("data", (d) => (out += d));
    child.stderr.on("data", (d) => (out += d));
    child.on("exit", (status) => done({ status, out }));
  });

const work = mkdtempSync(join(tmpdir(), "otakubox-appimagetest-"));
let status = 1;
try {
  makeTestFiles(join(work, "files"));
  if (spawnSync(file, ["--appimage-extract"], { cwd: work, stdio: "ignore" }).status !== 0) fail("The AppImage couldn't be unpacked.");
  mkdirSync(join(work, "bin"));
  for (const t of ["gst-launch-1.0", "gst-inspect-1.0"]) {
    writeFileSync(join(work, "bin", t), spawnSync("podman", ["run", "--rm", image, "cat", `/usr/bin/${t}`], { maxBuffer: 64 << 20 }).stdout);
    chmodSync(join(work, "bin", t), 0o755);
  }

  writeFileSync(
    join(work, "test.sh"),
    `
set -u
export APPDIR=/app HOME=/tmp
echo "INFO $(. /etc/os-release; echo $PRETTY_NAME), glibc $(ldd --version | sed -n '1s/.* //p')"
export LD_LIBRARY_PATH=/app/usr/lib
missing() { find /app/usr -type f \\( -name '*.so*' -o -perm /111 \\) | while read -r f; do ldd "$f" 2>/dev/null; done | sed -n 's/^\\s*\\(\\S*\\) => not found.*/\\1/p' | sort -u; }
missing | sed 's/^/HOST /'
# As a desktop has them, and a virtual screen.
(unset LD_LIBRARY_PATH; apt-get update && DEBIAN_FRONTEND=noninteractive apt-get install -y --no-install-recommends libegl1 libgl1 libgles2 libgl1-mesa-dri libgbm1 libdrm2 libx11-6 libx11-xcb1 libxcb1 libwayland-client0 libfontconfig1 libharfbuzz0b libfribidi0 fonts-dejavu-core xvfb x11-utils dbus) > /tmp/apt.log 2>&1 || { tail -n 20 /tmp/apt.log; exit 1; }
missing | sed 's/^/STILL /'
. /app/apprun-hooks/linuxdeploy-plugin-gstreamer.sh
echo "INFO its own GStreamer: $(/bin2/gst-inspect-1.0 --version | sed -n 2p)"
for e in playbin3 pulsesink audiobuffersplit scaletempo audioconvert audioresample volume; do
  if /bin2/gst-inspect-1.0 --exists $e; then echo "RESULT element:$e ok"; else echo "RESULT element:$e FAILED"; fi
done
bad=$(/bin2/gst-inspect-1.0 -b 2>/dev/null | grep '^ ' || true)
if [ -n "$bad" ]; then echo "$bad" | sed 's/^/WHY   /'; echo "RESULT plugins FAILED (some can't be loaded)"; else echo "RESULT plugins ok $(ls /app/usr/lib/gstreamer-1.0 | wc -l)"; fi
${decodeAll("/bin2/gst-launch-1.0")}
unset LD_LIBRARY_PATH GST_REGISTRY_REUSE_PLUGIN_SCANNER GST_PLUGIN_SYSTEM_PATH_1_0 GST_PLUGIN_PATH_1_0 GST_PLUGIN_SCANNER_1_0 GST_PTP_HELPER_1_0
Xvfb :9 -screen 0 1400x900x24 > /dev/null 2>&1 &
export DISPLAY=:9 OTAKUBOX_DATA_DIR=/tmp/data
sleep 1
dbus-run-session -- /app/AppRun > /tmp/app.log 2>&1 &
app=$!
sleep 9
window=$(xwininfo -root -tree | grep '"OtakuBox"' | grep -c 1320x840)
if kill -0 $app 2>/dev/null && [ "$window" -ge 1 ] && [ -f /tmp/data/library.sqlite ] && ! grep -q "didn't signal" /tmp/app.log; then echo "RESULT start ok"; else
  echo "RESULT start FAILED"; xwininfo -root -tree | grep -i otaku | sed 's/^/WHY   /'; head -n 15 /tmp/app.log | sed 's/^/WHY   /'
fi
kill $app 2>/dev/null
exit 0
`,
  );
  console.log(`[otakubox] Trying ${basename(file)} in a clean Ubuntu 22.04 container…`);
  const app = `${join(work, "squashfs-root")}:/app:ro`;
  // The player's tests, linked with the build image's GStreamer 1.20 but run with the AppImage's
  // libraries and plugins. Their sound goes nowhere (`fakesink`).
  const player = inContainer(image, `
set -e
cd src-tauri
cargo test --no-run > /tmp/build.log 2>&1 || { tail -n 30 /tmp/build.log; exit 1; }
exe=$(sed -n 's/^ *Executable unittests src\\/lib.rs (\\(.*\\))$/\\1/p' /tmp/build.log)
export APPDIR=/app
. /app/apprun-hooks/linuxdeploy-plugin-gstreamer.sh
(LD_LIBRARY_PATH=/app/usr/lib "$exe" real_ 2>&1)
# The same start as the AppImage's, with the tests in place of the program.
mkdir /tmp/start && cp -r /app/AppRun /app/AppRun.wrapped /app/apprun-hooks /app/*.desktop /tmp/start/
mkdir -p /tmp/start/usr/bin && cp "$exe" /tmp/start/usr/bin/otakubox
for d in lib share; do ln -s /app/usr/$d /tmp/start/usr/$d; done
for list in "" "/var/lib/flatpak/exports/share:/usr/local/share:/usr/share"; do
  env -i PATH=/opt/games:$PATH HOME=/tmp LANG=C.UTF-8 \${list:+XDG_DATA_DIRS=$list} bash -c '
    export OTAKUBOX_ENV_BEFORE=/tmp/before; env -0 > /tmp/before
    APPDIR=/tmp/start APPIMAGE=/tmp/x.AppImage ARGV0=x OWD=/ /tmp/start/AppRun --ignored in_the_appimage 2>&1' | sed 's/^test result: ok. 1 passed.*/CLEAN ok/'
done
`);
  player.splice(2, 0, "-v", app);
  const [clean, tests] = await Promise.all([
    run(["run", "--rm", "--security-opt", "label=disable", "-v", app, "-v", `${join(work, "files")}:/files:ro`, "-v", `${join(work, "bin")}:/bin2:ro`, "-v", `${join(work, "test.sh")}:/test.sh:ro`, "docker.io/library/ubuntu:22.04", "bash", "/test.sh"]),
    run(player),
  ]);

  const lines = clean.out.split("\n");
  const host = lines.filter((l) => l.startsWith("HOST ")).map((l) => l.slice(5));
  const missing = [...host.filter((l) => !HOST.test(l)), ...lines.filter((l) => l.startsWith("STILL ")).map((l) => l.slice(6))];
  const results = lines.filter((l) => l.startsWith("RESULT "));
  if (clean.status !== 0 || !results.length) {
    console.error(clean.out);
    fail("The container didn't finish the test.");
  }
  results.push(missing.length ? `RESULT libraries FAILED: ${missing.join(" ")}` : `RESULT libraries ok (${host.length} left to the system)`);
  const passed = tests.out.match(/^test result: ok\. (\d+) passed/m);
  results.push(tests.status === 0 && Number(passed?.[1]) > 0 ? `RESULT player-tests ok ${passed[1]}` : "RESULT player-tests FAILED");
  const clean2 = tests.out.match(/^CLEAN ok/gm)?.length ?? 0;
  results.push(clean2 === 2 ? "RESULT clean-environment ok" : "RESULT clean-environment FAILED");
  if (!passed || clean2 !== 2) console.error(tests.out.split("\n").slice(-40).join("\n"));
  for (const l of lines) if (/^(INFO|WHY) /.test(l)) console.log(`  ${l}`);
  for (const l of results) console.log(`  ${l}`);
  console.log(`  INFO left to the system: ${host.join(" ")}`);
  const failed = results.filter((l) => l.includes(" FAILED"));
  console.log(`[otakubox] ${results.length - failed.length} of ${results.length} checks passed.`);
  status = failed.length ? 1 : 0;
} finally {
  rmSync(work, { recursive: true, force: true });
}
process.exit(status);
