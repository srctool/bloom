// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Bloom contributors

import assert from "node:assert/strict";
import { test } from "node:test";

import type { FolderState } from "./folder.js";
import { scanMessage } from "./scan.js";

const walking = (total: number): FolderState => ({
  kind: "walking",
  total,
  sections: [],
  indexId: "i",
});

test("#69 B the scan screen counts what was found while the folder is first walked", () => {
  assert.equal(scanMessage(undefined, false), "Connecting to Croft…");
  assert.equal(scanMessage(walking(0), false), "Scanning…");
  assert.equal(scanMessage(walking(312), false), "Scanning… 312 found");
  assert.equal(scanMessage(walking(45412), false), "Scanning… 45,412 found");
});

test("#69 B the media show when the scan ends, or if it failed", () => {
  assert.equal(
    scanMessage({ kind: "ready", total: 5, sections: [], indexId: "i" }, false),
    undefined,
  );
  assert.equal(scanMessage({ kind: "failed", message: "x" }, false), undefined);
});

test("#69 B after the first scan a walk again does not bring the screen back", () => {
  assert.equal(scanMessage(walking(7), true), undefined);
  assert.equal(scanMessage(undefined, true), undefined);
});

test("#81 the loading screen takes the place of the grid, so the grid shows exactly when there is no message", () => {
  // The view draws the grid only when `scanMessage` is undefined, never both side by side.
  const states: [FolderState | undefined, boolean][] = [
    [undefined, false],
    [walking(0), false],
    [walking(1), false],
    [{ kind: "ready", total: 1, sections: [], indexId: "i" }, false],
    [{ kind: "failed", message: "x" }, false],
    [walking(3), true],
  ];
  const grids = states.map(([folder, loaded]) => scanMessage(folder, loaded) === undefined);
  assert.deepEqual(grids, [false, false, false, true, true, true]);
  assert.equal(scanMessage(walking(1), false), "Scanning… 1 found");
});
