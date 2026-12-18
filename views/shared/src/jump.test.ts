// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Bloom contributors

import assert from "node:assert/strict";
import { test } from "node:test";

import { folderName, JUMP_TOPIC, jumpTarget, onJump, sendJump } from "./jump.js";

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

const sections = [
  { path: "", count: 3 },
  { path: "a", count: 5 },
  { path: "a/b", count: 1 },
];

test("FR-6 choosing a folder publishes bloom.jump under the sprout's id", async () => {
  const host = fakeHost();
  await sendJump(host, "a/b");
  assert.equal(JUMP_TOPIC, "srctool.bloom.jump");
  assert.deepEqual(host.requests, [
    ["events.publish", { topic: JUMP_TOPIC, payload: { section: "a/b" } }],
  ]);
});

test("FR-6 the grid hears jumps, the top folder included, and ignores other payloads", async () => {
  const host = fakeHost();
  const heard: (string | undefined)[] = [];
  await onJump(host, (section) => heard.push(section));
  assert.deepEqual(host.requests, [["events.subscribe", { topic: JUMP_TOPIC }]]);
  // `null` is the choice of everything.
  for (const payload of [
    { section: "a" },
    { section: "" },
    null,
    {},
    { section: 3 },
    { section: null },
  ]) {
    host.publish(JUMP_TOPIC, payload);
  }
  assert.deepEqual(heard, ["a", "", undefined]);
});

test("FR-6 a jump goes to the section's header", () => {
  const target = jumpTarget(sections, 2, new Set(), "a/b");
  // header, 2 tile rows; header, 3 tile rows; then a/b's header.
  assert.equal(target?.row, 7);
  assert.equal(target?.collapsed.size, 0);
});

test("FR-6 jumping to a collapsed section expands it and leaves the others", () => {
  const collapsed = new Set(["", "a"]);
  const target = jumpTarget(sections, 2, collapsed, "a");
  assert.equal(target?.row, 1);
  assert.deepEqual([...(target?.collapsed ?? [])], [""]);
  assert.deepEqual([...collapsed], ["", "a"], "the given set is not changed");
});

test("FR-6 a folder that isn't there is no jump", () => {
  assert.equal(jumpTarget(sections, 2, new Set(), "gone"), undefined);
});

test("FR-6 the project's own folder has a name", () => {
  assert.equal(folderName(""), "Top folder");
  assert.equal(folderName("a/b"), "a/b");
});
