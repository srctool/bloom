// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Bloom contributors

import assert from "node:assert/strict";
import { test } from "node:test";

import { type FolderState, followFolder, PROGRESS_TOPIC } from "./folder.js";
import { fakeSidecar } from "./sidecar.js";

function fakeHost() {
  let listener: ((params: unknown) => void) | undefined;
  const subscribed: unknown[] = [];
  return {
    subscribed,
    request: async (method: string, params?: unknown) => {
      subscribed.push([method, params]);
      return null;
    },
    onNotification(method: string, handler: (params: unknown) => void) {
      assert.equal(method, "events.event");
      listener = handler;
    },
    publish: (topic: string, payload: unknown) => listener?.({ topic, payload }),
  };
}

const opened = (total: number) => ({
  indexId: "1",
  sections: total ? [{ path: "", count: total }] : [],
  total,
});

const settle = () => new Promise((resolve) => setImmediate(resolve));

test("FR-1 the count follows the walk and ends with the folders", async () => {
  const host = fakeHost();
  let total = 0;
  const states: FolderState[] = [];
  const sidecar = fakeSidecar({ "bloom.open": () => opened(total) });
  await followFolder(host, sidecar, (state) => states.push(state));
  assert.deepEqual(host.subscribed, [["events.subscribe", { topic: PROGRESS_TOPIC }]]);

  total = 2;
  host.publish(PROGRESS_TOPIC, { indexId: "1", found: 2, done: false });
  await settle();
  host.publish(PROGRESS_TOPIC, { indexId: "other", found: 9, done: false });
  host.publish("srctool.bloom.something", { indexId: "1", found: 9, done: false });
  total = 3;
  host.publish(PROGRESS_TOPIC, { indexId: "1", found: 3, done: true });
  await settle();

  assert.deepEqual(
    states.map((s) => (s.kind === "failed" ? s.message : [s.kind, s.total, s.sections.length])),
    [
      ["walking", 0, 0],
      ["walking", 2, 1],
      ["ready", 3, 1],
    ],
  );
});

test("FR-1 progress that arrives before the answer is not lost", async () => {
  const host = fakeHost();
  let total = 0;
  const states: FolderState[] = [];
  const sidecar = fakeSidecar({
    "bloom.open": () => {
      const answer = opened(total);
      if (total === 0) {
        total = 5;
        host.publish(PROGRESS_TOPIC, { indexId: "1", found: 5, done: true });
      }
      return answer;
    },
  });
  await followFolder(host, sidecar, (state) => states.push(state));
  await settle();
  assert.deepEqual(states.at(-1), {
    kind: "ready",
    indexId: "1",
    sections: [{ path: "", count: 5 }],
    total: 5,
  });
});

test("FR-1 a sidecar that can't open the folder is reported", async () => {
  const states: FolderState[] = [];
  await followFolder(fakeHost(), fakeSidecar({}), (state) => states.push(state));
  assert.equal(states.at(-1)?.kind, "failed");
});
