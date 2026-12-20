// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Bloom contributors

import assert from "node:assert/strict";
import { test } from "node:test";

import {
  clampWidth,
  INFO_WIDTH,
  isInfoShortcut,
  isTreeShortcut,
  NARROW_PX,
  PEEK_CLOSE_MS,
  PEEK_OPEN_MS,
  restoredTree,
  TREE_WIDTH,
  TreeDock,
} from "./dock.js";

/** A clock the test moves by hand. */
function clock() {
  let now = 0;
  let next = 1;
  const pending = new Map<number, { at: number; run: () => void }>();
  return {
    set(run: () => void, ms: number) {
      pending.set(next, { at: now + ms, run });
      return next++;
    },
    clear(handle: unknown) {
      pending.delete(handle as number);
    },
    advance(ms: number) {
      now += ms;
      for (const [id, timer] of [...pending]) {
        if (timer.at <= now) {
          pending.delete(id);
          timer.run();
        }
      }
    },
  };
}

function dock() {
  const time = clock();
  let changes = 0;
  const tree = new TreeDock(time, () => changes++);
  return { time, tree, changes: () => changes };
}

test("FR-6 undocked and closed, the tree takes no space and isn't shown", () => {
  const { tree } = dock();
  assert.equal(tree.takesSpace, false);
  assert.equal(tree.visible, false);
});

test("FR-6 hovering the toggle peeks after about 250 ms, and takes no space", () => {
  const { tree, time } = dock();
  tree.enter();
  time.advance(PEEK_OPEN_MS - 1);
  assert.equal(tree.visible, false);
  time.advance(1);
  assert.equal(tree.peeking, true);
  assert.equal(tree.takesSpace, false);
});

test("FR-6 passing over the toggle without stopping shows nothing", () => {
  const { tree, time } = dock();
  tree.enter();
  time.advance(100);
  tree.leave();
  time.advance(1000);
  assert.equal(tree.visible, false);
});

test("FR-6 a peek closes about 300 ms after the pointer leaves", () => {
  const { tree, time } = dock();
  tree.enter();
  time.advance(PEEK_OPEN_MS);
  tree.leave();
  time.advance(PEEK_CLOSE_MS - 1);
  assert.equal(tree.peeking, true);
  time.advance(1);
  assert.equal(tree.peeking, false);
});

test("FR-6 moving from the toggle onto the tree keeps the peek", () => {
  const { tree, time } = dock();
  tree.enter();
  time.advance(PEEK_OPEN_MS);
  tree.leave();
  time.advance(100);
  tree.enter();
  time.advance(PEEK_CLOSE_MS * 2);
  assert.equal(tree.peeking, true);
});

test("FR-6 a click opens at once and docks; the next click undocks", () => {
  const { tree } = dock();
  tree.click();
  assert.equal(tree.docked, true);
  assert.equal(tree.takesSpace, true);
  tree.click();
  assert.equal(tree.docked, false);
  assert.equal(tree.visible, false);
});

test("FR-6 clicking while peeking docks it, with no peek left over", () => {
  const { tree, time } = dock();
  tree.enter();
  time.advance(PEEK_OPEN_MS);
  tree.click();
  assert.equal(tree.peeking, false);
  assert.equal(tree.takesSpace, true);
  tree.leave();
  time.advance(1000);
  assert.equal(tree.takesSpace, true);
});

test("FR-6 undocking with the pointer still on the toggle doesn't peek again", () => {
  const { tree, time } = dock();
  tree.click();
  tree.enter();
  tree.click();
  time.advance(1000);
  assert.equal(tree.visible, false);
});

test("FR-6 picking a folder hides a peek and leaves a docked tree", () => {
  const { tree, time } = dock();
  tree.enter();
  time.advance(PEEK_OPEN_MS);
  tree.pick();
  assert.equal(tree.visible, false);
  tree.click();
  tree.pick();
  assert.equal(tree.takesSpace, true);
});

test("FR-6 Esc closes a peek, and says whether it did", () => {
  const { tree, time } = dock();
  assert.equal(tree.escape(), false);
  tree.enter();
  time.advance(PEEK_OPEN_MS);
  assert.equal(tree.escape(), true);
  assert.equal(tree.visible, false);
  tree.click();
  assert.equal(tree.escape(), false);
  assert.equal(tree.takesSpace, true);
});

test("FR-6 in a narrow window a click peeks and doesn't dock", () => {
  const { tree } = dock();
  tree.setNarrow(true);
  tree.click();
  assert.equal(tree.peeking, true);
  assert.equal(tree.takesSpace, false);
  assert.equal(tree.docked, false);
  tree.click();
  assert.equal(tree.visible, false);
});

test("FR-6 a docked tree becomes peek-only when the window narrows, and returns when it widens", () => {
  const { tree } = dock();
  tree.click();
  tree.setNarrow(true);
  assert.equal(tree.takesSpace, false);
  assert.equal(tree.visible, false);
  assert.equal(tree.docked, true);
  tree.setNarrow(false);
  assert.equal(tree.takesSpace, true);
});

test("FR-6 a restored docked state docks the tree", () => {
  const { tree } = dock();
  tree.restore(true);
  assert.equal(tree.takesSpace, true);
});

test("FR-6 the docked width stays within its limits, and a bad one falls back", () => {
  assert.equal(clampWidth(10), TREE_WIDTH.min);
  assert.equal(clampWidth(5000), TREE_WIDTH.max);
  assert.equal(clampWidth(300.4), 300);
  assert.equal(clampWidth(Number.NaN), TREE_WIDTH.start);
  assert.deepEqual(restoredTree(undefined), { docked: false, width: TREE_WIDTH.start });
  assert.deepEqual(restoredTree({ docked: true, width: 9999 }), { docked: true, width: 640 });
  assert.ok(NARROW_PX > TREE_WIDTH.max / 2);
});

test("FR-6 ⌘B and Ctrl+B are the shortcut; other combinations of B are not", () => {
  const key = { key: "b", metaKey: false, ctrlKey: false, altKey: false, shiftKey: false };
  assert.equal(isTreeShortcut({ ...key, metaKey: true }), true);
  assert.equal(isTreeShortcut({ ...key, ctrlKey: true, key: "B" }), true);
  assert.equal(isTreeShortcut(key), false);
  assert.equal(isTreeShortcut({ ...key, metaKey: true, shiftKey: true }), false);
  assert.equal(isTreeShortcut({ ...key, metaKey: true, key: "i" }), false);
});

test("#69 A7 ⌘I and Ctrl+I toggle the info panel, with nothing added", () => {
  const key = { key: "i", metaKey: false, ctrlKey: false, altKey: false, shiftKey: false };
  assert.equal(isInfoShortcut({ ...key, metaKey: true }), true);
  assert.equal(isInfoShortcut({ ...key, ctrlKey: true, key: "I" }), true);
  assert.equal(isInfoShortcut(key), false);
  assert.equal(isInfoShortcut({ ...key, metaKey: true, shiftKey: true }), false);
  assert.equal(isInfoShortcut({ ...key, metaKey: true, key: "b" }), false);
});

test("#69 A7 the info panel starts wider than the tree and remembers its own width", () => {
  assert.equal(INFO_WIDTH > TREE_WIDTH.start, true);
  assert.deepEqual(restoredTree({ width: INFO_WIDTH }), { docked: false, width: INFO_WIDTH });
  assert.deepEqual(restoredTree({ docked: true, width: 9999 }), {
    docked: true,
    width: TREE_WIDTH.max,
  });
});
