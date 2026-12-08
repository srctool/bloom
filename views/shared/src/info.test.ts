// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Bloom contributors

import assert from "node:assert/strict";
import { test } from "node:test";

import { bytes, duration, ItemInfo, infoRows } from "./info.js";
import { fakeSidecar } from "./sidecar.js";

const base = { name: "a.png", folder: "", size: 1536 };

test("FR-10 every field is listed, with a dash for what isn't known", () => {
  assert.deepEqual(infoRows(base, undefined, "en-GB"), [
    ["Name", "a.png"],
    ["Folder", "Top folder"],
    ["Size", "1.5 KB"],
    ["Dimensions", "—"],
    ["Created", "—"],
    ["Modified", "—"],
    ["Duration", "—"],
    ["Codec", "—"],
  ]);
});

test("FR-10 an image shows its dimensions, format and dates", () => {
  const full = { ...base, folder: "trips/rome", width: 3, height: 2, codec: "PNG", modified: 1 };
  const rows = new Map(infoRows(full, undefined, "en-GB"));
  assert.equal(rows.get("Folder"), "trips/rome");
  assert.equal(rows.get("Dimensions"), "3 × 2");
  assert.equal(rows.get("Codec"), "PNG");
  assert.match(rows.get("Modified") ?? "", /1970/);
});

test("FR-10 a video's dimensions and length come from the player", () => {
  const rows = new Map(infoRows(base, { width: 640, height: 360, durationMs: 62_400 }, "en-GB"));
  assert.equal(rows.get("Dimensions"), "640 × 360");
  assert.equal(rows.get("Duration"), "1:02");
});

test("FR-10 sizes and lengths read naturally", () => {
  for (const [size, text] of [
    [0, "0 bytes"],
    [1, "1 byte"],
    [1023, "1023 bytes"],
    [1024, "1 KB"],
    [5_500_000, "5.2 MB"],
    [3 * 1024 ** 3, "3 GB"],
  ] as const) {
    assert.equal(bytes(size, "en-GB"), text);
  }
  assert.equal(duration(400), "0:00");
  assert.equal(duration(3_723_000), "1:02:03");
  assert.equal(duration(Number.POSITIVE_INFINITY), undefined);
});

test("FR-10 only the answer for the item now shown is kept", async () => {
  const asked: string[] = [];
  let changes = 0;
  const sidecar = fakeSidecar({
    "bloom.info": (params) => {
      const { id } = params as { id: string };
      asked.push(id);
      if (id === "gone") throw new Error("The file can't be read.");
      return { ...base, name: id };
    },
  });
  const info = new ItemInfo(sidecar, () => changes++);
  const first = info.show("one");
  const second = info.show("two");
  await Promise.all([first, second]);
  assert.deepEqual(info.value, { ...base, name: "two" });
  await info.show("two");
  assert.deepEqual(asked, ["one", "two"], "the same item isn't read twice");

  await info.show("gone");
  assert.deepEqual(info.value, { error: "The file can't be read." });
  await info.show(undefined);
  assert.equal(info.value, undefined);
  assert.ok(changes > 0);
});
