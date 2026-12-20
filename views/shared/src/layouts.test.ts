// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Bloom contributors

import assert from "node:assert/strict";
import { test } from "node:test";

import {
  CAROUSEL,
  GRID,
  LayoutEvents,
  planHandoff,
  readHandoff,
  readLayout,
  sameQuery,
  switchTo,
} from "./layouts.js";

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

const all = { filter: "all", nameFilter: "" } as const;

test("FR-6 a folder picked in the grid is the one the carousel shows, also when it only differs in the folder", () => {
  const plan = planHandoff(
    { scope: "2026/Rome", query: all },
    { id: "x", query: all, scope: "2026/Oslo" },
  );
  assert.equal(plan.scope, "2026/Oslo");
  assert.equal(plan.scopeChanged, true, "the old folder's positions are dropped");
  assert.equal(
    plan.queryChanged,
    false,
    "no other index is opened, so the folder is applied at once",
  );
});

test("FR-6 choosing every folder again reaches the carousel: no folder is a change too", () => {
  const plan = planHandoff({ scope: "2026/Rome", query: all }, { id: "x", query: all });
  assert.equal(plan.scope, undefined);
  assert.equal(plan.scopeChanged, true);
  assert.equal(
    planHandoff({ scope: undefined, query: all }, { id: "x", query: all }).scopeChanged,
    false,
  );
});

test("FR-8 a filter that differs opens another index, and the same one keeps the index", () => {
  const videos = { filter: "videos", nameFilter: "" } as const;
  assert.equal(planHandoff({ scope: undefined, query: all }, { query: videos }).queryChanged, true);
  assert.equal(
    planHandoff({ scope: undefined, query: videos }, { query: videos }).queryChanged,
    false,
  );
});

test("FR-8 a switch from the host's picker carries nothing, so the view keeps its folder and filter", () => {
  const now = { scope: "2026/Rome", query: all };
  assert.deepEqual(planHandoff(now, {}), { ...now, scopeChanged: false, queryChanged: false });
});

test("FR-6 a switch that arrives before the view is ready is kept, and the latest one wins", () => {
  const events = new LayoutEvents();
  events.push({ layoutId: "carousel", params: { scope: "old" } });
  events.push({ layoutId: "carousel", params: { scope: "new" } });
  const got: unknown[] = [];
  assert.equal(
    events.ready((params) => got.push(params)),
    true,
  );
  assert.deepEqual(got, [{ layoutId: "carousel", params: { scope: "new" } }]);
  events.push({ layoutId: "grid" });
  assert.equal(got.length, 2, "afterwards they go straight through");
  assert.equal(
    new LayoutEvents().ready(() => {}),
    false,
    "nothing waiting",
  );
});

test("FR-6 the folder tree's docking and width travel with the switch, kept within its limits", async () => {
  assert.deepEqual(readHandoff({ tree: { docked: true, width: 300 } }), {
    tree: { docked: true, width: 300 },
  });
  assert.equal(readHandoff({ tree: { docked: "yes", width: 99999 } }).tree?.docked, false);
  assert.ok((readHandoff({ tree: { docked: true, width: 99999 } }).tree?.width ?? 0) < 99999);
  const calls: unknown[] = [];
  const host = {
    async request(method: string, params?: unknown) {
      calls.push([method, params]);
      return null;
    },
  };
  await switchTo(host, CAROUSEL, { id: "a", tree: { docked: true, width: 280 } });
  assert.deepEqual(calls[0], [
    "workbench.setLayout",
    { layoutId: "carousel", params: { id: "a", tree: { docked: true, width: 280 } } },
  ]);
});
