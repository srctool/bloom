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
