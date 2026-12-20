// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Bloom contributors

import assert from "node:assert/strict";
import { test } from "node:test";

import type { Item } from "@srctool/bloom-protocol";

import { fakeSidecar } from "./sidecar.js";
import { around, KEEP_URLS, MediaUrls } from "./slides.js";

const item = (id: string, kind: Item["kind"] = "image"): Item => ({
  id,
  section: "",
  name: `${id}.png`,
  kind,
  size: 1,
  mtime: 0,
});

test("FR-8 the carousel's positions are the grid's, the shown one first, none past an end", () => {
  assert.deepEqual(around(5, 100, 2), [5, 6, 4, 7, 3]);
  assert.deepEqual(around(0, 3, 2), [0, 1, 2]);
  assert.deepEqual(around(2, 3, 2), [2, 1, 0]);
  assert.deepEqual(around(0, 0, 2), []);
});

test("NFR-4 the neighbours' addresses are fetched and their images preloaded", async () => {
  const asked: unknown[] = [];
  const preloaded: string[] = [];
  const sidecar = fakeSidecar({
    "bloom.media": (params) => {
      asked.push(params);
      return { url: `u:${(params as { id: string }).id}` };
    },
  });
  const urls = new MediaUrls(
    sidecar,
    (_id, url) => preloaded.push(url),
    () => {},
  );
  await urls.want([item("b"), item("c", "video"), item("a")]);
  assert.deepEqual(asked, [{ id: "b" }, { id: "c" }, { id: "a" }]);
  assert.deepEqual(preloaded, ["u:b", "u:a"], "videos aren't preloaded");
  assert.deepEqual(urls.get("b"), { url: "u:b" });

  await urls.want([item("a"), item("b")]);
  assert.equal(asked.length, 3, "what's held isn't asked for again");
});

test("FR-8 a file the host can't serve is reported, and asked for again when shown", async () => {
  let calls = 0;
  const sidecar = fakeSidecar({
    "bloom.media": () => {
      calls++;
      throw new Error("gone");
    },
  });
  let changes = 0;
  const urls = new MediaUrls(
    sidecar,
    () => {},
    () => changes++,
  );
  await urls.want([item("a")]);
  assert.deepEqual(urls.get("a"), { error: "gone" });
  assert.equal(changes, 1);
  await urls.want([item("a")]);
  assert.equal(calls, 2);
});

test("NFR-5 only the latest addresses are kept", async () => {
  const sidecar = fakeSidecar({ "bloom.media": () => ({ url: "u" }) });
  const urls = new MediaUrls(
    sidecar,
    () => {},
    () => {},
  );
  for (let i = 0; i <= KEEP_URLS; i++) await urls.want([item(String(i))]);
  assert.equal(urls.get("0"), undefined);
  assert.deepEqual(urls.get("1"), { url: "u" });
});

test("NFR-4 stepping on leaves the files no longer wanted unfetched", async () => {
  const asked: string[] = [];
  const sidecar = fakeSidecar({
    "bloom.media": (params) => {
      asked.push((params as { id: string }).id);
      return { url: "u" };
    },
  });
  const urls = new MediaUrls(
    sidecar,
    () => {},
    () => {},
  );
  const first = urls.want([item("a"), item("b"), item("c")]);
  const second = urls.want([item("x")]);
  await Promise.all([first, second]);
  assert.deepEqual(asked, ["a", "x"]);
});
