// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Bloom contributors

import assert from "node:assert/strict";
import { test } from "node:test";

import { FRAMES_AT_ONCE, type Frame, KEEP_FRAMES, VideoFrames } from "./frames.js";

/** Reads that finish only when the test says so. */
function fakes(address: (id: string) => string | undefined = (id) => `blob:${id}`) {
  const pending = new Map<string, { done: (frame: Frame) => void; signal: AbortSignal }>();
  let changes = 0;
  const frames = new VideoFrames(
    async (id) => address(id),
    (url, signal) =>
      new Promise<Frame>((resolve) => {
        pending.set(url.slice(5), { done: resolve, signal });
      }),
    () => changes++,
  );
  const settle = () => new Promise((resolve) => setImmediate(resolve));
  return { frames, pending, changes: () => changes, settle };
}

test("FR-4 a visible video gets its first frame and length", async () => {
  const { frames, pending, settle, changes } = fakes();
  frames.want(["v1"]);
  await settle();
  pending.get("v1")?.done({ url: "data:frame", durationMs: 61_000 });
  await settle();
  assert.deepEqual(frames.get("v1"), { url: "data:frame", durationMs: 61_000 });
  assert.equal(changes(), 1);
});

test("FR-4 only a few videos load at once, the rest wait their turn", async () => {
  const { frames, pending, settle } = fakes();
  frames.want(["a", "b", "c", "d"]);
  await settle();
  assert.equal(frames.running, FRAMES_AT_ONCE);
  assert.deepEqual([...pending.keys()], ["a", "b"]);
  pending.get("a")?.done({ durationMs: 1 });
  await settle();
  assert.deepEqual([...pending.keys()], ["a", "b", "c"], "the next one starts when one ends");
});

test("FR-4 a video that scrolls away stops loading and is not kept", async () => {
  const { frames, pending, settle } = fakes();
  frames.want(["a", "b"]);
  await settle();
  const gone = pending.get("a");
  frames.want(["b", "c"]);
  await settle();
  assert.equal(gone?.signal.aborted, true);
  assert.deepEqual([...pending.keys()], ["a", "b", "c"], "its place went to the next one");
  gone?.done({ url: "data:late" });
  await settle();
  assert.equal(frames.get("a"), undefined);
});

test("FR-4 where the host gives no stream address the tile keeps its placeholder", async () => {
  const { frames, pending, settle } = fakes(() => undefined);
  frames.want(["a"]);
  await settle();
  assert.equal(pending.size, 0, "nothing was loaded");
  assert.deepEqual(frames.get("a"), {});
  frames.want(["a"]);
  await settle();
  assert.equal(pending.size, 0, "and it isn't tried again");
});

test("FR-4 a video the webview can't read is marked and not retried", async () => {
  const frames = new VideoFrames(
    async (id) => id,
    async () => {
      throw new Error("unsupported");
    },
    () => {},
  );
  frames.want(["a"]);
  await new Promise((resolve) => setImmediate(resolve));
  assert.deepEqual(frames.get("a"), {});
});

test("NFR-5 the frames kept are bounded, dropping the oldest", async () => {
  const frames = new VideoFrames(
    async (id) => id,
    async () => ({ durationMs: 1 }),
    () => {},
  );
  for (let at = 0; at < KEEP_FRAMES + 10; at += 2) {
    frames.want([`v${at}`, `v${at + 1}`]);
    await new Promise((resolve) => setImmediate(resolve));
  }
  assert.equal(frames.held, KEEP_FRAMES);
  assert.equal(frames.get("v0"), undefined);
  assert.notEqual(frames.get(`v${KEEP_FRAMES + 9}`), undefined);
});

test("FR-4 a video the webview can't read still gets its length from the probe", async () => {
  const asked: string[] = [];
  const frames = new VideoFrames(
    async (id) => id,
    async () => ({}),
    () => {},
    FRAMES_AT_ONCE,
    async (id) => {
      asked.push(id);
      return 83_000;
    },
  );
  frames.want(["a"]);
  await new Promise((resolve) => setImmediate(resolve));
  assert.deepEqual(frames.get("a"), { durationMs: 83_000 });
  assert.deepEqual(asked, ["a"]);
});

test("FR-4 the probe is not asked when the webview already read the length", async () => {
  const frames = new VideoFrames(
    async (id) => id,
    async () => ({ url: "data:f", durationMs: 5_000 }),
    () => {},
    FRAMES_AT_ONCE,
    async () => {
      throw new Error("not needed");
    },
  );
  frames.want(["a"]);
  await new Promise((resolve) => setImmediate(resolve));
  assert.deepEqual(frames.get("a"), { url: "data:f", durationMs: 5_000 });
});

test("FR-4 no FFmpeg means no length and the tile keeps its badge alone", async () => {
  const frames = new VideoFrames(
    async (id) => id,
    async () => ({}),
    () => {},
    FRAMES_AT_ONCE,
    async () => undefined,
  );
  frames.want(["a"]);
  await new Promise((resolve) => setImmediate(resolve));
  assert.deepEqual(frames.get("a"), {});
});
