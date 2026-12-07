// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Bloom contributors

import assert from "node:assert/strict";
import { test } from "node:test";

import { commandSidecar, fakeSidecar } from "./sidecar.js";

test("a call runs the command of the same name with the params as args", async () => {
  const sent: unknown[] = [];
  const sidecar = commandSidecar({
    request: async (method: string, params?: unknown) => {
      sent.push([method, params]);
      return { total: 3 };
    },
  });
  assert.deepEqual(await sidecar.call("bloom.open", { root: "." }), { total: 3 });
  await sidecar.call("bloom.ffmpeg.status");
  assert.deepEqual(sent, [
    ["commands.execute", { id: "bloom.open", args: { root: "." } }],
    ["commands.execute", { id: "bloom.ffmpeg.status" }],
  ]);
});

test("the host's error reaches the caller", async () => {
  const sidecar = commandSidecar({
    request: async () => {
      throw new Error("No command bloom.open.");
    },
  });
  await assert.rejects(sidecar.call("bloom.open"), /No command/);
});

test("the fake answers from its handlers and rejects the rest", async () => {
  const sidecar = fakeSidecar({ "bloom.position": () => ({ index: 4 }) });
  assert.deepEqual(await sidecar.call("bloom.position", { id: "a" }), { index: 4 });
  await assert.rejects(sidecar.call("bloom.items"), /bloom.items/);
});
