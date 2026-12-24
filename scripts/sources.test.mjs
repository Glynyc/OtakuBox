import assert from "node:assert/strict";
import { test } from "node:test";
import { dscFiles, sourcePackages } from "./sources.mjs";

test("reads each source package once, with its exact version", () => {
  const text = `libone 1.0-1
  source: https://launchpad.net/ubuntu/+source/one/1.0-1

libone-data 1.0-1
  source: https://launchpad.net/ubuntu/+source/one/1.0-1

FFmpeg
  source: https://launchpad.net/ubuntu/+source/ffmpeg/7%3A4.4.2-0ubuntu0.22.04.1
`;
  assert.deepEqual(sourcePackages(text), [{ name: "ffmpeg", version: "7:4.4.2-0ubuntu0.22.04.1" }, { name: "one", version: "1.0-1" }]);
});

test("reads the files of a .dsc with their sums", () => {
  const a = "a".repeat(64);
  const b = "b".repeat(64);
  const dsc = `Source: one\nChecksums-Sha1:\n ${"c".repeat(40)} 10 one.orig.tar.gz\nChecksums-Sha256:\n ${a} 10 one.orig.tar.gz\n ${b} 20 one.debian.tar.xz\nFiles:\n ${"d".repeat(32)} 10 one.orig.tar.gz\n`;
  assert.deepEqual(dscFiles(dsc), [{ sha256: a, name: "one.orig.tar.gz" }, { sha256: b, name: "one.debian.tar.xz" }]);
});
