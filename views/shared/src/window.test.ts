// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Bloom contributors

import assert from "node:assert/strict";
import { test } from "node:test";

import { fakeSidecar } from "./sidecar.js";
import { KEEP_THUMBS, ThumbCache } from "./thumbcache.js";
import type { Show, ThumbLoader } from "./thumbs.js";
import { GridWindow } from "./window.js";

/** A folder of `total` items, `i<position>`, and a thumbnail loader the test answers by hand. */
function fakes(total = 10_000) {
  const fetched: [number, number][] = [];
  const requests: { ids: string[]; size: number; show: Show; cancelled: boolean }[] = [];
  const sidecar = fakeSidecar({
    "bloom.items": (params) => {
      const { from, count } = params as { from: number; count: number };
      fetched.push([from, count]);
      const items = [];
      for (let at = from; at < Math.min(total, from + count); at++) {
        items.push({ id: `i${at}`, section: "", name: `${at}.png`, kind: "image", size: 1 });
      }
      return { items };
    },
  });
  const thumbs: ThumbLoader = {
    async load(_indexId, ids, size, show) {
      const request = { ids, size, show, cancelled: false };
      requests.push(request);
      return {
        async cancel() {
          request.cancelled = true;
        },
      };
    },
  };
  let changes = 0;
  const grid = new GridWindow(sidecar, thumbs, () => changes++);
  return { grid, fetched, requests, changes: () => changes };
}

const range = (from: number, to: number) => Array.from({ length: to - from }, (_, i) => from + i);

test("FR-4 fetches only what's shown and asks for visible thumbnails first", async () => {
  const { grid, fetched, requests, changes } = fakes();
  grid.open("1");
  await grid.show(range(20, 24), range(16, 20).concat(range(24, 28)), 2);

  assert.deepEqual(fetched, [[16, 12]]);
  assert.equal(grid.item(21)?.name, "21.png");
  assert.equal(grid.item(40), undefined);
  assert.deepEqual(requests[0]?.ids.slice(0, 4), ["i20", "i21", "i22", "i23"]);
  assert.equal(requests[0]?.ids.length, 12);
  assert.equal(requests[0]?.size, 2);
  assert.ok(changes() > 0);

  requests[0]?.show("i20", "data:20");
  requests[0]?.show("i21", undefined);
  assert.equal(grid.thumb("i20"), "data:20");
  assert.equal(grid.thumb("i21"), null, "no thumbnail: the placeholder");
  assert.equal(grid.thumb("i22"), undefined, "still to come");
});

test("FR-4 scrolling cancels the old request and asks only for what's missing", async () => {
  const { grid, fetched, requests } = fakes();
  grid.open("1");
  await grid.show(range(0, 4), [], 2);
  requests[0]?.show("i0", "data:0");
  await grid.show(range(0, 8), [], 2);

  assert.equal(requests[0]?.cancelled, true);
  assert.deepEqual(fetched, [
    [0, 4],
    [4, 4],
  ]);
  assert.deepEqual(
    requests[1]?.ids,
    range(1, 8).map((at) => `i${at}`),
  );
});

test("FR-4 a new size asks for the thumbnails again, showing none of the old size meanwhile", async () => {
  const { grid, requests } = fakes();
  grid.open("1");
  await grid.show([0], [], 1);
  requests[0]?.show("i0", "data:small");
  await grid.show([0], [], 5);
  assert.deepEqual(requests[1]?.ids, ["i0"]);
  assert.equal(grid.thumb("i0"), undefined, "a loading tile, not a soft one");
  requests[1]?.show("i0", "data:large");
  assert.equal(grid.thumb("i0"), "data:large");
});

test("NFR-5 the view keeps a bounded number of thumbnails, dropping the oldest", async () => {
  const { grid, requests } = fakes();
  grid.open("1");
  for (let from = 0; from < KEEP_THUMBS + 200; from += 100) {
    await grid.show(range(from, from + 100), [], 2);
    const request = requests.at(-1);
    for (const id of request?.ids ?? []) request?.show(id, `data:${id}`);
  }
  assert.equal(grid.thumb("i0"), undefined);
  assert.equal(grid.thumb(`i${KEEP_THUMBS + 199}`), `data:i${KEEP_THUMBS + 199}`);
  assert.equal(grid.held, KEEP_THUMBS);
});

test("FR-1 when the walk adds files, positions are read again", async () => {
  const { grid, fetched } = fakes();
  grid.open("1");
  await grid.show([0, 1], [], 2);
  grid.moved();
  assert.equal(grid.fresh(0), undefined);
  await grid.show([0, 1], [], 2);
  assert.equal(fetched.length, 2);
});

test("FR-4 items that arrive for a folder no longer shown are ignored", async () => {
  const { grid, requests } = fakes();
  grid.open("1");
  const showing = grid.show([0], [], 2);
  grid.open("2");
  await showing;
  assert.equal(grid.item(0), undefined);
  assert.equal(requests.length, 0);
});

test("FR-11 a rewritten file's thumbnail is asked again, keeping the old until then", async () => {
  const { grid, requests } = fakes();
  grid.open("1");
  await grid.show([0, 1], [], 2);
  requests[0]?.show("i0", "data:old");
  requests[0]?.show("i1", "data:1");
  grid.stale(["i0"]);
  grid.moved();
  assert.equal(grid.thumb("i0"), "data:old");
  await grid.show([0, 1], [], 2);
  assert.deepEqual(requests[1]?.ids, ["i0"]);
});

test("FR-4 while positions are read again, the grid keeps showing what it had", async () => {
  const { grid, fetched } = fakes();
  grid.open("1");
  await grid.show([0, 1], [], 2);
  grid.moved();
  assert.equal(grid.item(0)?.name, "0.png", "no blank tiles in between");
  assert.equal(grid.fresh(0), undefined, "but not something to act on");
  await grid.show([0, 1], [], 2);
  assert.equal(grid.fresh(0)?.name, "0.png");
  assert.equal(fetched.length, 2);
  grid.open("2");
  assert.equal(grid.item(0), undefined, "another folder starts empty");
});

test("#69 C a filter or folder change keeps the thumbnails already made and asks only for the rest", async () => {
  const { grid, requests } = fakes();
  grid.open("1");
  await grid.show([0, 1], [], 2);
  requests[0]?.show("i0", "data:0");
  requests[0]?.show("i1", "data:1");
  // Another filter: a new index, the same files at the same or other positions.
  grid.open("2");
  grid.reset();
  assert.equal(grid.thumb("i0"), "data:0", "still there while the items are read again");
  await grid.show([0, 1, 2], [], 2);
  assert.deepEqual(requests[1]?.ids, ["i2"], "only the one not held");
});

test("#69 C two windows on one cache share what either has loaded", () => {
  const cache = new ThumbCache();
  const idle: ThumbLoader = { load: async () => ({ cancel: async () => {} }) };
  const sidecar = fakeSidecar({ "bloom.items": () => ({ items: [] }) });
  const a = new GridWindow(sidecar, idle, () => {}, cache);
  const b = new GridWindow(sidecar, idle, () => {}, cache);
  cache.set("x", 3, "data:x");
  assert.equal(a.thumb("x"), "data:x");
  assert.equal(b.thumb("x"), "data:x");
});

test("#76 a thumbnail of another size never stands in: the tile waits for the sharp one", async () => {
  const cache = new ThumbCache();
  const idle: ThumbLoader = { load: async () => ({ cancel: async () => {} }) };
  const sidecar = fakeSidecar({ "bloom.items": () => ({ items: [] }) });
  const grid = new GridWindow(sidecar, idle, () => {}, cache);
  grid.open("1");
  cache.set("a", 2, "data:small");
  await grid.show([], [], 4);
  assert.equal(grid.thumb("a"), undefined, "no soft stand-in at the other size");
  await grid.show([], [], 2);
  assert.equal(grid.thumb("a"), "data:small");
});

test("FR-4 a video waits for the view's own frame before the sidecar is asked for one", async () => {
  const requests: string[][] = [];
  const sidecar = fakeSidecar({
    "bloom.items": () => ({
      items: [
        { id: "v1", section: "", name: "a.mkv", kind: "video", size: 1 },
        { id: "v2", section: "", name: "b.mkv", kind: "video", size: 1 },
        { id: "p1", section: "", name: "c.png", kind: "image", size: 1 },
      ],
    }),
  });
  const thumbs: ThumbLoader = {
    async load(_indexId, ids) {
      requests.push(ids);
      return { async cancel() {} };
    },
  };
  // The view could not grab a frame from v2 only.
  const failed = new Set<string>();
  const grid = new GridWindow(
    sidecar,
    thumbs,
    () => {},
    new ThumbCache(),
    undefined,
    (item) => item.kind === "video" && !failed.has(item.id),
  );
  grid.open("1");
  await grid.show([0, 1, 2], [], 2);
  assert.deepEqual(requests.at(-1), ["p1"], "images go straight to the sidecar");
  failed.add("v2");
  await grid.show([0, 1, 2], [], 2);
  assert.deepEqual(requests.at(-1), ["v2", "p1"], "a failed grab is asked from FFmpeg");
});
