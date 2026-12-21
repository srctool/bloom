// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Bloom contributors

import assert from "node:assert/strict";
import { describe, it } from "node:test";
import type { PlayState } from "@srctool/bloom-protocol";
import { chipFor, steppedDown } from "./quality.js";

const state = (s: PlayState["state"], quality?: PlayState["quality"]): PlayState => ({
  playId: "p1",
  state: s,
  ...(quality ? { quality } : {}),
});

describe("the quality chip (UI B8, NFR-8)", () => {
  it("NFR-8 names each quality and marks the lowered ones", () => {
    assert.deepEqual(
      (["source", "1080p", "720p"] as const).map((q) => [chipFor(q)?.label, chipFor(q)?.lowered]),
      [
        ["Source", false],
        ["1080p", true],
        ["720p", true],
      ],
    );
  });

  it("FR-16 a remux or a direct play has no chip", () => {
    assert.equal(chipFor(undefined), null);
    assert.equal(chipFor("4k"), null);
    assert.equal(chipFor("toString"), null);
  });

  it("NFR-8 a starting that follows playing at a lower quality is a step down", () => {
    assert.equal(steppedDown(state("playing", "1080p"), state("starting", "720p")), true);
    assert.equal(steppedDown(state("playing", "source"), state("starting", "1080p")), true);
  });

  it("NFR-8 the first starting, a failure and a same-quality restart are not", () => {
    assert.equal(steppedDown(undefined, state("starting", "1080p")), false);
    assert.equal(steppedDown(state("starting", "1080p"), state("playing", "1080p")), false);
    assert.equal(steppedDown(state("playing", "720p"), state("failed", "720p")), false);
    assert.equal(steppedDown(state("playing", "720p"), state("starting", "720p")), false);
    assert.equal(steppedDown(state("playing"), state("starting")), false);
  });
});
