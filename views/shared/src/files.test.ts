// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Bloom contributors

import assert from "node:assert/strict";
import { test } from "node:test";

import { copyPath, fileUri, nameProblem, rename, trash } from "./files.js";

/** A host that records the calls and answers the dialogs as told. */
function fakeHost(answers: Record<string, unknown> = {}) {
  const calls: [string, unknown][] = [];
  return {
    calls,
    methods: () => calls.map(([method]) => method),
    request: async (method: string, params?: unknown) => {
      calls.push([method, params]);
      if (method === "projects.active") return { project: { id: "p1" } };
      const answer = answers[method];
      if (answer instanceof Error) throw answer;
      return answer ?? null;
    },
  };
}

const file = { section: "trips/rome", name: "a b#1.png" };

test("FR-12 a file's address is its path below the project", () => {
  assert.equal(fileUri("p1", file.section, file.name), "croft://local/p1/trips/rome/a b#1.png");
  assert.equal(fileUri("p1", "", "a.png"), "croft://local/p1/a.png");
});

test("FR-12 Move to Trash asks first, then goes through the host", async () => {
  const host = fakeHost({ "ui.confirm": { confirmed: true } });
  await trash(host, file);
  assert.deepEqual(host.methods(), ["ui.confirm", "projects.active", "fs.delete"]);
  assert.deepEqual(host.calls[0]?.[1], {
    title: "Move to Trash",
    message: "Move “a b#1.png” to the Trash?",
    confirmLabel: "Move to Trash",
    destructive: true,
  });
  assert.deepEqual(host.calls[2]?.[1], { uri: "croft://local/p1/trips/rome/a b#1.png" });
});

test("FR-12 nothing is trashed when the user says no", async () => {
  const host = fakeHost({ "ui.confirm": { confirmed: false } });
  await trash(host, file);
  assert.deepEqual(host.methods(), ["ui.confirm"]);
});

test("FR-12 Rename asks for the name and never overwrites", async () => {
  const host = fakeHost({ "ui.input": { value: "colosseum.png" } });
  await rename(host, file);
  assert.deepEqual(host.calls[0]?.[1], { prompt: "New name", value: "a b#1.png" });
  assert.deepEqual(host.calls[2], [
    "fs.rename",
    {
      from: "croft://local/p1/trips/rome/a b#1.png",
      to: "croft://local/p1/trips/rome/colosseum.png",
      overwrite: false,
    },
  ]);
});

test("FR-12 a cancelled or unchanged name renames nothing", async () => {
  for (const value of [null, file.name]) {
    const host = fakeHost({ "ui.input": { value } });
    await rename(host, file);
    assert.deepEqual(host.methods(), ["ui.input"]);
  }
});

test("FR-12 a name that would move the file elsewhere is refused", async () => {
  for (const name of ["", "  ", ".", "..", "up/a.png", "..\\a.png"]) {
    assert.ok(nameProblem(name), JSON.stringify(name));
  }
  assert.equal(nameProblem(".hidden.png"), undefined);

  const host = fakeHost({ "ui.input": { value: "../a.png" } });
  await rename(host, file);
  assert.deepEqual(host.methods(), ["ui.input", "ui.notify"]);
});

test("FR-12 what the host refuses is told to the user", async () => {
  const host = fakeHost({
    "ui.confirm": { confirmed: true },
    "fs.delete": new Error("Permission denied"),
  });
  await trash(host, file);
  assert.deepEqual(host.calls.at(-1), [
    "ui.notify",
    { level: "error", message: "Couldn't move “a b#1.png” to the Trash: Permission denied" },
  ]);
});

test("FR-12 Copy Path copies the path below the project and asks the host nothing", async () => {
  const written: string[] = [];
  const host = fakeHost();
  const write = async (text: string) => {
    written.push(text);
  };
  await copyPath(host, file, write);
  await copyPath(host, { section: "", name: "a.png" }, write);
  assert.deepEqual(written, ["trips/rome/a b#1.png", "a.png"]);
  assert.deepEqual(host.calls, []);
});

test("FR-12 a clipboard that refuses is told to the user", async () => {
  const host = fakeHost();
  await copyPath(host, file, () => Promise.reject(new Error("Not allowed")));
  assert.deepEqual(host.calls, [
    [
      "ui.notify",
      { level: "error", message: "Couldn't copy the path of “a b#1.png”: Not allowed" },
    ],
  ]);
});
