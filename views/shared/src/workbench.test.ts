// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Bloom contributors

import assert from "node:assert/strict";
import { test } from "node:test";

import { onLayout, type Place, showLayout } from "./workbench.js";

const place: Place = { position: 3, id: "d", query: { filter: "videos", nameFilter: "a" } };

function fakeHost() {
  const requests: unknown[] = [];
  let notify: (params: unknown) => void = () => {};
  return {
    requests,
    notify: (params: unknown) => notify(params),
    host: {
      request: async (method: string, params?: unknown) => {
        requests.push([method, params]);
        return null;
      },
      onNotification: (method: string, handler: (params: unknown) => void) => {
        if (method === "workbench.layoutChanged") notify = handler;
      },
    },
  };
}

test("FR-8 a layout is switched through the host, with where to go", async () => {
  const { host, requests } = fakeHost();
  await showLayout(host, "carousel", place);
  assert.deepEqual(requests, [["workbench.setLayout", { layoutId: "carousel", params: place }]]);
});

test("FR-8 a view hears which layout is current, and where to go", () => {
  const { host, notify } = fakeHost();
  const seen: unknown[] = [];
  onLayout(host, (layoutId, where) => seen.push([layoutId, where]));
  notify({ layoutId: "carousel", params: place });
  // The host's own switcher sends no params.
  notify({ layoutId: "grid" });
  notify({ layoutId: "grid", params: { position: -1 } });
  notify({ layoutId: "grid", params: { position: 1, query: { filter: "no", nameFilter: "" } } });
  assert.deepEqual(seen, [
    ["carousel", place],
    ["grid", undefined],
    ["grid", undefined],
    ["grid", undefined],
  ]);
});
