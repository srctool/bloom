// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Bloom contributors

/**
 * What the grid holds for the part of the folder on screen (FR-4): the items at the shown
 * positions and a bounded set of thumbnails, so 10,000 items don't live in the view (NFR-2,
 * NFR-5). Each time the shown part changes, the previous thumbnail request is cancelled and
 * what's still missing is asked for, visible items first.
 */
import type { Item, ItemsResult } from "@srctool/bloom-protocol";

import type { Sidecar } from "./sidecar.js";
import type { ThumbLoader, ThumbStream } from "./thumbs.js";

/** Thumbnails kept in the view: several screens of the smallest tiles. */
export const KEEP_THUMBS = 600;

export class GridWindow {
  #sidecar: Sidecar;
  #thumbs: ThumbLoader;
  #changed: () => void;
  #indexId: string | undefined;
  /** May lag behind: shown until read again, so tiles don't blank while files are found. */
  #items = new Map<number, Item>();
  /** The positions of `#items` that are right now. */
  #fresh = new Set<number>();
  /** Oldest first. `url` is `null` for a file without a thumbnail. */
  #urls = new Map<string, { url: string | null; size: number }>();
  #stream: ThumbStream | undefined;
  /** Raised whenever what's wanted changes, so late answers are recognised. */
  #turn = 0;
  /** Raised when positions stop meaning what they did. */
  #positions = 0;

  constructor(sidecar: Sidecar, thumbs: ThumbLoader, changed: () => void) {
    this.#sidecar = sidecar;
    this.#thumbs = thumbs;
    this.#changed = changed;
  }

  open(indexId: string): void {
    if (indexId === this.#indexId) return;
    this.#indexId = indexId;
    this.#urls.clear();
    this.#items.clear();
    this.moved();
  }

  /** Positions now count within something else: show nothing until they're read. */
  reset(): void {
    this.#items.clear();
    this.moved();
  }

  /** Files were added, so the item at a position may be another one now. */
  moved(): void {
    this.#positions++;
    this.#turn++;
    this.#fresh.clear();
  }

  /** These files were written again or renamed: ask anew, showing the old thumbnail until then. */
  stale(ids: readonly string[]): void {
    for (const id of ids) {
      const held = this.#urls.get(id);
      if (held) held.size = 0;
    }
  }

  item(position: number): Item | undefined {
    return this.#items.get(position);
  }

  /** The item at a position only if it's still the one there: for acting on it. */
  fresh(position: number): Item | undefined {
    return this.#fresh.has(position) ? this.#items.get(position) : undefined;
  }

  /** A URL, `null` for no thumbnail, `undefined` while it's still to come. */
  thumb(id: string): string | null | undefined {
    return this.#urls.get(id)?.url;
  }

  get held(): number {
    return this.#urls.size;
  }

  async show(visible: readonly number[], margin: readonly number[], size: number): Promise<void> {
    const indexId = this.#indexId;
    if (indexId === undefined) return;
    const turn = ++this.#turn;
    const previous = this.#stream;
    this.#stream = undefined;
    await previous?.cancel();
    // Something newer may have been asked for, or another folder opened, while cancelling.
    if (turn !== this.#turn) return;

    const wanted = [...visible, ...margin];
    await this.#fetch(indexId, wanted);
    if (turn !== this.#turn) return;
    this.#changed();

    const ids: string[] = [];
    for (const position of wanted) {
      const id = this.fresh(position)?.id;
      if (id === undefined) continue;
      const held = this.#urls.get(id);
      if (held?.size === size) this.#keep(id, held.url, size);
      else ids.push(id);
    }
    if (ids.length === 0) return;
    const stream = await this.#thumbs.load(indexId, ids, size, (id, url) => {
      if (indexId !== this.#indexId) return;
      this.#keep(id, url ?? null, size);
      this.#changed();
    });
    if (turn === this.#turn) this.#stream = stream;
    else await stream.cancel();
  }

  #keep(id: string, url: string | null, size: number): void {
    this.#urls.delete(id);
    this.#urls.set(id, { url, size });
    for (const oldest of this.#urls.keys()) {
      if (this.#urls.size <= KEEP_THUMBS) break;
      this.#urls.delete(oldest);
    }
  }

  /** Reads the missing positions, one call for each unbroken run. */
  async #fetch(indexId: string, wanted: readonly number[]): Promise<void> {
    const missing = wanted.filter((p) => !this.#fresh.has(p)).sort((a, b) => a - b);
    const runs: [number, number][] = [];
    for (const position of missing) {
      const run = runs.at(-1);
      if (run && position <= run[0] + run[1]) run[1] = position - run[0] + 1;
      else runs.push([position, 1]);
    }
    const positions = this.#positions;
    for (const [from, count] of runs) {
      const params = { indexId, from, count };
      const { items } = (await this.#sidecar.call("bloom.items", params)) as ItemsResult;
      if (positions !== this.#positions) return;
      items.forEach((item, offset) => {
        this.#items.set(from + offset, item);
        this.#fresh.add(from + offset);
      });
    }
  }
}
