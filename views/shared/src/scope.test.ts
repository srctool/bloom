// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Bloom contributors

import assert from "node:assert/strict";
import { test } from "node:test";

import { scoped, scopedSidecar } from "./scope.js";
import { fakeSidecar } from "./sidecar.js";

const sections = [
  { path: "", count: 2 },
  { path: "a", count: 3 },
  { path: "a/b", count: 4 },
  { path: "ab", count: 5 },
];

test("FR-6 a chosen folder shows what it and its subfolders hold, and nothing else", () => {
  assert.deepEqual(scoped(sections, "a"), { from: 2, total: 7, sections: sections.slice(1, 3) });
  assert.deepEqual(scoped(sections, "ab"), { from: 9, total: 5, sections: sections.slice(3) });
  // The top folder is only its own files; no choice is everything.
  assert.deepEqual(scoped(sections, ""), { from: 0, total: 2, sections: sections.slice(0, 1) });
  assert.deepEqual(scoped(sections, undefined), { from: 0, total: 14, sections });
  assert.deepEqual(scoped(sections, "gone"), { from: 0, total: 0, sections: [] });
});

test("FR-6 positions are counted within the chosen folder", async () => {
  const asked: unknown[] = [];
  const sidecar = scopedSidecar(
    fakeSidecar({
      "bloom.items": (params) => {
        asked.push(params);
        return { items: [] };
      },
      "bloom.position": (params) => ({ index: (params as { id: string }).id === "in" ? 4 : 11 }),
    }),
  );
  sidecar.to(2, 7);
  await sidecar.call("bloom.items", { indexId: "1", from: 5, count: 10 });
  assert.deepEqual(asked, [{ indexId: "1", from: 7, count: 2 }]);
  assert.deepEqual(await sidecar.call("bloom.position", { indexId: "1", id: "in" }), { index: 2 });
  await assert.rejects(sidecar.call("bloom.position", { indexId: "1", id: "out" }));
});
