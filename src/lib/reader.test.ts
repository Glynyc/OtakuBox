import assert from "node:assert/strict";
import { test } from "node:test";
import { boxes, clampZoom, onScreen, pageAt, pageInOther, readLabel, spreadOf, spreads, toward, tops, viewFor, wanted, zone, type Size } from "./reader.ts";

const P: Size = [3, 4];
const W: Size = [4, 3];

test("two pages: the cover offset, and wide pages alone", () => {
  assert.deepEqual(spreads([P, P, P, P], "double", true), [[0], [1, 2], [3]]);
  assert.deepEqual(spreads([P, P, P, P], "double", false), [[0, 1], [2, 3]]);
  assert.deepEqual(spreads([P, P, W, P, P], "double", true), [[0], [1], [2], [3, 4]]);
  assert.deepEqual(spreads([W, P, P], "double", false), [[0], [1, 2]]);
  assert.deepEqual(spreads([P, P], "single", true), [[0], [1]]);
  assert.deepEqual(spreads([], "double", true), []);
  assert.equal(spreadOf([[0], [1, 2], [3]], 2), 1);
  assert.equal(spreadOf([[0]], 9), 0);
});

test("the left arrow always goes left on screen", () => {
  assert.equal(toward("left", "rtl"), 1);
  assert.equal(toward("right", "rtl"), -1);
  assert.equal(toward("left", "ltr"), -1);
  assert.equal(toward("right", "ltr"), 1);
  assert.deepEqual(onScreen([1, 2], "rtl"), [2, 1]);
  assert.deepEqual(onScreen([1, 2], "ltr"), [1, 2]);
  assert.deepEqual([10, 450, 890].map((x) => zone(x, 900)), ["left", "middle", "right"]);
});

test("fits", () => {
  const view: Size = [1000, 800];
  assert.deepEqual(boxes([[300, 400]], "height", 1, view), [[600, 800]]);
  assert.deepEqual(boxes([[600, 300]], "height", 1, view), [[1000, 500]], "never wider than the window");
  assert.deepEqual(boxes([[300, 400]], "width", 1, view)[0].map(Math.round), [1000, 1333]);
  assert.deepEqual(boxes([[300, 400]], "original", 2, view, 2), [[300, 400]]);
  // A smaller page next to a larger one gets its height.
  assert.deepEqual(boxes([[300, 400], [600, 800]], "original", 1, view), [[600, 800], [600, 800]]);
  assert.deepEqual([clampZoom(99), clampZoom(0), clampZoom(1.234)], [8, 0.25, 1.23]);
});

test("pages ahead are loaded within the limit; what's shown always is", () => {
  const list = [0, 1, 2, 3, 4, 5].map((n) => [n]);
  const small = list.map((): Size => [100, 100]);
  assert.deepEqual(wanted(list, [2], small), [2, 3, 4, 1]);
  assert.deepEqual(wanted(list, [0], small), [0, 1, 2]);
  assert.deepEqual(wanted(list, [5], small), [5, 4]);
  assert.deepEqual(wanted(list, [1, 2], small), [1, 2, 3, 4, 0]);
  const large = list.map((): Size => [4500, 6000]);
  assert.equal(wanted(list, [2], large).length, 4, "four of 108 MB fit");
  const huge = list.map((): Size => [12000, 12000]);
  assert.deepEqual(wanted(list, [2], huge), [2]);
  assert.deepEqual(wanted([[0, 1], [2, 3]], [0], huge), [0, 1]);
});

test("the vertical layout finds its page", () => {
  const t = tops([100, 50, 200]);
  assert.deepEqual(t, [0, 100, 150, 350]);
  assert.deepEqual([-5, 0, 99, 100, 149, 151, 999].map((y) => pageAt(t, y)), [0, 0, 0, 1, 1, 2, 2]);
  assert.equal(pageAt([0], 10), 0);
});

test("saved settings win over the type's own", () => {
  const none = { layout: null, direction: null, fit: null, zoom: null, coverOffset: null };
  assert.equal(viewFor("manga", none).direction, "rtl");
  assert.equal(viewFor("cg", none).direction, "ltr");
  const v = viewFor("cg", { ...none, direction: "rtl", coverOffset: false });
  assert.deepEqual([v.direction, v.coverOffset, v.fit], ["rtl", false, "height"]);
});

test("another version, and the button's text", () => {
  assert.equal(pageInOther(20, 42, { pages: 42, resume: 3 }), 20);
  assert.equal(pageInOther(20, 42, { pages: 40, resume: 3 }), 3);
  assert.equal(pageInOther(20, 42, { pages: 40, resume: null }), 0);
  assert.equal(readLabel("manga", { pages: 87, resume: 22 }), "Continue · page 23 of 87");
  assert.equal(readLabel("cg", { pages: 87, resume: null }), "View");
});
