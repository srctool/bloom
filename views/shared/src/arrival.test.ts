// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Bloom contributors

import assert from "node:assert/strict";
import { test } from "node:test";
import type { FilterEvent } from "@srctool/bloom-protocol";

import { Arrival } from "./arrival.js";
import { Carousel } from "./carousel.js";
import type { FolderState } from "./folder.js";
import { fakeSidecar } from "./sidecar.js";
import type { ThumbLoader } from "./thumbs.js";

const settle = () => new Promise((done) => setTimeout(done, 0));

/** The carousel view's side of the hand-off: a folder per filter, followed as `main.ts` does. */
function fakes(names: string[], walking = false) {
  const folders: Record<string, string[]> = { "1": names, "1.v": ["v1", "v2", "v3"] };
  let indexId = "1";
  let kind: "walking" | "ready" = walking ? "walking" : "ready";
  const asked: FilterEvent[] = [];
  const sidecar = fakeSidecar({
    "bloom.items": (params) => {
      const { indexId, from, count } = params as { indexId: string; from: number; count: number };
      const ids = folders[indexId] ?? [];
      return {
        items: ids.slice(from, from + count).map((id) => ({
          id,
          section: "",
          name: id,
          kind: "image",
          size: 1,
          mtime: 0,
        })),
      };
    },
    "bloom.media": (params) => ({ url: `u:${(params as { id: string }).id}` }),
    "bloom.position": (params) => {
      const { indexId, id } = params as { indexId: string; id: string };
      const index = (folders[indexId] ?? []).indexOf(id);
      if (index < 0) throw new Error("gone");
      return { index };
    },
  });
  const thumbs: ThumbLoader = { load: async () => ({ cancel: async () => {} }) };
  const carousel = new Carousel(
    sidecar,
    thumbs,
    () => {},
    () => {},
  );
  const show = async () => {
    const total = folders[indexId]?.length ?? 0;
    const state: FolderState = { kind, total, indexId, sections: [] };
    await carousel.folder(indexId, total);
    await arrival.folder(state);
  };
  const arrival: Arrival = new Arrival(
    sidecar,
    carousel,
    Promise.resolve({
      query: async (query: FilterEvent) => {
        asked.push(query);
        indexId = query.filter === "videos" ? "1.v" : "1";
        await settle();
        await show();
      },
    }),
  );
  const ready = () => {
    kind = "ready";
    return show();
  };
  return { names, carousel, arrival, asked, show, ready };
}

const all: FilterEvent = { filter: "all", nameFilter: "" };
const shown = (carousel: Carousel) => [carousel.position, carousel.item?.id];

test("AC-3 the carousel opens on the file the grid named, wherever it is now", async () => {
  const { arrival, carousel, show } = fakes(["a", "b", "c"]);
  await show();
  await arrival.go({ position: 0, id: "c", query: all });
  assert.deepEqual(shown(carousel), [2, "c"]);
});

test("FR-7 the carousel follows the grid's filter before opening", async () => {
  const { arrival, carousel, asked, show } = fakes(["a", "b", "c"]);
  await show();
  const query: FilterEvent = { filter: "videos", nameFilter: "" };
  await arrival.go({ position: 1, query });
  assert.deepEqual(asked, [query]);
  assert.deepEqual(shown(carousel), [1, "v2"]);
});

test("FR-1 a file the walk hasn't reached yet is waited for", async () => {
  const { names, arrival, carousel, show } = fakes(["a"], true);
  await arrival.go({ position: 1, id: "b", query: all });
  assert.equal(carousel.position, undefined);
  names.push("b");
  await show();
  assert.deepEqual(shown(carousel), [1, "b"]);
});

test("FR-11 a file that's gone leaves the carousel where it was asked to be", async () => {
  const { arrival, carousel, ready } = fakes(["a", "b"], true);
  await arrival.go({ position: 1, id: "zz", query: all });
  assert.equal(carousel.position, undefined);
  await ready();
  assert.deepEqual(shown(carousel), [1, "b"]);
});

test("FR-8 a carousel view told nothing shows the first item", async () => {
  const { carousel, show } = fakes(["a", "b"]);
  await show();
  assert.deepEqual(shown(carousel), [0, "a"]);
});

test("FR-8 leaving for the grid closes the carousel until it's shown again", async () => {
  const { arrival, carousel, show } = fakes(["a", "b", "c"]);
  await show();
  await arrival.go({ position: 1, id: "b", query: all });
  arrival.leave();
  assert.equal(carousel.position, undefined);
  await show();
  assert.equal(carousel.position, undefined);
  // The host's switcher says only which layout.
  await arrival.back();
  assert.deepEqual(shown(carousel), [1, "b"]);
});

test("AC-3 of two places asked for at once, the last wins", async () => {
  const { arrival, carousel, show } = fakes(["a", "b", "c"]);
  await show();
  await Promise.all([
    arrival.go({ position: 1, id: "b", query: all }),
    arrival.go({ position: 2, id: "c", query: all }),
  ]);
  assert.deepEqual(shown(carousel), [2, "c"]);
});

test("FR-8 a place that arrives after leaving doesn't reopen the carousel", async () => {
  const { arrival, carousel, show } = fakes(["a", "b"]);
  await show();
  const going = arrival.go({ position: 1, id: "b", query: all });
  arrival.leave();
  await going;
  assert.equal(carousel.position, undefined);
});

test("FR-8 being told again that it's current keeps the file stepped to", async () => {
  const { arrival, carousel, show } = fakes(["a", "b", "c"]);
  await show();
  await carousel.step(1);
  await arrival.back();
  assert.deepEqual(shown(carousel), [1, "b"]);
});
