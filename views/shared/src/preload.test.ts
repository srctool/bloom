// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Bloom contributors

import assert from "node:assert/strict";
import { test } from "node:test";

import { KEEP_READY, type Loading, PRELOADS_AT_ONCE, Preloader } from "./preload.js";

/** Pictures that finish only when the test says so. */
function fakes() {
  const started: string[] = [];
  const cancelled: string[] = [];
  const finish = new Map<string, () => void>();
  const preloader = new Preloader((id): Loading => {
    started.push(id);
    let done!: () => void;
    const promise = new Promise<void>((resolve) => {
      done = resolve;
    });
    finish.set(id, done);
    return { cancel: () => cancelled.push(id), done: promise };
  });
  const settle = () => new Promise((resolve) => setImmediate(resolve));
  return { preloader, started, cancelled, finish, settle };
}

test("NFR-4 only a few pictures preload at once, the rest wait", () => {
  const { preloader, started } = fakes();
  preloader.keep(["a", "b", "c", "d"]);
  for (const id of ["a", "b", "c", "d"]) preloader.preload(id, `u:${id}`);
  assert.equal(started.length, PRELOADS_AT_ONCE);
  assert.equal(preloader.queued, 4 - PRELOADS_AT_ONCE);
});

test("NFR-4 the nearest to the shown picture go first, whatever order the addresses came in", () => {
  const { preloader, started } = fakes();
  preloader.keep(["n1", "p1", "n2", "p2"]);
  preloader.preload("p2", "u");
  preloader.preload("n2", "u");
  preloader.preload("p1", "u");
  preloader.preload("n1", "u");
  assert.deepEqual(started, ["p2", "n2"], "the first two found start at once");
  assert.equal(preloader.queued, 2);
});

test("FR-8 a jump drops what fell out of range, running and waiting, and keeps what stays", async () => {
  const { preloader, started, cancelled, finish, settle } = fakes();
  preloader.keep(["a", "b", "c", "d"]);
  for (const id of ["a", "b", "c", "d"]) preloader.preload(id, `u:${id}`);
  // The shown picture moved on: only b and e, f are in range now.
  preloader.keep(["e", "b", "f"]);
  assert.deepEqual(cancelled, ["a"], "a was loading and fell out of range");
  assert.equal(preloader.queued, 0, "c and d left the queue");
  preloader.preload("e", "u:e");
  assert.deepEqual(started, ["a", "b", "e"], "e takes a's place");
  finish.get("b")?.();
  await settle();
  assert.equal(preloader.has("b"), true);
});

test("NFR-4 a finished picture frees its place for the next, and isn't loaded twice", async () => {
  const { preloader, started, finish, settle } = fakes();
  preloader.keep(["a", "b", "c"]);
  for (const id of ["a", "b", "c"]) preloader.preload(id, `u:${id}`);
  finish.get("a")?.();
  await settle();
  assert.deepEqual(started, ["a", "b", "c"]);
  preloader.preload("a", "u:a");
  assert.deepEqual(started, ["a", "b", "c"], "a is ready already");
});

test("NFR-4 the pictures kept ready are bounded, the oldest let go", async () => {
  const { preloader, cancelled, finish, settle } = fakes();
  const ids = Array.from({ length: KEEP_READY + 3 }, (_, i) => `i${i}`);
  preloader.keep(ids);
  for (const id of ids) {
    preloader.preload(id, `u:${id}`);
    finish.get(id)?.();
    await settle();
  }
  assert.deepEqual(cancelled, ["i0", "i1", "i2"]);
  assert.equal(preloader.has("i0"), false);
  assert.equal(preloader.has(`i${KEEP_READY + 2}`), true);
});
