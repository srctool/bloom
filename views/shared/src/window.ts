// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Bloom contributors

/**
 * What the grid holds for the part of the folder on screen (FR-4): the items at the shown
 * positions and a bounded set of thumbnails, so 10,000 items don't live in the view (NFR-2,
 * NFR-5). Each time the shown part changes, the previous thumbnail request is cancelled and
 * what's still missing is asked for, visible items first.
 */
import type { Item, ItemsResult } from "@srctool/bloom-protocol";

import type { HostImages } from "./hostimages.js";
import type { Sidecar } from "./sidecar.js";
import { KEEP_THUMBS, ThumbCache } from "./thumbcache.js";
import type { ThumbLoader, ThumbStream } from "./thumbs.js";

export { KEEP_THUMBS };

export class GridWindow {
  #sidecar: Sidecar;
  #thumbs: ThumbLoader;
  #changed: () => void;
  #indexId: string | undefined;
  /** May lag behind: shown until read again, so tiles don't blank while files are found. */
  #items = new Map<number, Item>();
  /** The positions of `#items` that are right now. */
  #fresh = new Set<number>();
  /** Shared with the other windows, and kept across filters and folders (#69 C). */
  #cache: ThumbCache;
  /** The size step last asked for, which `thumb` answers for. */
  #size = 3;
  #images: HostImages | undefined;
  #stream: ThumbStream | undefined;
  /** Raised whenever what's wanted changes, so late answers are recognised. */
  #turn = 0;
  /** Raised when positions stop meaning what they did. */
  #positions = 0;

  constructor(
    sidecar: Sidecar,
    thumbs: ThumbLoader,
    changed: () => void,
    cache: ThumbCache = new ThumbCache(),
    /** Croft's image cache: a picture it already has at grid size needs no thumbnail from us. */
    images?: HostImages,
    /** Items the sidecar isn't asked for yet: a video waits for the view's own frame (FR-4). */
    defer?: (item: Item) => boolean,
  ) {
    this.#defer = defer;
    this.#images = images;
    this.#cache = cache;
    this.#sidecar = sidecar;
    this.#thumbs = thumbs;
    this.#changed = changed;
  }

  #defer: ((item: Item) => boolean) | undefined;

  open(indexId: string): void {
    if (indexId === this.#indexId) return;
    this.#indexId = indexId;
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
    this.#cache.stale(ids);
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
    return this.#cache.best(id, this.#size);
  }

  get held(): number {
    return this.#cache.size;
  }

  /** Reads the items at these positions, without asking for thumbnails. */
  async read(positions: readonly number[]): Promise<void> {
    const indexId = this.#indexId;
    if (indexId !== undefined) await this.#fetch(indexId, positions);
  }

  async show(visible: readonly number[], margin: readonly number[], size: number): Promise<void> {
    const indexId = this.#indexId;
    if (indexId === undefined) return;
    this.#size = size;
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

    const missing: Item[] = [];
    for (const position of wanted) {
      const item = this.fresh(position);
      if (item === undefined || this.#cache.fresh(item.id, size) !== undefined) continue;
      if (!this.#defer?.(item)) missing.push(item);
    }
    const ids = (await this.#fromHost(indexId, missing, size, turn)).map((item) => item.id);
    if (turn !== this.#turn) return;
    if (ids.length === 0) return;
    const stream = await this.#thumbs.load(indexId, ids, size, (id, url) => {
      if (indexId !== this.#indexId) return;
      this.#cache.set(id, size, url ?? null);
      this.#changed();
    });
    if (turn === this.#turn) this.#stream = stream;
    else await stream.cancel();
  }

  /**
   * The items Croft's cache doesn't have a grid picture for yet: those it has are shown from it,
   * the rest (pending, failed, not an image, or no host cache) get a thumbnail from the sidecar.
   */
  async #fromHost(indexId: string, items: Item[], size: number, turn: number): Promise<Item[]> {
    const images = this.#images;
    if (!images) return items;
    const answers = await Promise.all(
      items.map(async (item) =>
        item.kind === "image" ? await images.ask(item, "grid") : ({ state: "failed" } as const),
      ),
    );
    if (turn !== this.#turn || indexId !== this.#indexId) return [];
    const rest: Item[] = [];
    items.forEach((item, at) => {
      const made = answers[at];
      if (made?.state === "ready") this.#cache.set(item.id, size, made.url);
      else rest.push(item);
    });
    if (rest.length < items.length) this.#changed();
    return rest;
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
