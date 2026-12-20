// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Bloom contributors

import assert from "node:assert/strict";
import { test } from "node:test";

import { fitted, MAX_SCALE, panned, zoomed } from "./zoom.js";

const image = { width: 4000, height: 2000 };
const box = { width: 1000, height: 800 };
const centre = { x: 0, y: 0 };

test("FR-8 fit shows the whole image and never enlarges a small one", () => {
  assert.deepEqual(fitted(image, box), { scale: 0.25, x: 0, y: 0 });
  assert.deepEqual(fitted({ width: 100, height: 50 }, box), { scale: 1, x: 0, y: 0 });
});

test("FR-8 zooming keeps the point under the pointer still", () => {
  const anchor = { x: 100, y: -50 };
  const view = zoomed(fitted(image, box), 1, anchor, image, box);
  // The point was 100 right of centre at a quarter size, so 400 right at full size.
  assert.deepEqual(view, { scale: 1, x: -300, y: 150 });
});

test("FR-8 zoom stays between fit and the largest", () => {
  const view = fitted(image, box);
  assert.equal(zoomed(view, 0.01, centre, image, box).scale, 0.25);
  assert.equal(zoomed(view, 100, centre, image, box).scale, MAX_SCALE);
  // A small image can still be enlarged, and back down to its own size.
  const small = { width: 100, height: 50 };
  assert.equal(zoomed(fitted(small, box), 0.5, centre, small, box).scale, 1);
});

test("FR-8 panning stops at the image's edges, and not at all when it fits", () => {
  const view = zoomed(fitted(image, box), 1, centre, image, box);
  assert.deepEqual(panned(view, 99999, -99999, image, box), { scale: 1, x: 1500, y: -600 });
  assert.deepEqual(panned(fitted(image, box), 50, 50, image, box), { scale: 0.25, x: 0, y: 0 });
});
