// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Bloom contributors

import assert from "node:assert/strict";
import { test } from "node:test";

import { crumbs } from "./crumbs.js";

test("the path bar names the project, each folder and the file, as Finder does", () => {
  assert.deepEqual(crumbs("Photos", "Trips/June", "001.jpg"), [
    { name: "Photos", folder: true },
    { name: "Trips", folder: true },
    { name: "June", folder: true },
    { name: "001.jpg", folder: false },
  ]);
  assert.deepEqual(crumbs("Photos", "", "a.png"), [
    { name: "Photos", folder: true },
    { name: "a.png", folder: false },
  ]);
  // Nothing selected, or the host didn't name the project.
  assert.deepEqual(crumbs("Photos"), [{ name: "Photos", folder: true }]);
  assert.deepEqual(crumbs("", "x", "a.png"), [
    { name: "x", folder: true },
    { name: "a.png", folder: false },
  ]);
});
