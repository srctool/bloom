// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Bloom contributors

import assert from "node:assert/strict";
import { test } from "node:test";
import type { BufferLike } from "./mse.js";
import { type MediaSourceLike, MsePlayer, type Platform, type VideoLike } from "./mseplayer.js";

const b64 = (...bytes: number[]) => Buffer.from(bytes).toString("base64");
const tick = () => new Promise((resolve) => setTimeout(resolve, 5));

function rig(over: { create?: boolean; supported?: boolean; addThrows?: boolean } = {}) {
  const appended: number[][] = [];
  const buffer: { -readonly [K in keyof BufferLike]: BufferLike[K] } & { finishAll(): void } = {
    updating: false,
    timestampOffset: 0,
    buffered: { length: 0, start: () => 0, end: () => 0 },
    appendBuffer(data) {
      appended.push([...data]);
      this.updating = true;
    },
    remove() {
      this.updating = true;
    },
    abort() {
      this.updating = false;
    },
    addEventListener(type, listener) {
      if (type === "updateend") fire.updateend = listener;
    },
    finishAll() {
      this.updating = false;
      fire.updateend?.();
    },
  };
  const fire: { updateend?: () => void; sourceopen?: () => void; seeking?: () => void } = {};
  const source: MediaSourceLike = {
    readyState: "open",
    duration: 0,
    endOfStream() {},
    addSourceBuffer() {
      if (over.addThrows) throw new Error("NotSupportedError");
      return buffer;
    },
    addEventListener(_type, listener) {
      fire.sourceopen = listener;
    },
  };
  const video: VideoLike & { listeners: Record<string, () => void> } = {
    src: "",
    currentTime: 0,
    listeners: {},
    addEventListener(type, listener) {
      this.listeners[type] = listener;
    },
    removeEventListener(type) {
      delete this.listeners[type];
    },
  };
  const platform: Platform = {
    create: over.create === false ? undefined : () => source,
    supports: () => over.supported !== false,
    url: () => "blob:fake",
    revoke: () => {},
  };
  const reads: Record<string, Array<{ data: string; done: boolean }>> = {
    s1: [
      { data: b64(1), done: false },
      { data: "", done: true },
    ],
    s2: [{ data: b64(2), done: true }],
  };
  const seeks: Array<[string, number]> = [];
  const failures: string[] = [];
  const player = new MsePlayer(
    video,
    {
      playId: "p1",
      streamId: "s1",
      mime: 'video/mp4; codecs="avc1.640028,mp4a.40.2"',
      durationMs: 90000,
    },
    {
      read: async (id) => reads[id]?.shift() ?? { data: "", done: true },
      seek: async (playId, at) => {
        seeks.push([playId, at]);
        return "s2";
      },
    },
    platform,
    (reason) => failures.push(reason),
  );
  return { player, video, fire, buffer, appended, seeks, failures, source };
}

test("FR-16 the player attaches the source, sets the duration and pulls the stream into the buffer", async () => {
  const r = rig();
  r.player.start();
  assert.equal(r.video.src, "blob:fake");
  r.fire.sourceopen?.();
  await tick();
  assert.equal(r.source.duration, 90);
  assert.deepEqual(r.appended, [[1]]);
  assert.deepEqual(r.failures, []);
});

test("FR-16 a webview without Media Source Extensions fails instead of showing a black player", () => {
  const r = rig({ create: false });
  r.player.start();
  assert.equal(r.failures.length, 1);
  assert.equal(r.video.src, "");
});

test("FR-16 a webview that doesn't take the format fails", () => {
  const r = rig({ supported: false });
  r.player.start();
  assert.equal(r.failures.length, 1);
});

test("FR-16 a source buffer that refuses the type fails", () => {
  const r = rig({ addThrows: true });
  r.player.start();
  r.fire.sourceopen?.();
  assert.equal(r.failures.length, 1);
  assert.match(r.failures[0] ?? "", /refused/);
});

test("FR-16 scrubbing outside the buffer sends bloom.play.seek and reads the new stream", async () => {
  const r = rig();
  r.player.start();
  r.fire.sourceopen?.();
  await tick();
  r.buffer.finishAll();
  r.video.currentTime = 600;
  r.video.listeners.seeking?.();
  await tick();
  r.buffer.finishAll();
  await tick();
  assert.deepEqual(r.seeks, [["p1", 600]]);
  assert.equal(r.buffer.timestampOffset, 600);
  assert.deepEqual(r.appended.at(-1), [2]);
});

test("FR-16 resume asks for the picture again from where it is", async () => {
  const r = rig();
  r.player.start();
  r.fire.sourceopen?.();
  await tick();
  r.buffer.finishAll();
  r.video.currentTime = 42;
  r.player.resume();
  await tick();
  assert.deepEqual(r.seeks, [["p1", 42]]);
});

test("FR-16 after stop nothing is read or sought", async () => {
  const r = rig();
  r.player.start();
  r.player.stop();
  r.fire.sourceopen?.();
  await tick();
  assert.deepEqual(r.appended, []);
  assert.equal(r.video.listeners.seeking, undefined);
});
