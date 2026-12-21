// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Bloom contributors

import assert from "node:assert/strict";
import { test } from "node:test";

import { APPEND_TYPES, collectCaps, PLAY_TYPES, webviewCaps } from "./caps.js";

test("FR-16 the viewer reports the types its element plays and its buffer takes", () => {
  const caps = collectCaps(
    (type) => type.startsWith("video/mp4") && type.includes("avc1"),
    (type) => type === 'video/mp4; codecs="avc1.640028"',
  );
  assert.deepEqual(caps.mime, ['video/mp4; codecs="avc1.640028"']);
  assert.deepEqual(caps.mse, ['video/mp4; codecs="avc1.640028"']);
});

test("FR-16 without Media Source Extensions nothing can be remuxed or converted", () => {
  const caps = collectCaps(() => true, undefined);
  assert.equal(caps.mime.length, PLAY_TYPES.length);
  assert.deepEqual(caps.mse, []);
  assert.deepEqual(
    collectCaps(
      () => false,
      () => false,
    ),
    { mime: [], mse: [] },
  );
});

test("FR-16 every type names a container and a codec the sidecar can match by family", () => {
  for (const type of [...PLAY_TYPES, ...APPEND_TYPES]) {
    assert.match(type, /^(video|audio)\/[a-z0-9.+-]+(; codecs="[^",]+")?$/, type);
  }
  // The conversion's own output must be askable, or no file could be converted.
  assert.ok(APPEND_TYPES.includes('video/mp4; codecs="avc1.640028"'));
  assert.ok(APPEND_TYPES.includes('video/mp4; codecs="mp4a.40.2"'));
  assert.ok(APPEND_TYPES.includes('audio/mp4; codecs="mp4a.40.2"'));
  assert.equal(new Set(PLAY_TYPES).size, PLAY_TYPES.length, "no type twice");
});

test("FR-16 outside a page there are no capabilities to report", () => {
  assert.equal(webviewCaps(), undefined);
});
