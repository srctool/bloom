// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Bloom contributors

import assert from "node:assert/strict";
import { test } from "node:test";

import {
  advanceAfterEnd,
  canFloat,
  cannotShow,
  clock,
  keptByControl,
  plays,
  SPEEDS,
  scrubFraction,
  scrubTime,
  speeds,
  startsPan,
  togglePlay,
  volumeLevel,
} from "./playback.js";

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

test("FR-9 times show as a player shows them", () => {
  assert.equal(clock(7.9), "0:07");
  assert.equal(clock(723), "12:03");
  assert.equal(clock(3723), "1:02:03");
  assert.equal(clock(Number.NaN), "0:00");
  assert.equal(clock(-4), "0:00");
});

test("FR-9 the scrub bar maps to time and back, and is safe before the length is known", () => {
  assert.equal(scrubTime(0.5, 120), 60);
  assert.equal(scrubTime(2, 120), 120);
  assert.equal(scrubTime(0.5, Number.NaN), 0);
  assert.equal(scrubTime(0.5, Number.POSITIVE_INFINITY), 0);
  assert.equal(scrubFraction(30, 120), 0.25);
  assert.equal(scrubFraction(300, 120), 1);
  assert.equal(scrubFraction(5, 0), 0);
});

test("FR-9 the volume button shows muted at zero or when muted", () => {
  assert.equal(volumeLevel(1, true), "muted");
  assert.equal(volumeLevel(0, false), "muted");
  assert.equal(volumeLevel(0.3, false), "low");
  assert.equal(volumeLevel(0.8, false), "high");
});

test("FR-9 picture in picture is offered only where the webview can do it", () => {
  const video = { requestPictureInPicture: () => {} };
  assert.equal(canFloat({ pictureInPictureEnabled: true }, video), true);
  assert.equal(canFloat({ pictureInPictureEnabled: false }, video), false);
  assert.equal(canFloat({}, video), false);
  assert.equal(canFloat({ pictureInPictureEnabled: true }, {}), false);
  assert.equal(
    canFloat({ pictureInPictureEnabled: true }, { ...video, disablePictureInPicture: true }),
    false,
  );
});

test("FR-9 with the Videos filter a finished video moves on to the next video", () => {
  assert.equal(advanceAfterEnd("videos", false, 3, 10), 1);
  assert.equal(advanceAfterEnd("videos", false, 0, 2), 1);
});

test("FR-9 it stops at the end of the filtered list, with no wrap-around", () => {
  assert.equal(advanceAfterEnd("videos", false, 9, 10), undefined);
  assert.equal(advanceAfterEnd("videos", false, 0, 1), undefined);
});

test("FR-9 All, Images or Loop leave a finished video where it is", () => {
  assert.equal(advanceAfterEnd("all", false, 3, 10), undefined);
  assert.equal(advanceAfterEnd("images", false, 3, 10), undefined);
  assert.equal(advanceAfterEnd("videos", true, 3, 10), undefined);
});

test("FR-9 a press on the video bar doesn't start a pan, so its buttons get their click", () => {
  // From the stage a press on a button in the bar names the bar, which is a shadow host.
  assert.equal(startsPan(0, ["bloom-controls", "div", "bloom-viewer"]), false);
  assert.equal(startsPan(0, ["button", "bloom-controls", "div"]), false);
  assert.equal(startsPan(0, ["input", "bloom-controls"]), false, "the scrub and volume sliders");
});

test("FR-9 a press on the picture or the empty stage still pans, and only with the main button", () => {
  assert.equal(startsPan(0, ["img", "div"]), true);
  assert.equal(startsPan(0, ["div"]), true);
  assert.equal(startsPan(2, ["img", "div"]), false);
  assert.equal(startsPan(0, ["video", "div"]), false, "the video itself plays and pauses on click");
});

test("FR-18 a video and an audio file play; a picture doesn't", () => {
  assert.equal(plays("video"), true);
  assert.equal(plays("audio"), true);
  assert.equal(plays("image"), false);
  assert.equal(plays(undefined), false);
});
