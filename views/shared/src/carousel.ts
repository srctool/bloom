// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Bloom contributors

/**
 * Which item the carousel shows (FR-8, AC-3): a position in the grid's order, so stepping crosses
 * folders, with the items, thumbnails and addresses around it.
 */
import type { Item, PositionResult } from "@srctool/bloom-protocol";

import type { Sidecar } from "./sidecar.js";
import { around, type Media, MediaUrls } from "./slides.js";
import type { Range } from "./strip.js";
import type { ThumbLoader } from "./thumbs.js";
import { GridWindow } from "./window.js";

/** Items on each side whose files are fetched ahead (NFR-4). */
const AHEAD = 2;

export interface StripEntry {
  position: number;
  item: Item | undefined;
  /** A URL, `null` for no thumbnail, `undefined` while it's still to come. */
  thumb: string | null | undefined;
}

export class Carousel {
  #sidecar: Sidecar;
  /** The shown item and its neighbours. */
  #window: GridWindow;
  /** What the filmstrip has in view, which scrolls on its own. */
  #strip: GridWindow;
  #range: Range = { from: 0, to: 0 };
  #urls: MediaUrls;
  #changed: () => void;
  #indexId = "";
  #total = 0;
  #position: number | undefined;
  #item: Item | undefined;

  constructor(
    sidecar: Sidecar,
    thumbs: ThumbLoader,
    preload: (url: string) => void,
    changed: () => void,
  ) {
    this.#sidecar = sidecar;
    this.#changed = changed;
    this.#window = new GridWindow(sidecar, thumbs, () => this.#refresh());
    this.#strip = new GridWindow(sidecar, thumbs, changed);
    this.#urls = new MediaUrls(sidecar, preload, changed);
  }

  /** `undefined` while closed. */
  get position(): number | undefined {
    return this.#position;
  }

  get total(): number {
    return this.#total;
  }

  get item(): Item | undefined {
    return this.#item;
  }

  get media(): Media | undefined {
    return this.#item && this.#urls.get(this.#item.id);
  }

  /** A small copy of the shown item, there before the file is; `undefined` if none yet. */
  get thumb(): string | undefined {
    const id = this.#item?.id;
    if (id === undefined) return undefined;
    return this.#window.thumb(id) ?? this.#strip.thumb(id) ?? undefined;
  }

  /** The entries in view, in order; empty while closed. */
  strip(): StripEntry[] {
    if (this.#position === undefined) return [];
    const entries: StripEntry[] = [];
    for (let position = this.#range.from; position < this.#upTo; position++) {
      const item = this.#strip.item(position);
      entries.push({ position, item, thumb: item && this.#strip.thumb(item.id) });
    }
    return entries;
  }

  /** Positions now count within another folder: forget what was read at them. */
  reset(): void {
    this.#window.reset();
    this.#strip.reset();
    this.#indexId = "";
  }

  /** Reads what the filmstrip has in view once more. */
  again(): Promise<void> {
    return this.see(this.#range);
  }

  get #upTo(): number {
    return Math.min(this.#range.to, this.#total);
  }

  /** The filmstrip shows these positions now: read them and their thumbnails. */
  async see(range: Range): Promise<void> {
    this.#range = range;
    const positions = Array.from(
      { length: Math.max(0, this.#upTo - range.from) },
      (_, i) => range.from + i,
    );
    this.#changed();
    // The smallest thumbnails are enough for a filmstrip.
    await this.#strip.show(positions, [], 1);
  }

  /**
   * The folder on screen, or its filter, or the number of items in it changed; or files did, and
   * then `stale` names those written again or renamed.
   */
  async folder(indexId: string, total: number, stale?: readonly string[]): Promise<void> {
    if (!stale && indexId === this.#indexId && total === this.#total) return;
    this.#indexId = indexId;
    this.#total = total;
    for (const window of [this.#window, this.#strip]) {
      window.open(indexId);
      window.moved();
      if (stale) window.stale(stale);
    }
    if (stale) this.#urls.forget(stale);
    const position = this.#position;
    if (position === undefined) return;
    if (total === 0) {
      this.close();
      return;
    }
    // Follow the shown file to its new position; if it's gone, stay where it was.
    let next = Math.min(position, total - 1);
    const id = this.#item?.id;
    if (id !== undefined) {
      try {
        const params = { indexId, id };
        next = ((await this.#sidecar.call("bloom.position", params)) as PositionResult).index;
      } catch {
        // Not in this index any more.
      }
    }
    if (this.#position === undefined) return;
    await Promise.all([this.open(next), this.see(this.#range)]);
  }

  async open(position: number): Promise<void> {
    if (this.#total === 0) return;
    const at = Math.min(this.#total - 1, Math.max(0, position));
    this.#position = at;
    this.#item = this.#window.fresh(at);
    this.#changed();
    // 256 px: what stands in for the picture while it loads.
    await this.#window.show(around(at, this.#total, AHEAD), [], 3);
    if (this.#position !== at) return;
    this.#refresh();
    const wanted = around(at, this.#total, AHEAD)
      .map((each) => this.#window.fresh(each))
      .filter((item) => item !== undefined);
    await this.#urls.want(wanted);
  }

  step(by: number): Promise<void> {
    return this.#position === undefined ? Promise.resolve() : this.open(this.#position + by);
  }

  /** Returns the position it was on, for the grid to show. */
  close(): number | undefined {
    const position = this.#position;
    this.#position = undefined;
    this.#item = undefined;
    this.#changed();
    return position;
  }

  #refresh(): void {
    if (this.#position !== undefined) this.#item = this.#window.fresh(this.#position);
    this.#changed();
  }
}
