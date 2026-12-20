// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Bloom contributors

import assert from "node:assert/strict";
import { test } from "node:test";

import { fakeSidecar } from "./sidecar.js";
import { THUMBS_TOPIC, thumbLoader } from "./thumbs.js";

function fakeHost() {
  let listener: ((params: unknown) => void) | undefined;
  return {
    request: async () => null,
    onNotification(_method: string, handler: (params: unknown) => void) {
      listener = handler;
    },
    publish(streamId: string, ids: string[], done: boolean) {
      const thumbs = ids.map((id) =>
        id.startsWith("bad")
          ? { id, error: "bloom-thumb-decode-failed" }
          : { id, webp: `data-${id}` },
      );
      listener?.({ topic: THUMBS_TOPIC, payload: { streamId, thumbs, done } });
    },
  };
}

function recorder() {
  const seen: [string, string | undefined][] = [];
  return { seen, show: (id: string, url: string | undefined) => seen.push([id, url]) };
}

test("FR-4 thumbnails of a request arrive as image URLs, a failed one as none", async () => {
  const host = fakeHost();
  const calls: unknown[] = [];
  const loader = await thumbLoader(
    host,
    fakeSidecar({
      "bloom.thumbs": (params) => {
        calls.push(params);
        return { streamId: "1" };
      },
    }),
  );
  const { seen, show } = recorder();
  await loader.load("7", ["a", "bad"], 3, show);
  host.publish("2", ["other"], false);
  host.publish("1", ["a", "bad"], true);
  host.publish("1", ["late"], false);

  assert.deepEqual(calls, [{ indexId: "7", ids: ["a", "bad"], size: 3 }]);
  assert.deepEqual(seen, [
    ["a", "data:image/webp;base64,data-a"],
    ["bad", undefined],
  ]);
});

test("FR-4 thumbnails that overtake the answer are not lost", async () => {
  const host = fakeHost();
  const loader = await thumbLoader(
    host,
    fakeSidecar({
      "bloom.thumbs": () => {
        host.publish("1", ["a"], true);
        return { streamId: "1" };
      },
    }),
  );
  const { seen, show } = recorder();
  await loader.load("7", ["a"], 3, show);
  assert.deepEqual(
    seen.map(([id]) => id),
    ["a"],
  );
});

test("FR-4 cancelling tells the sidecar and shows nothing more", async () => {
  const host = fakeHost();
  const cancelled: unknown[] = [];
  const loader = await thumbLoader(
    host,
    fakeSidecar({
      "bloom.thumbs": () => ({ streamId: "1" }),
      "bloom.thumbs.cancel": (params) => cancelled.push(params),
    }),
  );
  const { seen, show } = recorder();
  const stream = await loader.load("7", ["a"], 3, show);
  await stream.cancel();
  host.publish("1", ["a"], true);
  assert.deepEqual(cancelled, [{ streamId: "1" }]);
  assert.deepEqual(seen, []);
});
