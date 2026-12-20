// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Bloom contributors

/**
 * Background loading of the pictures beside the shown one (FR-8, NFR-4, #94): a few at a time, the
 * nearest first, and only the ones still in range. A jump (an arrow, the filmstrip, another
 * filter) drops what fell out of range, so the shown picture never waits behind a stale queue.
 * Videos are not preloaded as files: only pictures come here.
 */

/** Items beside the shown one that are preloaded, on each side. */
export const PRELOAD_EACH_SIDE = 5;

/** Pictures loading at once: enough to be ready, too few to slow the shown one. */
export const PRELOADS_AT_ONCE = 2;

/** Pictures kept ready: the shown one, its neighbours and a few just left. */
export const KEEP_READY = 12;

/** One picture on its way; `cancel` also lets go of a finished one. */
export interface Loading {
  cancel(): void;
  done: Promise<void>;
}

/** Starts loading `url` at the lowest priority. */
export type Start = (id: string, url: string) => Loading;

export class Preloader {
  #start: Start;
  #limit: number;
  /** The pictures wanted now, nearest first: `keep` sets it, and it orders the queue. */
  #order: string[] = [];
  #queued = new Map<string, string>();
  #running = new Map<string, Loading>();
  /** Finished, oldest first. */
  #ready = new Map<string, Loading>();

  constructor(start: Start, limit = PRELOADS_AT_ONCE) {
    this.#start = start;
    this.#limit = limit;
  }

  get running(): number {
    return this.#running.size;
  }

  get queued(): number {
    return this.#queued.size;
  }

  has(id: string): boolean {
    return this.#ready.has(id);
  }

  /** These are the pictures in range now, nearest first: anything else stops or leaves the queue. */
  keep(ids: readonly string[]): void {
    this.#order = [...ids];
    const wanted = new Set(ids);
    for (const [id, loading] of this.#running) {
      if (wanted.has(id)) continue;
      loading.cancel();
      this.#running.delete(id);
    }
    for (const id of this.#queued.keys()) if (!wanted.has(id)) this.#queued.delete(id);
    this.#pump();
  }

  /** The address of a picture in range is known: load it when its turn comes. */
  preload(id: string, url: string): void {
    if (this.#ready.has(id) || this.#running.has(id)) return;
    this.#queued.set(id, url);
    this.#pump();
  }

  #pump(): void {
    while (this.#running.size < this.#limit && this.#queued.size > 0) {
      const id = this.#nearest();
      const url = this.#queued.get(id);
      this.#queued.delete(id);
      if (url === undefined) continue;
      const loading = this.#start(id, url);
      this.#running.set(id, loading);
      loading.done.then(() => this.#finished(id, loading));
    }
  }

  #nearest(): string {
    let best = "";
    let rank = Number.POSITIVE_INFINITY;
    for (const id of this.#queued.keys()) {
      const at = this.#order.indexOf(id);
      const value = at < 0 ? Number.MAX_SAFE_INTEGER : at;
      if (value < rank) {
        rank = value;
        best = id;
      }
    }
    return best;
  }

  #finished(id: string, loading: Loading): void {
    // One that was cancelled or replaced in the meantime isn't ours any more.
    if (this.#running.get(id) !== loading) return;
    this.#running.delete(id);
    this.#ready.delete(id);
    this.#ready.set(id, loading);
    for (const oldest of this.#ready.keys()) {
      if (this.#ready.size <= KEEP_READY) break;
      this.#ready.get(oldest)?.cancel();
      this.#ready.delete(oldest);
    }
    this.#pump();
  }
}
