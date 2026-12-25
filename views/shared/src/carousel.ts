// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Bloom contributors

/**
 * Which item the carousel shows (FR-8, AC-3): a position in the grid's order, so stepping crosses
 * folders, with the items, thumbnails and addresses around it.
 */
import type { Item, PositionResult } from "@srctool/bloom-protocol";
import type { HostImages } from "./hostimages.js";
import { PRELOAD_EACH_SIDE } from "./preload.js";
import type { Sidecar } from "./sidecar.js";
import { around, type Media, MediaUrls } from "./slides.js";
import type { Range } from "./strip.js";
import { ThumbCache } from "./thumbcache.js";
import type { ThumbLoader } from "./thumbs.js";
import type { Change, TrackChoice } from "./tracks.js";
import { GridWindow } from "./window.js";

/** Items on each side whose files are fetched ahead (NFR-4): stepping a few times quickly still lands on a sharp picture. */
const AHEAD = PRELOAD_EACH_SIDE;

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
  /** Where the shown file is after a folder update; a step waits for it. */
  #following: Promise<unknown> = Promise.resolve();
  /** Raised when the person picks a position, so a folder update doesn't undo it. */
  #picks = 0;

  constructor(
    sidecar: Sidecar,
    thumbs: ThumbLoader,
    preload: (id: string, url: string) => void,
    changed: () => void,
    /** The grid's, so a thumbnail seen in one is there for the other (#69 C). */
    cache: ThumbCache = new ThumbCache(),
    /** Which pictures are in range, nearest first, so the rest of the preloading stops. */
    keep?: (ids: string[]) => void,
    /** Croft's image cache for the grid and carousel pictures, where the host has one (#76). */
    images?: HostImages,
  ) {
    this.#sidecar = sidecar;
    this.#changed = changed;
    this.#window = new GridWindow(sidecar, thumbs, () => this.#refresh(), cache, images);
    this.#strip = new GridWindow(sidecar, thumbs, changed, cache, images);
    this.#urls = new MediaUrls(sidecar, preload, changed, keep, images);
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
    const picks = this.#picks;
    const finding = this.#find(this.#item?.id, Math.min(position, total - 1));
    this.#following = finding;
    const next = await finding;
    if (this.#position === undefined) return;
    if (this.#picks !== picks) return this.see(this.#range);
    await Promise.all([this.#show(next), this.see(this.#range)]);
  }

  /** The position of this file in the index; `otherwise` if it isn't there any more. */
  async #find(id: string | undefined, otherwise: number): Promise<number> {
    if (id === undefined) return otherwise;
    try {
      const params = { indexId: this.#indexId, id };
      return ((await this.#sidecar.call("bloom.position", params)) as PositionResult).index;
    } catch {
      return otherwise;
    }
  }

  async open(position: number): Promise<void> {
    this.#picks++;
    await this.#show(position);
  }

  async #show(position: number): Promise<void> {
    if (this.#total === 0) return;
    const at = Math.min(this.#total - 1, Math.max(0, position));
    this.#position = at;
    this.#item = this.#window.fresh(at);
    this.#changed();
    const near = around(at, this.#total, AHEAD);
    // The items first, then the files and the small stand-ins together: the files used to wait
    // for the thumbnails' round trip, which is when a picture stayed blurry (#69 C).
    await this.#window.read(near);
    if (this.#position !== at) return;
    this.#refresh();
    const wanted = near
      .map((each) => this.#window.fresh(each))
      .filter((item) => item !== undefined);
    // 256 px: what stands in for the picture while it loads.
    await Promise.all([this.#window.show(near, [], 3), this.#urls.want(wanted)]);
  }

  /** Asks again for the shown item's file: FFmpeg arrived, or the first try failed. */
  async retry(): Promise<void> {
    if (this.#position === undefined || !this.#item) return;
    this.#urls.forget([this.#item.id]);
    await this.#show(this.#position);
  }

  /** The shown picture is being looked at closer: swap Croft's reduced copy for the original. */
  async original(): Promise<void> {
    if (this.#item) await this.#urls.original(this.#item);
  }

  /** Shows another page of the shown multi-page picture (a TIFF). */
  async showPage(page: number): Promise<void> {
    if (this.#item) await this.#urls.showPage(this.#item, page);
  }

  /** Applies a track choice to the shown video (FR-19); see `MediaUrls.choose`. */
  async chooseTracks(choice: TrackChoice): Promise<Change> {
    return this.#item ? this.#urls.choose(this.#item, choice) : "none";
  }

  /** A subtitle track of the shown video as WebVTT. */
  async subtitles(track: number): Promise<string> {
    if (!this.#item) throw new Error("No item is shown.");
    return this.#urls.subtitles(this.#item, track);
  }

  async step(by: number): Promise<void> {
    // Positions count differently once a folder update lands: step from the file that is shown.
    await this.#following;
    if (this.#position !== undefined) await this.#show(this.#position + by);
  }

  /** Returns the position it was on, for the grid to show. */
  close(): number | undefined {
    const position = this.#position;
    this.#position = undefined;
    this.#item = undefined;
    this.#urls.release();
    this.#changed();
    return position;
  }

  #refresh(): void {
    if (this.#position !== undefined) this.#item = this.#window.fresh(this.#position);
    this.#changed();
  }
}
