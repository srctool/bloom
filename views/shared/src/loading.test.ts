// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Bloom contributors

import assert from "node:assert/strict";
import { test } from "node:test";

import { loadingLabel, waitingForImage } from "./loading.js";

test("FR-8 an image whose file isn't on screen yet shows the spinner", () => {
  assert.equal(waitingForImage("image", false, undefined, "u:b"), true, "nothing shown yet");
  assert.equal(
    waitingForImage("image", false, "u:a", "u:b"),
    true,
    "the last picture is another's",
  );
  assert.equal(waitingForImage("image", false, "u:b", undefined), true, "no address yet");
});

test("FR-8 the sharp picture replaces the spinner in one step", () => {
  assert.equal(waitingForImage("image", false, "u:b", "u:b"), false);
});

test("FR-8 no spinner for a failure, a video or nothing on screen", () => {
  assert.equal(waitingForImage("image", true, undefined, "u:b"), false);
  assert.equal(waitingForImage("video", false, undefined, "u:b"), false);
  assert.equal(waitingForImage(undefined, false, undefined, undefined), false);
});

test("FR-8 the spinner is labelled with the file's name", () => {
  assert.equal(loadingLabel("a b.png"), "Loading a b.png");
  assert.equal(loadingLabel(""), "Loading");
});
