// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Bloom contributors

import assert from "node:assert/strict";
import { test } from "node:test";

import { centreFor, easeOut, GLIDE_MS, Glider } from "./glide.js";

/** A clock the test turns by hand. */
function fakes(reduced = false) {
  let x = 0;
  let pending: ((now: number) => void) | undefined;
  let frames = 0;
  const clock = {
    frame(run: (now: number) => void) {
      pending = run;
      return ++frames;
    },
    cancel() {
      pending = undefined;
    },
  };
  const glider = new Glider(
    () => x,
    (value) => {
      x = value;
    },
    clock,
    () => reduced,
  );
  const at = (now: number) => {
    const run = pending;
    pending = undefined;
    run?.(now);
  };
  return { glider, at, x: () => x, idle: () => pending === undefined };
}

test("FR-8 the strip keeps the shown item in the middle, inside its ends", () => {
  assert.equal(centreFor(10, 400, 100, 50), 10 * 100 - 150);
  assert.equal(centreFor(0, 400, 100, 50), 0, "not before the first");
  assert.equal(centreFor(49, 400, 100, 50), 50 * 100 - 400, "not past the last");
  assert.equal(centreFor(1, 400, 100, 2), 0, "a strip that fits doesn't move");
});

test("FR-8 the glide is eased: quick at first, soft at the end, and lands exactly", () => {
  assert.equal(easeOut(0), 0);
  assert.equal(easeOut(1), 1);
  assert.ok(easeOut(0.5) > 0.5, "more than half the way in half the time");
  assert.ok(easeOut(0.9) < 1);
  assert.equal(easeOut(2), 1);
});

test("FR-8 the strip glides to the new item over the glide time, then rests", () => {
  const { glider, at, x, idle } = fakes();
  glider.to(1000);
  at(0);
  assert.equal(x(), 0);
  at(GLIDE_MS / 2);
  assert.ok(x() > 0 && x() < 1000);
  at(GLIDE_MS);
  assert.equal(x(), 1000);
  assert.equal(idle(), true, "no frame is asked for once it has arrived");
  assert.equal(glider.moving, false);
});

test("NFR-4 holding an arrow key retargets from where the strip is and queues nothing", () => {
  const { glider, at, x } = fakes();
  glider.to(100);
  at(0);
  at(50);
  const mid = x();
  glider.to(200);
  glider.to(300);
  glider.to(400);
  at(60);
  assert.equal(x(), mid, "the new glide starts where the strip was, without a jump");
  at(60 + GLIDE_MS);
  assert.equal(x(), 400, "it follows the latest target only");
});

test("FR-8 with reduced motion the strip jumps, and a jump can be asked for", () => {
  const reduced = fakes(true);
  reduced.glider.to(500);
  assert.equal(reduced.x(), 500);
  assert.equal(reduced.glider.moving, false);
  const moving = fakes();
  moving.glider.to(500, true);
  assert.equal(moving.x(), 500);
  assert.equal(moving.glider.moving, false);
});

test("FR-8 a hand on the strip stops the glide where it is", () => {
  const { glider, at, x } = fakes();
  glider.to(1000);
  at(0);
  at(80);
  const held = x();
  glider.stop();
  at(200);
  assert.equal(x(), held);
});
