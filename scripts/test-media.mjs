// The files both package tests play (scripts/rpm-test.mjs, scripts/appimage-test.mjs): one second
// of every format the player lists (src-tauri/src/media/tracks.rs), made with ffmpeg. Tones and
// a test picture, nothing else.
import { spawnSync } from "node:child_process";
import { mkdirSync } from "node:fs";
import { join } from "node:path";

// [file, ffmpeg arguments after the inputs]. Sound files, then videos (the player takes their sound).
const tone = ["-f", "lavfi", "-i", "sine=frequency=440:duration=1:sample_rate=44100"];
const picture = ["-f", "lavfi", "-i", "testsrc=duration=1:size=64x64:rate=25"];
const SOUND = [
  ["mp3", ["-c:a", "libmp3lame"]],
  ["wav", ["-c:a", "pcm_s16le"]],
  ["flac", ["-c:a", "flac"]],
  ["ogg", ["-c:a", "libvorbis"]],
  ["opus", ["-c:a", "libopus"]],
  ["m4a", ["-c:a", "aac"]],
  ["aac", ["-c:a", "aac", "-f", "adts"]],
  ["wma", ["-c:a", "wmav2"]],
  ["aif", ["-c:a", "pcm_s16be", "-f", "aiff"]],
  ["aiff", ["-c:a", "pcm_s16be"]],
];
const VIDEO = [
  ["avi", ["-c:v", "mpeg4", "-c:a", "libmp3lame"]],
  ["mp4", ["-c:v", "mpeg4", "-c:a", "aac"]],
  ["h264.mp4", ["-c:v", "h264", "-pix_fmt", "yuv420p", "-c:a", "aac"]],
  ["mkv", ["-c:v", "libvpx", "-c:a", "flac"]],
  ["webm", ["-c:v", "libvpx", "-c:a", "libvorbis"]],
  ["wmv", ["-c:v", "wmv2", "-c:a", "wmav2"]],
  ["mov", ["-c:v", "mpeg4", "-c:a", "aac"]],
  ["m4v", ["-c:v", "mpeg4", "-c:a", "aac", "-f", "mp4"]],
  ["mpg", ["-c:v", "mpeg1video", "-c:a", "mp2"]],
  ["mpeg", ["-c:v", "mpeg2video", "-c:a", "mp2"]],
];

/** Makes them all in `dir`. */
export function makeTestFiles(dir) {
  mkdirSync(dir, { recursive: true });
  for (const [ext, args] of SOUND) make(join(dir, `sound.${ext}`), tone, args);
  for (const [ext, args] of VIDEO) make(join(dir, `video.${ext}`), [...picture, ...tone], args);
}

function make(file, inputs, args) {
  const r = spawnSync("ffmpeg", ["-hide_banner", "-loglevel", "error", "-y", ...inputs, ...args, "-shortest", file], { encoding: "utf8" });
  if (r.status !== 0) throw new Error(`ffmpeg couldn't make ${file}: ${r.error?.message ?? r.stderr}`);
}

/**
 * Shell lines that decode each file in /files with the player's pipeline (media/sound.rs), with
 * a file in place of the sound output, and print a RESULT line for each.
 */
export function decodeAll(gstLaunch = "gst-launch-1.0") {
  return `for f in /files/*; do
  rm -f /tmp/out.wav
  timeout 40 ${gstLaunch} -q playbin3 uri=file://$f flags=audio \\
    audio-filter="audioconvert ! audioresample ! audiobuffersplit ! scaletempo ! audioconvert ! volume" \\
    audio-sink="audioconvert ! audio/x-raw,format=S16LE ! wavenc ! filesink location=/tmp/out.wav" > /tmp/gst.log 2>&1
  code=$?
  size=$(stat -c %s /tmp/out.wav 2>/dev/null || echo 0)
  # One second of sound is at least 80 kB as 16-bit WAV.
  if [ $code -eq 0 ] && [ $size -gt 60000 ]; then echo "RESULT format:$(basename $f) ok"; else
    echo "RESULT format:$(basename $f) FAILED"
    grep -i -m 3 'missing\\|error\\|no decoder\\|not-negotiated' /tmp/gst.log | sed 's/^/WHY   /'
  fi
done`;
}
