// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Bloom contributors

import assert from "node:assert/strict";
import { test } from "node:test";
import type { FfmpegProgress } from "@srctool/bloom-protocol";
import type { EventHost } from "./events.js";
import { cardFor, FfmpegGet, percent } from "./ffmpegget.js";
import { fakeSidecar } from "./sidecar.js";

function progress(over: Partial<FfmpegProgress>): FfmpegProgress {
  return { jobId: "j1", done: 0, total: 0, state: "running", ...over };
}

test("FR-17 download progress is a whole percent, or nothing while the size is unknown", () => {
  assert.equal(percent(50, 200), 25);
  assert.equal(percent(199, 200), 99);
  assert.equal(percent(5, 0), undefined);
  assert.equal(percent(300, 200), 100);
});

test("FR-17 the card says what the download is doing", () => {
  assert.deepEqual(cardFor(progress({ done: 50, total: 200 })), {
    kind: "running",
    text: "Downloading FFmpeg… 25 %",
    fraction: 0.25,
  });
  const unknown = cardFor(progress({ done: 3 * 1024 * 1024 }));
  assert.ok(unknown.kind === "running" && unknown.text.includes("3 MB"));
  assert.equal(cardFor(progress({ state: "verifying" })).kind, "running");
  assert.equal(cardFor(progress({ state: "unpacking" })).kind, "running");
  assert.deepEqual(cardFor(progress({ state: "done" })), { kind: "done" });
  assert.deepEqual(
    cardFor(
      progress({
        state: "failed",
        error: { code: "bloom-ffmpeg-failed", message: "The checksum didn't match." },
      }),
    ),
    { kind: "failed", message: "The checksum didn't match." },
  );
});

function events() {
  const handlers: Array<(params: unknown) => void> = [];
  const host: EventHost & { requests: string[] } = {
    requests: [],
    request: async (method) => {
      host.requests.push(method);
      return null;
    },
    onNotification: (_method, handler) => {
      handlers.push(handler);
    },
  };
  const send = (payload: FfmpegProgress) => {
    for (const handler of handlers) {
      handler({ topic: "srctool.bloom.ffmpeg.progress", payload });
    }
  };
  return { host, send };
}

test("FR-17 a file that needs FFmpeg offers it when there is none and a build to get", async () => {
  const { host } = events();
  const get = new FfmpegGet(
    fakeSidecar({ "bloom.ffmpeg.status": () => ({ found: false, hardware: [], canGet: true }) }),
    host,
    () => {},
  );
  await get.need();
  assert.deepEqual(get.card, { kind: "offer" });
});

test("FR-17 with no pinned build for this computer the card says so instead of offering", async () => {
  const { host } = events();
  const get = new FfmpegGet(
    fakeSidecar({ "bloom.ffmpeg.status": () => ({ found: false, hardware: [], canGet: false }) }),
    host,
    () => {},
  );
  await get.need();
  assert.deepEqual(get.card, { kind: "unavailable" });
});

test("FR-17 Get follows its own job's progress, ignores another's, and retries the file when done", async () => {
  const { host, send } = events();
  let ready = 0;
  let changes = 0;
  const get = new FfmpegGet(
    fakeSidecar({ "bloom.ffmpeg.get": () => ({ jobId: "j1" }) }),
    host,
    () => {
      changes++;
    },
  );
  get.onReady = () => {
    ready++;
  };
  await get.get();
  assert.ok(host.requests.includes("events.subscribe"));
  send(progress({ jobId: "other", done: 1, total: 2 }));
  assert.notEqual(get.card.kind === "running" && get.card.fraction, 0.5);
  send(progress({ done: 100, total: 200 }));
  assert.equal(get.card.kind === "running" && get.card.fraction, 0.5);
  assert.equal(ready, 0);
  send(progress({ state: "done", done: 200, total: 200 }));
  assert.deepEqual(get.card, { kind: "done" });
  assert.equal(ready, 1);
  assert.ok(changes >= 3);
});

test("FR-17 a failed download shows why, and Retry starts it again", async () => {
  const { host, send } = events();
  let jobs = 0;
  const get = new FfmpegGet(
    fakeSidecar({ "bloom.ffmpeg.get": () => ({ jobId: `j${++jobs}` }) }),
    host,
    () => {},
  );
  await get.get();
  send(
    progress({
      state: "failed",
      error: { code: "bloom-ffmpeg-failed", message: "The checksum didn't match." },
    }),
  );
  assert.deepEqual(get.card, { kind: "failed", message: "The checksum didn't match." });
  await get.get();
  assert.equal(jobs, 2);
  assert.equal(get.card.kind, "running");
});

test("FR-17 a Get the sidecar refuses fails the card with its message", async () => {
  const { host } = events();
  const get = new FfmpegGet(
    fakeSidecar({
      "bloom.ffmpeg.get": () => {
        throw new Error("No FFmpeg build is pinned for this computer.");
      },
    }),
    host,
    () => {},
  );
  await get.get();
  assert.deepEqual(get.card, {
    kind: "failed",
    message: "No FFmpeg build is pinned for this computer.",
  });
});
