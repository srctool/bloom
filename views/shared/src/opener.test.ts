// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Bloom contributors

import assert from "node:assert/strict";
import { test } from "node:test";

import { locate, openWith, parseFileUri, reveal } from "./opener.js";

function fakeHost(answers: Record<string, unknown> = {}) {
  const calls: [string, unknown][] = [];
  return {
    calls,
    request: async (method: string, params?: unknown) => {
      calls.push([method, params]);
      if (method === "projects.active") return { project: { id: "p1" } };
      const answer = answers[method];
      if (answer instanceof Error) throw answer;
      return answer ?? null;
    },
  };
}

const file = { section: "trips/rome", name: "a b.png" };

test("FR-12 Reveal goes through the host with the file's address", async () => {
  const host = fakeHost();
  await reveal(host, file);
  assert.deepEqual(host.calls.at(-1), [
    "fs.reveal",
    { uri: "croft://local/p1/trips/rome/a b.png" },
  ]);
});

test("FR-12 Open With asks the host's picker", async () => {
  const host = fakeHost();
  await openWith(host, file);
  assert.deepEqual(host.calls.at(-1), [
    "openers.open",
    { uri: "croft://local/p1/trips/rome/a b.png", target: "ask" },
  ]);
});

test("FR-12 a refused Reveal or Open With is told to the user, not thrown", async () => {
  const host = fakeHost({ "fs.reveal": new Error("denied"), "openers.open": new Error("none") });
  await reveal(host, file);
  assert.deepEqual(host.calls.at(-1), [
    "ui.notify",
    { level: "error", message: "Couldn't reveal “a b.png”: denied" },
  ]);
  await openWith(host, file);
  assert.equal(host.calls.at(-1)?.[0], "ui.notify");
});

test("FR-13 an address from the file tree names a project, a folder and a file", () => {
  assert.deepEqual(parseFileUri("croft://local/p1/trips/rome/a%20b.png"), {
    project: "p1",
    section: "trips/rome",
    name: "a b.png",
  });
  assert.deepEqual(parseFileUri("croft://local/p1/a.png"), {
    project: "p1",
    section: "",
    name: "a.png",
  });
  assert.equal(parseFileUri("file:///tmp/a.png"), undefined);
  assert.equal(parseFileUri("croft://local/p1"), undefined);
});

function fakeSidecar(names: string[][]) {
  const calls: unknown[] = [];
  const all = names.flat();
  return {
    calls,
    call: async (_method: string, params?: unknown) => {
      calls.push(params);
      const { from, count } = params as { from: number; count: number };
      return { items: all.slice(from, from + count).map((name) => ({ name })) };
    },
  };
}

test("FR-13 the opener finds a file at its position in the whole index", async () => {
  const sidecar = fakeSidecar([
    ["a.png", "b.png"],
    ["c.png", "d.png", "e.png"],
  ]);
  const sections = [
    { path: "", count: 2 },
    { path: "x", count: 3 },
  ];
  assert.equal(await locate(sidecar, "i", sections, { section: "x", name: "d.png" }), 3);
  assert.equal(await locate(sidecar, "i", sections, { section: "", name: "a.png" }), 0);
});

test("FR-13 a file the index doesn't hold, or in a folder it hides, isn't found", async () => {
  const sidecar = fakeSidecar([["a.png"]]);
  const sections = [{ path: "", count: 1 }];
  assert.equal(await locate(sidecar, "i", sections, { section: "", name: "z.png" }), undefined);
  assert.equal(await locate(sidecar, "i", sections, { section: "nope", name: "a.png" }), undefined);
});

test("FR-13 a big folder is read in pages, only its own run", async () => {
  const names = Array.from({ length: 450 }, (_, n) => `f${n}.png`);
  const sidecar = fakeSidecar([["other.png"], names]);
  const sections = [
    { path: "", count: 1 },
    { path: "big", count: 450 },
  ];
  assert.equal(await locate(sidecar, "i", sections, { section: "big", name: "f420.png" }), 421);
  assert.deepEqual(
    sidecar.calls.map((call) => (call as { from: number }).from),
    [1, 201, 401],
  );
});
