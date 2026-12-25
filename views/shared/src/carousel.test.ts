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
  const preloaded: string[] = [];
  const carousel = new Carousel(
    sidecar,
    thumbs,
    (id) => preloaded.push(id),
    () => {},
  );
  return { names, carousel, preloaded };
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

test("FR-8 the filmstrip has every item, and reads the ones in view", async () => {
  const { carousel } = fakes(Array.from({ length: 300 }, (_, i) => `i${i}`));
  await carousel.folder("1", 300);
  await carousel.open(10);
  await carousel.see({ from: 200, to: 203 });
  assert.deepEqual(
    carousel.strip().map((entry) => [entry.position, entry.item?.id]),
    [
      [200, "i200"],
      [201, "i201"],
      [202, "i202"],
    ],
  );
  // Looking elsewhere in the strip doesn't change what's shown large.
  assert.deepEqual(shown(carousel), [10, "i10"]);
  await carousel.step(1);
  assert.deepEqual(shown(carousel), [11, "i11"]);
  assert.equal(carousel.strip()[0]?.position, 200);
});

test("FR-8 scrolling while a step is loading doesn't lose the shown item", async () => {
  const { carousel } = fakes(Array.from({ length: 300 }, (_, i) => `i${i}`));
  await carousel.folder("1", 300);
  const opening = carousel.open(10);
  const looking = carousel.see({ from: 200, to: 203 });
  await Promise.all([opening, looking]);
  assert.deepEqual(shown(carousel), [10, "i10"]);
  assert.deepEqual(carousel.media, { url: "u:i10" });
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

test("FR-8 a new filter keeps the shown file and the arrows step only through what is left", async () => {
  const { names, carousel } = fakes(["a", "b", "c", "d", "e"]);
  await carousel.folder("1", 5);
  await carousel.open(3);
  assert.deepEqual(shown(carousel), [3, "d"]);
  // Another filter: an index of only b, d and e.
  names.splice(0, names.length, "b", "d", "e");
  await carousel.folder("2", 3);
  assert.deepEqual(shown(carousel), [1, "d"], "d is followed to its place in the filtered order");
  await carousel.step(1);
  assert.deepEqual(shown(carousel), [2, "e"]);
  await carousel.step(1);
  assert.deepEqual(shown(carousel), [2, "e"], "there is no item past the filtered end");
  await carousel.step(-2);
  assert.deepEqual(shown(carousel), [0, "b"], "and a is never visited");
});

test("FR-8 a filter that drops the shown file stays near it; one that leaves nothing closes", async () => {
  const { names, carousel } = fakes(["a", "b", "c"]);
  await carousel.folder("1", 3);
  await carousel.open(1);
  names.splice(0, names.length, "a", "c");
  await carousel.folder("2", 2);
  assert.deepEqual(shown(carousel), [1, "c"]);
  names.splice(0, names.length);
  await carousel.folder("3", 0);
  assert.equal(carousel.position, undefined);
});

test("NFR-4 after a filter the five on each side in the filtered order are loaded ahead, not the dropped ones", async () => {
  const all = "abcdefghijklmnop".split("");
  const { names, carousel, preloaded } = fakes([...all]);
  await carousel.folder("1", all.length);
  await carousel.open(0);
  assert.deepEqual(preloaded, ["a", "b", "c", "d", "e", "f"], "five ahead of the shown one");
  preloaded.length = 0;
  // Only a and the last five remain: k..p.
  names.splice(0, names.length, "a", "k", "l", "m", "n", "o", "p");
  await carousel.folder("2", names.length);
  assert.deepEqual(preloaded, ["k", "l", "m", "n", "o"], "the new neighbours, nearest first");
  assert.ok(!preloaded.some((id) => "bcdef".includes(id)), "the dropped ones aren't fetched");
  await carousel.step(1);
  assert.deepEqual(carousel.media, { url: "u:k" }, "so the step shows at once");
});

test("NFR-4 the carousel tells what is in range, so the rest of the preloading stops", async () => {
  const told: string[][] = [];
  const names = "abcdefghijklmn".split("");
  const base = fakes(names);
  void base;
  const sidecar = fakeSidecar({
    "bloom.items": (params) => {
      const { from, count } = params as { from: number; count: number };
      return {
        items: names.slice(from, from + count).map((id) => ({
          id,
          section: "",
          name: id,
          kind: id === "c" ? "video" : "image",
          size: 1,
          mtime: 0,
        })),
      };
    },
    "bloom.media": (params) => ({ url: `u:${(params as { id: string }).id}` }),
    "bloom.position": () => ({ index: 0 }),
  });
  const carousel = new Carousel(
    sidecar,
    { load: async () => ({ cancel: async () => {} }) },
    () => {},
    () => {},
    undefined,
    (ids) => told.push(ids),
  );
  await carousel.folder("1", names.length);
  await carousel.open(6);
  const last = told.at(-1) ?? [];
  assert.deepEqual(
    last.slice(0, 3),
    ["g", "h", "f"],
    "nearest first, the next before the previous",
  );
  assert.equal(last.length, 10, "five each side and the shown one, less the video c");
  await carousel.open(0);
  assert.ok(!(told.at(-1) ?? []).includes("c"), "a video is never preloaded as a picture");
});

test("FR-8 stepping past the filtered end stays on the last item, so autoplay can't wrap", async () => {
  const { carousel } = fakes(["a", "b"]);
  await carousel.folder("1", 2);
  await carousel.open(1);
  await carousel.step(1);
  assert.deepEqual(shown(carousel), [1, "b"]);
});

test("FR-8 an arrow pressed while the folder is updating steps from the shown item", async () => {
  const { names, carousel } = fakes(["b", "c", "d"]);
  await carousel.folder("1", 3);
  await carousel.open(0);
  names.unshift("a");
  // The key arrives while the shown file's new position is still being looked up.
  const updating = carousel.folder("1", 4);
  const stepping = carousel.step(1);
  await Promise.all([updating, stepping]);
  assert.deepEqual(shown(carousel), [2, "c"]);
  assert.deepEqual(carousel.media, { url: "u:c" });
});

test("FR-8 a filmstrip pick made while the folder is updating stays", async () => {
  const { names, carousel } = fakes(["b", "c", "d"]);
  await carousel.folder("1", 3);
  await carousel.open(0);
  names.push("e");
  const updating = carousel.folder("1", 4);
  const picking = carousel.open(2);
  await Promise.all([updating, picking]);
  assert.deepEqual(shown(carousel), [2, "d"]);
});
