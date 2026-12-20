// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Bloom contributors

import assert from "node:assert/strict";
import { test } from "node:test";

import { CAROUSEL, GRID, readHandoff, readLayout, sameQuery, switchTo } from "./layouts.js";

test("FR-8 the item, the filter and the folder travel with the switch to the carousel", async () => {
  const calls: unknown[] = [];
  const host = {
    async request(method: string, params?: unknown) {
      calls.push([method, params]);
      return null;
    },
  };
  await switchTo(host, CAROUSEL, {
    id: "abc",
    query: { filter: "videos", nameFilter: "trip" },
    scope: "2026/Rome",
  });
  assert.deepEqual(calls, [
    [
      "workbench.setLayout",
      {
        layoutId: "carousel",
        params: { id: "abc", query: { filter: "videos", nameFilter: "trip" }, scope: "2026/Rome" },
      },
    ],
  ]);
});

test("FR-8 going back to the grid hands over the item the carousel was on", async () => {
  const calls: unknown[] = [];
  const host = {
    async request(method: string, params?: unknown) {
      calls.push([method, params]);
      return null;
    },
  };
  await switchTo(host, GRID, { id: "abc" });
  assert.deepEqual(calls[0], ["workbench.setLayout", { layoutId: "grid", params: { id: "abc" } }]);
});

test("FR-8 what arrives is read as it was sent, and what is wrong is left out", () => {
  const sent = { id: "abc", query: { filter: "images", nameFilter: "x" }, scope: "" };
  assert.deepEqual(readHandoff(sent), sent);
  assert.deepEqual(readLayout({ layoutId: "grid", params: sent }), {
    layoutId: "grid",
    handoff: sent,
  });
  assert.deepEqual(readHandoff({ id: 3, query: { filter: "bogus" }, scope: 4 }), {});
  assert.deepEqual(readHandoff(undefined), {});
  assert.deepEqual(readHandoff({ query: { filter: "videos" } }), {
    query: { filter: "videos", nameFilter: "" },
  });
  assert.equal(readLayout({ params: {} }), undefined, "a notification without a layout id");
  assert.deepEqual(readLayout({ layoutId: "carousel" }), { layoutId: "carousel", handoff: {} });
});

test("FR-4 the two layouts show the same files: the same filter is recognised as the same", () => {
  assert.equal(
    sameQuery({ filter: "all", nameFilter: "" }, { filter: "all", nameFilter: "" }),
    true,
  );
  assert.equal(
    sameQuery({ filter: "all", nameFilter: "" }, { filter: "videos", nameFilter: "" }),
    false,
  );
  assert.equal(
    sameQuery({ filter: "all", nameFilter: "a" }, { filter: "all", nameFilter: "" }),
    false,
  );
});
