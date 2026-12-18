// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Bloom contributors

import assert from "node:assert/strict";
import { test } from "node:test";

import { folderTree } from "./tree.js";

test("FR-6 the folders are a tree, each counting what it and its subfolders hold", () => {
  const tree = folderTree([
    { path: "", count: 1 },
    { path: "2025/May", count: 2 },
    { path: "2025/June/Trip", count: 3 },
    { path: "Scans", count: 4 },
  ]);
  assert.deepEqual(
    tree.map((node) => [node.name, node.count, node.section]),
    [
      ["Top folder", 1, ""],
      // Holds nothing itself: choosing it goes to its first folder that does.
      ["2025", 5, "2025/May"],
      ["Scans", 4, "Scans"],
    ],
  );
  const year = tree[1];
  assert.deepEqual(
    year?.children.map((node) => [node.name, node.path, node.count, node.section]),
    [
      ["May", "2025/May", 2, "2025/May"],
      ["June", "2025/June", 3, "2025/June/Trip"],
    ],
  );
  assert.equal(year?.children[1]?.children[0]?.name, "Trip");
});
