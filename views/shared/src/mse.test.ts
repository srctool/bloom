// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Bloom contributors

import assert from "node:assert/strict";
import { test } from "node:test";
import { type BufferLike, MseController, type RangesLike, seekDecision } from "./mse.js";

/** A chunk is `[from, to]` seconds: the fake buffer takes them as the range it holds. */
const chunk = (from: number, to: number, size = 1) =>
  Uint8Array.from([from, to, ...new Array(Math.max(size - 2, 0)).fill(0)]);

class FakeBuffer implements BufferLike {
  updating = false;
  timestampOffset = 0;
  ranges: Array<[number, number]> = [];
  log: string[] = [];
  /** Appends that throw a quota error before one is accepted. */
  quota = 0;
  #listeners: Record<string, Array<() => void>> = {};

  get buffered(): RangesLike {
    const ranges = this.ranges;
    return {
      length: ranges.length,
      start: (i) => ranges[i]?.[0] ?? 0,
      end: (i) => ranges[i]?.[1] ?? 0,
    };
  }

  appendBuffer(data: Uint8Array): void {
    assert.equal(this.updating, false, "appended while updating");
    if (this.quota > 0) {
      this.quota--;
      const error = new Error("full");
      error.name = "QuotaExceededError";
      throw error;
    }
    this.log.push(`append ${data[0]}-${data[1]}`);
    this.updating = true;
    this.#pending = () => this.ranges.push([data[0] ?? 0, data[1] ?? 0]);
  }

  remove(start: number, end: number): void {
    assert.equal(this.updating, false, "removed while updating");
    this.log.push(`remove ${start}-${end > 1e9 ? "all" : end}`);
    this.updating = true;
    this.#pending = () => {
      this.ranges = this.ranges
        .map(([a, b]): [number, number] => [Math.max(a, end), b])
        .filter(([a, b]) => b > a && b > start);
    };
  }

  abort(): void {
    this.log.push("abort");
    this.updating = false;
    this.#pending = undefined;
  }

  addEventListener(type: string, listener: () => void): void {
    this.#listeners[type] = [...(this.#listeners[type] ?? []), listener];
  }

  #pending: (() => void) | undefined;

  /** The webview finishes the operation it was given. */
  finish(): void {
    assert.ok(this.updating, "nothing to finish");
    this.#pending?.();
    this.updating = false;
    for (const each of this.#listeners.updateend ?? []) each();
  }

  fail(): void {
    for (const each of this.#listeners.error ?? []) each();
  }
}

function setup(over: { now?: () => number; maxQueued?: number } = {}) {
  const buffer = new FakeBuffer();
  const source = {
    readyState: "open" as "open" | "ended" | "closed",
    ended: 0,
    endOfStream() {
      this.ended++;
      this.readyState = "ended";
    },
  };
  const failures: string[] = [];
  const controller = new MseController(source, buffer, {
    now: over.now ?? (() => 0),
    failed: (reason) => {
      failures.push(reason);
    },
    ...(over.maxQueued === undefined ? {} : { maxQueued: over.maxQueued }),
  });
  return { buffer, source, controller, failures };
}

test("FR-9 chunks are appended in the order they came, one at a time", () => {
  const { buffer, controller } = setup();
  controller.append(chunk(0, 2));
  controller.append(chunk(2, 4));
  controller.append(chunk(4, 6));
  // The second and third wait for the first to finish.
  assert.deepEqual(buffer.log, ["append 0-2"]);
  buffer.finish();
  assert.deepEqual(buffer.log, ["append 0-2", "append 2-4"]);
  buffer.finish();
  buffer.finish();
  assert.deepEqual(buffer.log, ["append 0-2", "append 2-4", "append 4-6"]);
});

test("FR-9 back-pressure: the stream is made to wait while the queue is full", async () => {
  const { buffer, controller } = setup({ maxQueued: 10 });
  controller.append(chunk(0, 1, 6));
  controller.append(chunk(1, 2, 6));
  controller.append(chunk(2, 3, 6));
  // One is with the buffer, two (12 bytes) are waiting: over the limit.
  assert.equal(controller.queued, 12);
  let resumed = false;
  const waited = controller.ready().then(() => {
    resumed = true;
  });
  await Promise.resolve();
  assert.equal(resumed, false);
  buffer.finish();
  await waited;
  assert.equal(resumed, true);
  assert.equal(controller.queued, 6);
});

test("FR-9 back-pressure: a stream far ahead of the playhead waits until the playhead comes closer", async () => {
  let now = 0;
  const { buffer, controller } = setup({ now: () => now });
  controller.append(chunk(0, 100));
  buffer.finish();
  let resumed = false;
  const waited = controller.ready().then(() => {
    resumed = true;
  });
  await Promise.resolve();
  assert.equal(resumed, false);
  now = 20;
  controller.tick();
  await waited;
  assert.equal(resumed, true);
});

test("FR-9 what was played more than 30 seconds ago is removed", () => {
  let now = 0;
  const { buffer, controller } = setup({ now: () => now });
  controller.append(chunk(0, 60));
  buffer.finish();
  now = 50;
  controller.tick();
  assert.deepEqual(buffer.log, ["append 0-60", "remove 0-20"]);
  buffer.finish();
  assert.deepEqual(buffer.ranges, [[20, 60]]);
});

test("FR-9 a trim goes before the next append, never during one", () => {
  let now = 0;
  const { buffer, controller } = setup({ now: () => now });
  controller.append(chunk(0, 60));
  buffer.finish();
  controller.append(chunk(60, 70));
  now = 50;
  // The append is under way: the trim waits for it.
  controller.tick();
  assert.deepEqual(buffer.log, ["append 0-60", "append 60-70"]);
  buffer.finish();
  assert.deepEqual(buffer.log, ["append 0-60", "append 60-70", "remove 0-20"]);
});

test("FR-16 a seek into what is buffered is left to the element", () => {
  const { buffer, controller } = setup();
  controller.append(chunk(10, 40));
  buffer.finish();
  assert.equal(controller.seek(25), "buffered");
});

test("FR-16 a seek just past the end of a running stream waits for it", () => {
  const { buffer, controller } = setup();
  controller.append(chunk(0, 10));
  buffer.finish();
  assert.equal(controller.seek(12), "wait");
});

test("FR-16 a seek far ahead, or behind what is buffered, asks for a new stream", () => {
  const { buffer, controller } = setup();
  controller.append(chunk(30, 40));
  buffer.finish();
  assert.equal(controller.seek(300), "restart");
  assert.equal(controller.seek(5), "restart");
});

test("FR-16 after the stream ended, a seek past its end isn't waited for", () => {
  const { buffer, controller } = setup();
  controller.append(chunk(0, 10));
  controller.end();
  buffer.finish();
  assert.equal(controller.seek(12), "restart");
});

test("seekDecision on no ranges restarts", () => {
  const none: RangesLike = { length: 0, start: () => 0, end: () => 0 };
  assert.equal(seekDecision(0, none, true), "restart");
});

test("FR-16 a restart drops the queue and the buffer and moves time stamps to the new start", async () => {
  const { buffer, controller } = setup();
  controller.append(chunk(0, 10));
  controller.append(chunk(10, 20));
  controller.append(chunk(20, 30));
  // The first is being appended when the viewer seeks.
  const restarted = controller.restart(120);
  assert.deepEqual(buffer.log, ["append 0-10", "abort", "remove 0-all"]);
  buffer.finish();
  await restarted;
  assert.equal(buffer.timestampOffset, 120);
  assert.deepEqual(buffer.ranges, []);
  assert.equal(controller.queued, 0);
  // Data of the new stream goes in after it.
  controller.append(chunk(120, 130));
  assert.equal(buffer.log.at(-1), "append 120-130");
});

test("FR-16 a restart lets a stream waiting for room go on", async () => {
  const { controller } = setup({ maxQueued: 4 });
  controller.append(chunk(0, 1, 4));
  controller.append(chunk(1, 2, 4));
  const waited = controller.ready();
  controller.restart(5);
  await waited;
});

test("FR-9 the source ends once the last chunk is in, not before", () => {
  const { buffer, source, controller } = setup();
  controller.append(chunk(0, 5));
  controller.append(chunk(5, 9));
  controller.end();
  assert.equal(source.ended, 0);
  buffer.finish();
  assert.equal(source.ended, 0);
  buffer.finish();
  assert.equal(source.ended, 1);
  assert.equal(controller.streaming, false);
});

test("FR-9 a stream that ends with nothing queued ends the source at once", () => {
  const { source, controller } = setup();
  controller.end();
  assert.equal(source.ended, 1);
});

test("FR-9 a full buffer is made room in by dropping what was played, then the chunk goes in", () => {
  let now = 40;
  const { buffer, controller, failures } = setup({ now: () => now });
  buffer.ranges = [[0, 40]];
  buffer.quota = 1;
  controller.append(chunk(40, 50));
  assert.deepEqual(buffer.log, ["remove 0-39"]);
  buffer.finish();
  assert.deepEqual(buffer.log, ["remove 0-39", "append 40-50"]);
  assert.deepEqual(failures, []);
  now = 41;
});

test("FR-9 a full buffer with nothing played to drop fails, and says so once", () => {
  const { buffer, controller, failures } = setup();
  buffer.quota = 1;
  controller.append(chunk(0, 10));
  assert.equal(failures.length, 1);
  assert.match(failures[0] ?? "", /doesn't fit/);
  assert.equal(controller.failed, true);
  controller.append(chunk(10, 20));
  assert.equal(failures.length, 1);
});

test("FR-9 a second quota error right after making room fails", () => {
  const { buffer, controller, failures } = setup({ now: () => 40 });
  buffer.ranges = [[0, 40]];
  buffer.quota = 2;
  controller.append(chunk(40, 50));
  buffer.finish();
  assert.equal(failures.length, 1);
});

test("FR-9 an error from the buffer fails the controller and frees a waiting stream", async () => {
  const { buffer, controller, failures } = setup({ maxQueued: 2 });
  controller.append(chunk(0, 1, 3));
  controller.append(chunk(1, 2, 3));
  const waited = controller.ready();
  buffer.fail();
  await waited;
  assert.equal(failures.length, 1);
});

test("FR-9 another kind of append error is a failure, not a retry", () => {
  const { buffer, controller, failures } = setup();
  buffer.appendBuffer = () => {
    throw new Error("InvalidStateError");
  };
  controller.append(chunk(0, 1));
  assert.equal(failures.length, 1);
  assert.match(failures[0] ?? "", /refused/);
});
