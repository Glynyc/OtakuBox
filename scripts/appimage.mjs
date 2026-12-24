#!/usr/bin/env node
// Builds the AppImage inside a rootless Podman container running Ubuntu 22.04
// (container/appimage.Containerfile), so it needs glibc 2.35 instead of the build machine's.
// Called by scripts/release.mjs; extra arguments are passed on to `tauri build`.
//
// Inside the container:
//   1. `tauri build` makes the AppDir (the AppImage's content) with the GStreamer plugins below.
//   2. scripts/notices.mjs adds the list of everything third-party in it, with the licences.
//   3. The AppDir is packed again, now with those notices.
//
// Everything stays inside the project folder (all gitignored):
//   .container/cargo-home, .container/npm-cache, .container/home (Tauri's linuxdeploy download)
//   .container/node_modules   the container's own node_modules (host binaries aren't shared)
//   src-tauri/target-appimage the container's Cargo target dir; the AppImage ends up in
//                             src-tauri/target-appimage/release/bundle/appimage/
import { spawn, spawnSync } from "node:child_process";
import { createHash } from "node:crypto";
import { existsSync, mkdirSync, readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { root } from "./private-check.mjs";

export const targetDir = join(root, "src-tauri", "target-appimage");
export const bundleDir = join(targetDir, "release", "bundle", "appimage");
const containerfile = join(root, "container", "appimage.Containerfile");
const inside = "/build/otakubox";

/**
 * The GStreamer plugins in the AppImage: what the player (media/sound.rs) needs for every format
 * in media/tracks.rs, and no more. Each plugin brings libraries, and each library a licence.
 * Not `videoparsersbad`: with it but without a video decoder, the sound of MPEG-4 videos fails.
 */
export const PLUGINS = [
  // the player itself
  "coreelements", "playback", "typefindfunctions", "audioconvert", "audioresample", "volume", "audiofx",
  "audiobuffersplit", "pulseaudio", "app", "autodetect",
  // containers and tags
  "wavparse", "aiff", "ogg", "isomp4", "matroska", "avi", "asf", "mpegpsdemux", "mpegtsdemux", "id3demux", "apetag",
  "icydemux", "audioparsers",
  // decoders; libav (FFmpeg) has the rest: WMA, AAC, MP2, AC-3
  "mpg123", "flac", "vorbis", "opus", "opusparse", "libav",
];

function run(cmd, args) {
  return new Promise((done) => {
    const child = spawn(cmd, args, { cwd: root, stdio: "inherit" });
    child.on("error", (e) => {
      console.error(`[otakubox] can't run ${cmd}: ${e.message}`);
      done(1);
    });
    child.on("exit", (c) => done(c ?? 1));
  });
}

/** The build image's name, built first if it isn't there. Null: that failed. */
export async function buildImage() {
  if (spawnSync("podman", ["--version"], { stdio: "ignore" }).status !== 0) {
    console.error("[otakubox] Podman is needed to build the AppImage: sudo dnf install podman");
    return null;
  }
  const hash = createHash("sha256").update(readFileSync(containerfile)).digest("hex").slice(0, 12);
  const image = `localhost/otakubox-appimage:${hash}`;
  if (spawnSync("podman", ["image", "exists", image]).status !== 0) {
    console.log(`[otakubox] Building the Ubuntu 22.04 build image ${image} (first time only)…`);
    if ((await run("podman", ["build", "-t", image, "-f", containerfile, join(root, "container")])) !== 0) return null;
  }
  return image;
}

/** `podman run` arguments that give the container the project and its own caches. */
export function inContainer(image, script) {
  for (const d of ["cargo-home", "npm-cache", "home", "node_modules"]) mkdirSync(join(root, ".container", d), { recursive: true });
  mkdirSync(join(root, "node_modules"), { recursive: true });
  const rustflags = [`--remap-path-prefix=${inside}/.container/cargo-home=/build/cargo`, `--remap-path-prefix=${inside}=/build/otakubox`].join(" ");
  return [
    "run", "--rm", "--userns=keep-id", "--security-opt", "label=disable", "--hostname", "builder",
    "-v", `${root}:${inside}`,
    "-v", `${join(root, ".container", "node_modules")}:${inside}/node_modules`,
    "-w", inside,
    "-e", `HOME=${inside}/.container/home`,
    "-e", `CARGO_HOME=${inside}/.container/cargo-home`,
    "-e", `CARGO_TARGET_DIR=${inside}/src-tauri/target-appimage`,
    "-e", `npm_config_cache=${inside}/.container/npm-cache`,
    "-e", `RUSTFLAGS=${rustflags}`,
    "-e", "APPIMAGE_EXTRACT_AND_RUN=1",
    image, "bash", "-c", script,
  ];
}

/** Builds the AppImage; resolves to the exit code. */
export async function buildAppImage(extraArgs = []) {
  const image = await buildImage();
  if (!image) return 1;
  const lockHash = createHash("sha256").update(readFileSync(join(root, "package-lock.json"))).digest("hex");
  const quoted = extraArgs.map((a) => `'${a.replaceAll("'", `'\\''`)}'`).join(" ");
  const bundle = "src-tauri/target-appimage/release/bundle/appimage";
  const script = `
set -e
stamp=node_modules/.otakubox-lock-${lockHash}
if [ ! -e "$stamp" ]; then npm ci && touch "$stamp"; fi
mkdir /tmp/plugins
for p in ${PLUGINS.join(" ")}; do cp /usr/lib/x86_64-linux-gnu/gstreamer-1.0/libgst$p.so /tmp/plugins/; done
export GSTREAMER_PLUGINS_DIR=/tmp/plugins
# Our own FFmpeg (see the Containerfile), so linuxdeploy bundles that one and not Ubuntu's.
export LD_LIBRARY_PATH=/opt/ffmpeg/lib
rm -rf ${bundle}
node node_modules/@tauri-apps/cli/tauri.js build --bundles appimage ${quoted}
unset LD_LIBRARY_PATH
cd ${bundle}
name=$(ls *.AppImage)
rm "$name"
node ${inside}/scripts/notices.mjs otakubox.AppDir
echo "[otakubox] Packing the AppImage again, with the notices…"
ARCH=x86_64 OUTPUT="$name" LDAI_OUTPUT="$name" "$HOME/.cache/tauri/linuxdeploy-plugin-appimage.AppImage" --appdir otakubox.AppDir > /tmp/pack.log 2>&1 || { cat /tmp/pack.log; exit 1; }
test -s "$name"
`;
  console.log("[otakubox] Building the AppImage in the Ubuntu 22.04 container…");
  return run("podman", inContainer(image, script));
}

/** The finished AppImage, or null. */
export function appImage() {
  const found = existsSync(bundleDir) ? readdirSync(bundleDir).filter((f) => f.endsWith(".AppImage")) : [];
  return found.length === 1 ? join(bundleDir, found[0]) : null;
}
