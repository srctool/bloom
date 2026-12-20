// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Bloom contributors

/**
 * Where the folder tree is (B2, FR-6): docked beside the main view, peeking over it, or away.
 * Only the rules live here; the view draws the result and owns the pointer, the keys and the clock.
 */

/** A hover opens the peek after this long (ms), so passing over the toggle doesn't flash it. */
export const PEEK_OPEN_MS = 250;
/** The peek closes this long (ms) after the pointer leaves, so moving from toggle to tree is safe. */
export const PEEK_CLOSE_MS = 300;
/** Below this window width (px) the tree is peek-only. */
export const NARROW_PX = 720;
/** The docked width (px): where it starts, and what dragging may reach. */
export const TREE_WIDTH = { start: 240, min: 160, max: 640, step: 16 } as const;

/** The info panel's docked width (px) when none is remembered; its limits are the tree's. */
export const INFO_WIDTH = 280;

export interface Timers {
  set(run: () => void, ms: number): unknown;
  clear(handle: unknown): void;
}

export function clampWidth(width: number): number {
  if (!Number.isFinite(width)) return TREE_WIDTH.start;
  return Math.min(TREE_WIDTH.max, Math.max(TREE_WIDTH.min, Math.round(width)));
}

/** What's remembered about the tree, per project. */
export interface TreeState {
  docked: boolean;
  width: number;
}

export function restoredTree(saved: Partial<TreeState> | null | undefined): TreeState {
  return {
    docked: saved?.docked === true,
    width: clampWidth(saved?.width ?? TREE_WIDTH.start),
  };
}

export class TreeDock {
  #docked = false;
  #peeking = false;
  #narrow = false;
  #opening: unknown;
  #closing: unknown;
  readonly #timers: Timers;
  readonly #changed: () => void;

  constructor(timers: Timers, changed: () => void) {
    this.#timers = timers;
    this.#changed = changed;
  }

  /** The user's choice, remembered. It is not applied while the window is narrow. */
  get docked(): boolean {
    return this.#docked;
  }

  get peeking(): boolean {
    return this.#peeking;
  }

  /** Whether the tree pushes the main view aside. */
  get takesSpace(): boolean {
    return this.#docked && !this.#narrow;
  }

  get visible(): boolean {
    return this.takesSpace || this.#peeking;
  }

  restore(docked: boolean) {
    this.#docked = docked;
    this.#change();
  }

  setNarrow(narrow: boolean) {
    if (narrow === this.#narrow) return;
    this.#narrow = narrow;
    // A tree that was pushing the view aside doesn't turn into a peek by itself.
    this.#peeking = false;
    this.#cancel();
    this.#change();
  }

  /** The pointer or focus is on the toggle or the tree. */
  enter() {
    this.#stop("closing");
    if (this.visible || this.#opening !== undefined) return;
    this.#opening = this.#timers.set(() => {
      this.#opening = undefined;
      this.#peeking = true;
      this.#change();
    }, PEEK_OPEN_MS);
  }

  /** The pointer or focus has left both. */
  leave() {
    this.#stop("opening");
    if (!this.#peeking || this.#closing !== undefined) return;
    this.#closing = this.#timers.set(() => {
      this.#closing = undefined;
      this.#peeking = false;
      this.#change();
    }, PEEK_CLOSE_MS);
  }

  /** A click on the toggle, or the shortcut: open at once, and dock or undock. */
  click() {
    this.#cancel();
    if (this.#narrow) {
      this.#peeking = !this.#peeking;
    } else {
      this.#docked = !this.#docked;
      this.#peeking = false;
    }
    this.#change();
  }

  /** A folder was picked: a peek goes away, a docked tree stays. */
  pick() {
    if (!this.#peeking) return;
    this.#cancel();
    this.#peeking = false;
    this.#change();
  }

  /** `Esc`: closes a peek. Whether it did, so the key isn't also given to the grid. */
  escape(): boolean {
    if (!this.#peeking) return false;
    this.#cancel();
    this.#peeking = false;
    this.#change();
    return true;
  }

  #stop(which: "opening" | "closing") {
    const handle = which === "opening" ? this.#opening : this.#closing;
    if (handle === undefined) return;
    this.#timers.clear(handle);
    if (which === "opening") this.#opening = undefined;
    else this.#closing = undefined;
  }

  #cancel() {
    this.#stop("opening");
    this.#stop("closing");
  }

  #change() {
    this.#changed();
  }
}

/**
 * The shortcut that does what a click on the toggle does: ⌘B, or Ctrl+B off the Mac. B for the
 * sidebar, as in VS Code and Safari; nothing else in Bloom uses it.
 */
export function isTreeShortcut(event: {
  key: string;
  metaKey: boolean;
  ctrlKey: boolean;
  altKey: boolean;
  shiftKey: boolean;
}): boolean {
  return (
    event.key.toLowerCase() === "b" &&
    (event.metaKey || event.ctrlKey) &&
    !event.altKey &&
    !event.shiftKey
  );
}

/** ⌘I, or Ctrl+I off the Mac: does what a click on the Info toggle does (#69 A7). */
export function isInfoShortcut(event: {
  key: string;
  metaKey: boolean;
  ctrlKey: boolean;
  altKey: boolean;
  shiftKey: boolean;
}): boolean {
  return (
    event.key.toLowerCase() === "i" &&
    (event.metaKey || event.ctrlKey) &&
    !event.altKey &&
    !event.shiftKey
  );
}
