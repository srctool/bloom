// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Bloom contributors

import assert from "node:assert/strict";
import { test } from "node:test";

import { emptyMessage, FILTER_TOPIC, onFilter, SHOWS, sendFilter } from "./filter.js";

function fakeHost() {
  let listener: ((params: unknown) => void) | undefined;
  const requests: unknown[] = [];
  return {
    requests,
    request: async (method: string, params?: unknown) => {
      requests.push([method, params]);
      return null;
    },
    onNotification(_method: string, handler: (params: unknown) => void) {
      listener = handler;
    },
    publish: (topic: string, payload: unknown) => listener?.({ topic, payload }),
  };
}

test("FR-7 the grid's filter is published as bloom.filter under the sprout's id", async () => {
  const host = fakeHost();
  await sendFilter(host, { filter: "videos", nameFilter: "a" });
  assert.equal(FILTER_TOPIC, "srctool.bloom.filter");
  assert.deepEqual(host.requests, [
    ["events.publish", { topic: FILTER_TOPIC, payload: { filter: "videos", nameFilter: "a" } }],
  ]);
});

test("FR-7 the folders list hears filters and ignores other payloads", async () => {
  const host = fakeHost();
  const heard: unknown[] = [];
  await onFilter(host, (query) => heard.push(query));
  for (const payload of [
    { filter: "images", nameFilter: "" },
    { filter: "gifs", nameFilter: "" },
    { filter: "all" },
    null,
  ]) {
    host.publish(FILTER_TOPIC, payload);
  }
  assert.deepEqual(heard, [{ filter: "images", nameFilter: "" }]);
});

test("FR-7 an empty result says whether a filter is why", () => {
  const nothing = "No images, videos or audio in this folder.";
  assert.equal(emptyMessage({ filter: "all", nameFilter: "" }), nothing);
  assert.equal(emptyMessage({ filter: "videos", nameFilter: "" }), "Nothing matches the filter.");
  assert.equal(emptyMessage({ filter: "all", nameFilter: "x" }), "Nothing matches the filter.");
});

test("FR-18 the folders list and the layouts hear the Audio filter", async () => {
  const host = fakeHost();
  const heard: unknown[] = [];
  await onFilter(host, (query) => heard.push(query));
  host.publish(FILTER_TOPIC, { filter: "audio", nameFilter: "x" });
  assert.deepEqual(heard, [{ filter: "audio", nameFilter: "x" }]);
  assert.equal(emptyMessage({ filter: "audio", nameFilter: "" }), "Nothing matches the filter.");
});

test("FR-8 the carousel offers the grid's choices, one list for both", () => {
  assert.deepEqual(
    SHOWS.map(([value]) => value),
    ["all", "images", "videos", "audio"],
  );
  assert.deepEqual(
    SHOWS.map(([, label]) => label),
    ["All", "Images", "Videos", "Audio"],
  );
});
