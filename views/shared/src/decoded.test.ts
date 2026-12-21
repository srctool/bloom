// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Bloom contributors

import assert from "node:assert/strict";
import { test } from "node:test";

import { mayHavePages, needsDecoder } from "./decoded.js";

test("FR-20 the formats a webview can't draw are decoded by Bloom", () => {
  for (const name of [
    "a.heic",
    "a.HEIF",
    "b.cr3",
    "c.NEF",
    "d.tif",
    "e.psd",
    "f.jxl",
    "g.exr",
    "h.hdr",
    "i.tga",
    "j.dng",
    "k.raf",
  ]) {
    assert.equal(needsDecoder(name), true, name);
  }
  for (const name of ["a.jpg", "b.png", "c.gif", "d.webp", "e.mp4", "noext", "f.bmp"]) {
    assert.equal(needsDecoder(name), false, name);
  }
});

test("FR-20 only a TIFF may have pages", () => {
  assert.equal(mayHavePages("scan.TIFF"), true);
  assert.equal(mayHavePages("scan.tif"), true);
  assert.equal(mayHavePages("a.psd"), false);
});
