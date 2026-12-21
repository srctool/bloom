// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Bloom contributors

/**
 * First frames and lengths for the video tiles (FR-4, Q6): the view loads a visible video
 * through the host's streaming address, and the webview reads its length and draws its first
 * frame. A video the webview can't read gets its frame from the sidecar's FFmpeg instead (M2-9),
 * and its length from the probe.
 *
 * It is bounded: only a few videos load at once, only the ones on screen are wanted, and one
 * that scrolls away stops.
 */

/** Videos loading at the same time: each opens a file and starts a decoder, so a few is plenty. */
export const FRAMES_AT_ONCE = 2;

/** Frames and lengths kept; a data address of a small picture is a few kilobytes. */
export const KEEP_FRAMES = 200;

/** What the tile shows; both are missing when the webview couldn't read the file. */
export interface Frame {
  /** The first frame as a picture address. */
  url?: string | undefined;
  durationMs?: number | undefined;
}

/** Reads one video; it must give up when `signal` aborts. */
export type Grab = (url: string, signal: AbortSignal) => Promise<Frame>;

/** The host's streaming address of an item, or none when the host has no stream URL. */
export type Address = (id: string) => Promise<string | undefined>;

/** The length of a video the webview couldn't read, from the sidecar's probe (`bloom.info`). */
export type Length = (id: string) => Promise<number | undefined>;

export class VideoFrames {
  #length: Length | undefined;
  #address: Address;
  #grab: Grab;
  #changed: () => void;
  #limit: number;
  /** Oldest first. */
  #held = new Map<string, Frame>();
  #running = new Map<string, AbortController>();
  #queue: string[] = [];

  constructor(
    address: Address,
    grab: Grab,
    changed: () => void,
    limit = FRAMES_AT_ONCE,
    length?: Length,
  ) {
    this.#length = length;
    this.#address = address;
    this.#grab = grab;
    this.#changed = changed;
    this.#limit = limit;
  }

  get(id: string): Frame | undefined {
    return this.#held.get(id);
  }

  get running(): number {
    return this.#running.size;
  }

  get held(): number {
    return this.#held.size;
  }

  /** The videos now on screen, nearest first: others that were loading are stopped. */
  want(ids: readonly string[]): void {
    const wanted = new Set(ids);
    for (const [id, control] of this.#running) {
      if (wanted.has(id)) continue;
      control.abort();
      this.#running.delete(id);
    }
    this.#queue = ids.filter((id) => !this.#held.has(id) && !this.#running.has(id));
    this.#pump();
  }

  /** Forgets these (the files were written again). */
  forget(ids: readonly string[]): void {
    for (const id of ids) this.#held.delete(id);
  }

  #pump(): void {
    while (this.#running.size < this.#limit) {
      const id = this.#queue.shift();
      if (id === undefined) return;
      this.#start(id).catch(() => {});
    }
  }

  async #start(id: string): Promise<void> {
    const control = new AbortController();
    this.#running.set(id, control);
    let frame: Frame | undefined;
    try {
      const url = await this.#address(id);
      // No stream address from the host: the placeholder and the badge stay, and it isn't retried.
      frame =
        url === undefined || control.signal.aborted ? {} : await this.#grab(url, control.signal);
    } catch {
      frame = {};
    }
    // A file the webview couldn't read still has a length if FFmpeg can probe it.
    if (frame.durationMs === undefined && this.#length && !control.signal.aborted) {
      const durationMs = await this.#length(id).catch(() => undefined);
      if (durationMs !== undefined) frame = { ...frame, durationMs };
    }
    if (this.#running.get(id) === control) {
      this.#running.delete(id);
      if (!control.signal.aborted) this.#keep(id, frame);
    }
    this.#pump();
  }

  #keep(id: string, frame: Frame): void {
    this.#held.delete(id);
    this.#held.set(id, frame);
    for (const oldest of this.#held.keys()) {
      if (this.#held.size <= KEEP_FRAMES) break;
      this.#held.delete(oldest);
    }
    this.#changed();
  }
}
