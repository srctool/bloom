// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Bloom contributors

import assert from "node:assert/strict";
import { test } from "node:test";

import { applyTheme, schemeOf } from "./theme.js";

function fakeStyle() {
  const set = new Map<string, string>();
  return {
    set,
    colorScheme: "",
    setProperty: (name: string, value: string) => void set.set(name, value),
  };
}

test("Croft's tokens become the view's custom properties, and nothing else does", () => {
  const style = fakeStyle();
  applyTheme(style, { "--camo-color-surface": "#282c34", color: "red", "--other": "x" });
  assert.deepEqual([...style.set], [["--camo-color-surface", "#282c34"]]);
  assert.equal(style.colorScheme, "dark");
});

test("the scheme of native controls follows the surface colour", () => {
  assert.equal(schemeOf("#fafafa"), "light");
  assert.equal(schemeOf("rgb(40, 44, 52)"), "dark");
  assert.equal(schemeOf("#fff"), "light");
  assert.equal(schemeOf(""), undefined);
});
