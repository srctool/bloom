// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Bloom contributors

import assert from "node:assert/strict";
import { test } from "node:test";
import { pull, type ReadResult, type Sink } from "./streampull.js";

const b64 = (...bytes: number[]) => Buffer.from(bytes).toString("base64");

function sink() {
  const got: number[][] = [];
  const state = { ended: 0, gate: Promise.resolve() as Promise<void> };
  const value: Sink = {
    append: (data) => got.push([...data]),
    end: () => {
      state.ended++;
    },
    ready: () => state.gate,
  };
  return { got, state, value };
}

test("FR-16 the puller hands chunks over in order and ends the sink when the stream is done", async () => {
  const replies: ReadResult[] = [
    { data: b64(1, 2), done: false },
    { data: "", done: false },
    { data: b64(3), done: false },
    { data: "", done: true },
  ];
  const { got, state, value } = sink();
  const finished = await pull(
    async () => replies.shift() as ReadResult,
    "s1",
    value,
    () => true,
  );
  assert.equal(finished, true);
  assert.deepEqual(got, [[1, 2], [3]]);
  assert.equal(state.ended, 1);
});

test("FR-16 the puller reads only when the buffer has room", async () => {
  let release = () => {};
  const { state, value } = sink();
  state.gate = new Promise<void>((resolve) => {
    release = resolve;
  });
  let reads = 0;
  const done = pull(
    async () => {
      reads++;
      return { data: "", done: true };
    },
    "s1",
    value,
    () => true,
  );
  await new Promise((resolve) => setTimeout(resolve, 5));
  assert.equal(reads, 0);
  release();
  await done;
  assert.equal(reads, 1);
});

test("FR-16 a stream a seek made stale is dropped, its data and its end", async () => {
  let wanted = true;
  const { got, state, value } = sink();
  const finished = await pull(
    async () => {
      wanted = false;
      return { data: b64(9), done: true };
    },
    "old",
    value,
    () => wanted,
  );
  assert.equal(finished, false);
  assert.deepEqual(got, []);
  assert.equal(state.ended, 0);
});

test("FR-16 a failed read rejects", async () => {
  const { value } = sink();
  await assert.rejects(
    pull(
      async () => {
        throw new Error("gone");
      },
      "s1",
      value,
      () => true,
    ),
    /gone/,
  );
});
