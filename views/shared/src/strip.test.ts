// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Bloom contributors

import assert from "node:assert/strict";
import { test } from "node:test";

import { inView, scrollFor } from "./strip.js";

test("FR-8 only the cells in view, and a few beside them, are drawn", () => {
  // 500 px wide, scrolled to cell 100 of 45,000.
  assert.deepEqual(inView(6000, 500, 60, 45_000, 2), { from: 98, to: 111 });
  assert.deepEqual(inView(0, 500, 60, 3, 2), { from: 0, to: 3 });
  assert.deepEqual(inView(0, 500, 60, 0, 2), { from: 0, to: 0 });
});

test("FR-8 the shown item is scrolled to the middle once it leaves the view", () => {
  assert.equal(scrollFor(2, 0, 500, 60), undefined);
  assert.equal(scrollFor(100, 0, 500, 60), 5780);
  assert.equal(scrollFor(0, 3000, 500, 60), 0);
});
