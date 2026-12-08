// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Bloom contributors

import assert from "node:assert/strict";
import { test } from "node:test";

import { cannotShow, keptByControl, SPEEDS, speeds, togglePlay } from "./playback.js";

function player(paused: boolean, ended = false) {
  const calls: string[] = [];
  return {
    calls,
    paused,
    ended,
    async play() {
      calls.push("play");
    },
    pause() {
      calls.push("pause");
    },
  };
}

test("FR-9 play and pause toggle, and an ended video plays again", () => {
  for (const [paused, ended, call] of [
    [true, false, "play"],
    [false, false, "pause"],
    [false, true, "play"],
  ] as const) {
    const video = player(paused, ended);
    togglePlay(video);
    assert.deepEqual(video.calls, [call]);
  }
});

test("FR-9 a refused play is not an unhandled error", async () => {
  togglePlay({
    paused: true,
    ended: false,
    play: () => Promise.reject(new Error("NotSupportedError")),
    pause() {},
  });
  await new Promise((done) => setImmediate(done));
});

test("FR-9 speeds are offered in order, with one chosen elsewhere kept", () => {
  assert.deepEqual(speeds(1), SPEEDS);
  assert.deepEqual(speeds(1.75), [0.25, 0.5, 1, 1.25, 1.5, 1.75, 2]);
});

test("FR-9 a video with no picture the webview can draw can't be shown", () => {
  assert.equal(cannotShow({ videoWidth: 0, videoHeight: 0 }), true);
  assert.equal(cannotShow({ videoWidth: 640, videoHeight: 360 }), false);
});

test("FR-9 Space and Enter play or pause, except on a control that uses them", () => {
  for (const [key, tag, kept] of [
    [" ", "BLOOM-VIEWER", false],
    ["Enter", "VIDEO", false],
    [" ", "BUTTON", true],
    ["Enter", "BUTTON", true],
    ["ArrowLeft", "BUTTON", false],
    ["ArrowLeft", "SELECT", true],
    [" ", "INPUT", true],
    ["Escape", "SELECT", false],
  ] as const) {
    assert.equal(keptByControl(key, tag), kept, `${key} on ${tag}`);
  }
});
