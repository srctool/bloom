// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Bloom contributors

import assert from "node:assert/strict";
import { test } from "node:test";

import { columnsFor, layout, move, positionsIn, rowOf, TILE_SIZES } from "./layout.js";

const SECTIONS = [
  { path: "", count: 5 },
  { path: "a", count: 2 },
  { path: "a/b", count: 7 },
];
const none = new Set<string>();

test("FR-4 rows are a header per section then its tiles, by position in the whole index", () => {
  assert.deepEqual(layout(SECTIONS, 3, none), [
    { kind: "header", path: "", count: 5, collapsed: false },
    { kind: "tiles", from: 0, count: 3 },
    { kind: "tiles", from: 3, count: 2 },
    { kind: "header", path: "a", count: 2, collapsed: false },
    { kind: "tiles", from: 5, count: 2 },
    { kind: "header", path: "a/b", count: 7, collapsed: false },
    { kind: "tiles", from: 7, count: 3 },
    { kind: "tiles", from: 10, count: 3 },
    { kind: "tiles", from: 13, count: 1 },
  ]);
});

test("FR-5 a collapsed section keeps its header and its items' positions", () => {
  assert.deepEqual(layout(SECTIONS, 3, new Set(["a", ""])), [
    { kind: "header", path: "", count: 5, collapsed: true },
    { kind: "header", path: "a", count: 2, collapsed: true },
    { kind: "header", path: "a/b", count: 7, collapsed: false },
    { kind: "tiles", from: 7, count: 3 },
    { kind: "tiles", from: 10, count: 3 },
    { kind: "tiles", from: 13, count: 1 },
  ]);
});

test("FR-4 an empty section (an unreadable folder) has only its header", () => {
  assert.equal(layout([{ path: "x", count: 0 }], 4, none).length, 1);
});

test("FR-4 there are five tile sizes and at least one column", () => {
  assert.equal(TILE_SIZES.length, 5);
  assert.equal(columnsFor(1000, 100, 8), 9);
  assert.equal(columnsFor(50, 300, 8), 1);
});

test("FR-4 the positions of a range of rows", () => {
  const rows = layout(SECTIONS, 3, none);
  assert.deepEqual(positionsIn(rows, 0, 2), [0, 1, 2, 3, 4]);
  assert.deepEqual(positionsIn(rows, 3, 4), [5, 6]);
  assert.deepEqual(positionsIn(rows, -5, 100).length, 14);
});

test("FR-4 arrows move the selection by tile and by row, across sections", () => {
  const rows = layout(SECTIONS, 3, none);
  assert.equal(move(rows, undefined, "right"), 0);
  assert.equal(move(rows, 0, "left"), 0);
  assert.equal(move(rows, 2, "right"), 3);
  assert.equal(move(rows, 1, "down"), 4);
  assert.equal(move(rows, 2, "down"), 4, "a shorter row takes its last tile");
  assert.equal(move(rows, 4, "down"), 6, "into the next section, same column");
  assert.equal(move(rows, 6, "up"), 4);
  assert.equal(move(rows, 13, "down"), 13);
  assert.equal(move(rows, 13, "right"), 13);
});

test("FR-5 the selection skips collapsed sections", () => {
  const rows = layout(SECTIONS, 3, new Set(["a"]));
  assert.equal(move(rows, 4, "right"), 7);
  assert.equal(move(rows, 7, "left"), 4);
  assert.equal(move(rows, 5, "right"), 0, "a hidden selection starts over");
  assert.equal(rowOf(rows, 7), 5);
  assert.equal(rowOf(rows, 5), undefined);
});
