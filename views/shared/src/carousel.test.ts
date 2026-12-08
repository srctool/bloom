// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Bloom contributors

import assert from "node:assert/strict";
import { test } from "node:test";

import { Carousel } from "./carousel.js";
import { sectionOf } from "./layout.js";
import { fakeSidecar } from "./sidecar.js";
import type { ThumbLoader } from "./thumbs.js";

/** A folder whose ids are `names`, in grid order; tests change it as a walk would. */
function fakes(names: string[]) {
  const sidecar = fakeSidecar({
    "bloom.items": (params) => {
      const { from, count } = params as { from: number; count: number };
      return {
        items: names.slice(from, from + count).map((id) => ({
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
      const index = names.indexOf((params as { id: string }).id);
      if (index < 0) throw new Error("gone");
      return { index };
    },
  });
  const thumbs: ThumbLoader = {
    load: async () => ({ cancel: async () => {} }),
  };
  const carousel = new Carousel(
    sidecar,
    thumbs,
    () => {},
    () => {},
  );
  return { names, carousel };
}

const shown = (carousel: Carousel) => [carousel.position, carousel.item?.id];

test("AC-3 arrows move through the whole grid order and stop at its ends", async () => {
  const { carousel } = fakes(["a", "b", "c"]);
  await carousel.folder("1", 3);
  await carousel.open(1);
  assert.deepEqual(shown(carousel), [1, "b"]);
  assert.deepEqual(carousel.media, { url: "u:b" });
  await carousel.step(1);
  await carousel.step(1);
  assert.deepEqual(shown(carousel), [2, "c"]);
  await carousel.step(-5);
  assert.deepEqual(shown(carousel), [0, "a"]);
});

test("AC-3 closing says where the grid should be", async () => {
  const { carousel } = fakes(["a", "b", "c"]);
  await carousel.folder("1", 3);
  await carousel.open(0);
  await carousel.step(1);
  assert.equal(carousel.close(), 1);
  assert.equal(carousel.position, undefined);
  assert.equal(carousel.close(), undefined);
});

test("FR-8 the filmstrip is the items around the shown one, in order", async () => {
  const { carousel } = fakes(Array.from({ length: 30 }, (_, i) => `i${i}`));
  await carousel.folder("1", 30);
  await carousel.open(10);
  const positions = carousel.strip().map((entry) => entry.position);
  assert.deepEqual(positions, [5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15]);
});

test("FR-8 files found while it's open don't change what's shown", async () => {
  const { names, carousel } = fakes(["b", "c"]);
  await carousel.folder("1", 2);
  await carousel.open(0);
  names.unshift("a");
  await carousel.folder("1", 3);
  assert.deepEqual(shown(carousel), [1, "b"]);
});

test("FR-8 an item that's gone gives way to the one now at its place", async () => {
  const { names, carousel } = fakes(["a", "b", "c"]);
  await carousel.folder("1", 3);
  await carousel.open(2);
  names.pop();
  await carousel.folder("1", 2);
  assert.deepEqual(shown(carousel), [1, "b"]);
  names.length = 0;
  await carousel.folder("1", 0);
  assert.equal(carousel.position, undefined);
});

test("AC-3 the section of a position, to expand it on the way back", () => {
  const sections = [
    { path: "", count: 2 },
    { path: "a", count: 0 },
    { path: "b", count: 3 },
  ];
  assert.equal(sectionOf(sections, 1), "");
  assert.equal(sectionOf(sections, 2), "b");
  assert.equal(sectionOf(sections, 5), undefined);
});

test("FR-11 a renamed shown file is followed, and its address asked anew", async () => {
  const { names, carousel } = fakes(["a", "b", "c"]);
  await carousel.folder("1", 3);
  await carousel.open(0);
  // "a" was renamed so that it now sorts last.
  names.splice(0, 3, "b", "c", "a");
  await carousel.folder("1", 3, ["a"]);
  assert.equal(carousel.position, 2);
  assert.equal(carousel.item?.id, "a");
  assert.deepEqual(carousel.media, { url: "u:a" });
});

test("FR-11 when the shown file is removed the carousel stays where it was", async () => {
  const { names, carousel } = fakes(["a", "b", "c"]);
  await carousel.folder("1", 3);
  await carousel.open(1);
  names.splice(1, 1);
  await carousel.folder("1", 2, []);
  assert.equal(carousel.position, 1);
  assert.equal(carousel.item?.id, "c");
});
