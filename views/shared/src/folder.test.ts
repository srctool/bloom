// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Bloom contributors

import assert from "node:assert/strict";
import { test } from "node:test";

import { CHANGED_TOPIC, type FolderState, followFolder, PROGRESS_TOPIC } from "./folder.js";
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
  assert.deepEqual(host.subscribed, [
    ["events.subscribe", { topic: PROGRESS_TOPIC }],
    ["events.subscribe", { topic: CHANGED_TOPIC }],
  ]);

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

test("FR-7 a filter opens its own index and what was meant for the old one is dropped", async () => {
  const host = fakeHost();
  const asked: unknown[] = [];
  const states: FolderState[] = [];
  const sidecar = fakeSidecar({
    "bloom.open": (params) => {
      asked.push(params);
      const { filter } = params as { filter: string };
      const total = filter === "videos" ? 1 : 3;
      return { indexId: filter === "videos" ? "1.1" : "1", sections: [], total };
    },
  });
  const following = await followFolder(host, sidecar, (state) => states.push(state));
  await following.query({ filter: "videos", nameFilter: "a" });
  assert.deepEqual(asked.at(-1), { root: "", filter: "videos", nameFilter: "a" });
  assert.deepEqual(states.at(-1), { kind: "walking", indexId: "1.1", sections: [], total: 1 });

  const shown = states.length;
  host.publish(PROGRESS_TOPIC, { indexId: "1", found: 3, done: true });
  await settle();
  assert.equal(states.length, shown);
  host.publish(PROGRESS_TOPIC, { indexId: "1.1", found: 1, done: true });
  await settle();
  assert.equal(states.at(-1)?.kind, "ready");
  assert.deepEqual(host.subscribed.length, 2, "the same two subscriptions for every filter");
});

test("FR-7 an answer for a filter that has been replaced is not shown", async () => {
  const states: FolderState[] = [];
  const answers: ((value: unknown) => void)[] = [];
  let calls = 0;
  const sidecar = fakeSidecar({
    "bloom.open": () => {
      calls++;
      if (calls === 1) return { indexId: "1", sections: [], total: 3 };
      return new Promise((resolve) => answers.push(resolve));
    },
  });
  const following = await followFolder(fakeHost(), sidecar, (state) => states.push(state));
  const first = following.query({ filter: "all", nameFilter: "a" });
  const second = following.query({ filter: "all", nameFilter: "ab" });
  await settle();
  answers[1]?.({ indexId: "1.2", sections: [], total: 1 });
  await second;
  answers[0]?.({ indexId: "1.1", sections: [], total: 2 });
  await first;
  const last = states.at(-1);
  assert.equal(last?.kind === "failed" ? "" : last?.indexId, "1.2");
});

test("FR-11 a change to this index reads the folders again, even at the same count", async () => {
  const host = fakeHost();
  const seen: unknown[] = [];
  const sidecar = fakeSidecar({ "bloom.open": () => opened(2) });
  await followFolder(host, sidecar, (state, change) => {
    seen.push([state.kind, change?.renamed.length]);
  });
  host.publish(PROGRESS_TOPIC, { indexId: "1", found: 2, done: true });
  await settle();
  const change = { indexId: "1", added: [], removed: [], renamed: [{ id: "a", name: "z.png" }] };
  host.publish(CHANGED_TOPIC, { ...change, indexId: "other" });
  host.publish(CHANGED_TOPIC, change);
  await settle();
  assert.deepEqual(seen, [
    ["walking", undefined],
    ["ready", undefined],
    ["ready", 1],
  ]);
});
