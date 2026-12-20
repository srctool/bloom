// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Bloom contributors

import assert from "node:assert/strict";
import { test } from "node:test";
import { followFullScreen } from "./fullscreen.js";

function setup(refuse = false) {
  const asked: boolean[] = [];
  let changed: ((p: { on: boolean }) => void) | undefined;
  let fire: ((e: Event) => void) | undefined;
  const errors: unknown[] = [];
  const viewer = {
    fullscreen: false,
    addEventListener: (_: string, l: (e: Event) => void) => {
      fire = l;
    },
  };
  followFullScreen(
    {
      request: async (_m, p) => {
        asked.push(p.on);
        if (refuse) throw new Error("no");
        return null;
      },
      onNotification: (_m, h) => {
        changed = h;
      },
    },
    viewer,
    (e) => errors.push(e),
  );
  const press = (on: boolean) => fire?.({ detail: { on } } as unknown as Event);
  return { asked, viewer, errors, press, changed: (on: boolean) => changed?.({ on }) };
}

test("FR-9 F and the button ask the host for full screen, and its answer sets the state", () => {
  const t = setup();
  t.press(true);
  assert.deepEqual(t.asked, [true]);
  assert.equal(t.viewer.fullscreen, false, "nothing is assumed before the host says so");
  t.changed(true);
  assert.equal(t.viewer.fullscreen, true);
  t.changed(false);
  assert.equal(t.viewer.fullscreen, false, "leaving by the host's own key is followed");
});

test("FR-9 a refused full screen is reported and the state stays", async () => {
  const t = setup(true);
  t.press(true);
  await new Promise((r) => setTimeout(r, 0));
  assert.equal(t.errors.length, 1);
  assert.equal(t.viewer.fullscreen, false);
});
