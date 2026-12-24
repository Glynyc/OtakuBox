import assert from "node:assert/strict";
import { test } from "node:test";
import { addToList, clickMode, noticeText, onlyVideo, panelFor, speedBlocked, splitList, videoHint } from "./listen.ts";

test("the files decide only when the type doesn't", () => {
  assert.equal(panelFor({ workType: "voice", typeKnown: true }, "video"), "audio");
  assert.equal(panelFor({ workType: "game", typeKnown: true }, "voice"), "game");
  assert.equal(panelFor({ workType: "other", typeKnown: false }, "voice"), "audio");
  assert.equal(panelFor({ workType: "other", typeKnown: false }, "game"), "game");
  assert.equal(panelFor({ workType: "other", typeKnown: true }, "voice"), "audio");
  assert.equal(panelFor({ workType: "other", typeKnown: true }, "game"), "other");
  assert.equal(panelFor({ workType: "manga", typeKnown: true }, "voice"), "read", "pages and some music");
  assert.equal(panelFor({ workType: "cg", typeKnown: true }, "video", false), "audio", "nothing to look at but videos");
  assert.equal(panelFor({ workType: "cg", typeKnown: true }, null, false), "read");
  assert.equal(panelFor({ workType: "video", typeKnown: true }, null), "audio");
  assert.equal(panelFor({ workType: "other", typeKnown: false }, "video"), "audio");
  assert.equal(panelFor({ workType: "other", typeKnown: false }, "manga"), "read");
  assert.equal(panelFor({ workType: "other", typeKnown: false }, null), "other");
  assert.equal(panelFor({ workType: "other", typeKnown: true }, "manga"), "other");
});

test("typed lists", () => {
  assert.deepEqual(splitList(" 月見里そら、白波みお，月見里そら,, "), ["月見里そら", "白波みお"]);
  assert.equal(addToList("", "a"), "a");
  assert.equal(addToList("a, b", "a"), "a, b");
  assert.equal(addToList("a", "b"), "a, b");
});

test("it says why it paused, and why a speed is off", () => {
  assert.match(noticeText("outputGone"), /disconnected/);
  assert.match(noticeText("outputChanged"), /changed/);
  assert.match(speedBlocked(0.5, true, false) ?? "", /gstreamer1-plugins-bad-free/);
  assert.equal(speedBlocked(0.5, false, false), null);
  assert.equal(speedBlocked(0.5, true, true), null);
  assert.equal(speedBlocked(1.5, true, false), null);
});

const version = (...videos: boolean[]) => ({ tracks: videos.map((video, i) => ({ name: String(i), video })) });

test("Watch opens directly only with exactly one video in the whole work", () => {
  assert.deepEqual(onlyVideo([version(true)]), { version: 0, track: 0 });
  assert.deepEqual(onlyVideo([version(false, false), version(false, true)]), { version: 1, track: 1 });
  assert.equal(onlyVideo([version(true, true)]), null);
  assert.equal(onlyVideo([version(true), version(true)]), null, "one per language is still a choice");
  assert.equal(onlyVideo([version(false)]), null);
});

test("the list's mode decides what a video does; audio always plays here", () => {
  assert.equal(clickMode("watch", { video: true }), "watch");
  assert.equal(clickMode("listen", { video: true }), "listen");
  assert.equal(clickMode("watch", { video: false }), "listen");
});

test("the text under the buttons says what they do", () => {
  assert.match(videoHint([version(true)], null), /^Watch opens the video/);
  assert.match(videoHint([version(true), version(true)], null), /the version and the video/);
  assert.match(videoHint([version(true, true)], null), /pick the video\./);
  assert.match(videoHint([version(true, true)], "watch"), /video player/);
  assert.match(videoHint([version(true, true)], "listen"), /just its sound/);
});
