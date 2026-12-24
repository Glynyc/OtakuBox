import assert from "node:assert/strict";
import { test } from "node:test";
import { build } from "vite";
import { PAGE_PACKAGES, fine, licences, strict } from "./notices.mjs";

const NOTICE = `Format: https://www.debian.org/doc/packaging-manuals/copyright-format/1.0/

Files: *
Copyright: 2001 Someone
License: LGPL-2.1+

Files: src/old.c
Copyright: 2002 Someone else
License: GPL-2

Files: debian/*
Copyright: 2003 A packager
License: GPL-3

License: GPL-2
 The text.
`;

test("reads the licences of a package, without those of its packaging", () => {
  assert.deepEqual(licences(NOTICE), ["GPL-2", "LGPL-2.1+"]);
  assert.equal(licences("This is free software, see the file COPYING."), null);
});

test("finds licences that can't go with GPL-3", () => {
  assert.deepEqual(strict(["GPL-2", "LGPL-2.1+", "BSD-4-clause", "MPL-1.1", "GPL-2+"]), ["GPL-2", "BSD-4-clause", "MPL-1.1"]);
  // One side of a choice is enough, but every part of an "and" counts.
  assert.deepEqual(strict(["BSD-3-clause or GPL-2", "LGPL-2.1+ and GPL-2"]), ["LGPL-2.1+ and GPL-2"]);
});

test("knows which licences of built-in libraries are fine", () => {
  for (const l of ["MIT OR Apache-2.0", "MIT/Apache-2.0", "(MIT OR Apache-2.0) AND Unicode-3.0", "MPL-2.0", "GPL-2.0-only OR MIT"]) assert.ok(fine(l), l);
  for (const l of ["GPL-2.0-only", "MIT AND GPL-2.0-only", "", "Proprietary"]) assert.ok(!fine(l), l);
});

test("knows every npm package that ends up in the page", async () => {
  const built = await build({ logLevel: "silent", build: { write: false } });
  const names = new Set();
  for (const file of [built].flat().flatMap((b) => b.output)) {
    for (const [id, m] of Object.entries(file.modules ?? {})) {
      const name = m.renderedLength && id.match(/node_modules\/((?:@[^/]+\/)?[^/]+)/)?.[1];
      if (name) names.add(name);
    }
  }
  assert.deepEqual([...names].sort(), PAGE_PACKAGES);
});
