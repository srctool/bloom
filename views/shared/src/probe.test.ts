// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Bloom contributors

import assert from "node:assert/strict";
import { test } from "node:test";

import { probeSidecar } from "./probe.js";
import { fakeSidecar } from "./sidecar.js";

const rejecting = (code: number) => ({
  call: async () => {
    throw Object.assign(new Error("nope"), { code });
  },
});

test("a result, or the sidecar's own 'not available', means it was reached", async () => {
  assert.equal(await probeSidecar(fakeSidecar({ "bloom.open": () => ({}) })), true);
  assert.equal(await probeSidecar(rejecting(-32004)), true);
});

test("any other failure means it wasn't reached", async () => {
  assert.equal(await probeSidecar(rejecting(-32002)), false);
  assert.equal(await probeSidecar(rejecting(-32601)), false);
  assert.equal(await probeSidecar(fakeSidecar({})), false);
});
