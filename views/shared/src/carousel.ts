// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Bloom contributors

/**
 * Which item the carousel shows (FR-8, AC-3): a position in the grid's order, so stepping crosses
 * folders, with the items, thumbnails and addresses around it.
 */
import type { Item, PositionResult } from "@srctool/bloom-protocol";

import type { Sidecar } from "./sidecar.js";
import { around, type Media, MediaUrls } from "./slides.js";
import type { ThumbLoader } from "./thumbs.js";
import { GridWindow } from "./window.js";

/** Filmstrip items on each side of the shown one. */
const STRIP = 5;
/** Items on each side whose files are fetched ahead (NFR-4). */
const AHEAD = 1;

export interface StripEntry {
  position: number;
  item: Item | undefined;
  /** A URL, `null` for no thumbnail, `undefined` while it's still to come. */
  thumb: string | null | undefined;
}

export class Carousel {
  #sidecar: Sidecar;
  #window: GridWindow;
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

  strip(): StripEntry[] {
    if (this.#position === undefined) return [];
    return around(this.#position, this.#total, STRIP)
      .sort((a, b) => a - b)
      .map((position) => {
        const item = this.#window.item(position);
        return { position, item, thumb: item && this.#window.thumb(item.id) };
      });
  }

  /**
   * The folder on screen, or its filter, or the number of items in it changed; or files did, and
   * then `stale` names those written again or renamed.
   */
  async folder(indexId: string, total: number, stale?: readonly string[]): Promise<void> {
    if (!stale && indexId === this.#indexId && total === this.#total) return;
    this.#indexId = indexId;
    this.#total = total;
    this.#window.open(indexId);
    this.#window.moved();
    if (stale) {
      this.#window.stale(stale);
      this.#urls.forget(stale);
    }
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
    if (this.#position !== undefined) await this.open(next);
  }

  async open(position: number): Promise<void> {
    if (this.#total === 0) return;
    const at = Math.min(this.#total - 1, Math.max(0, position));
    this.#position = at;
    this.#item = this.#window.item(at);
    this.#changed();
    // The smallest thumbnails are enough for a filmstrip.
    await this.#window.show(around(at, this.#total, STRIP), [], 1);
    if (this.#position !== at) return;
    this.#refresh();
    const wanted = around(at, this.#total, AHEAD)
      .map((each) => this.#window.item(each))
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
    if (this.#position !== undefined) this.#item = this.#window.item(this.#position);
    this.#changed();
  }
}
