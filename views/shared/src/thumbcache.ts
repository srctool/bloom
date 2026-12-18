// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Bloom contributors

/**
 * The thumbnails the view holds (#69 C). An item's id is a hash of its path, the same in every
 * index, so a thumbnail made for one filter or folder is still right for the next one: choosing
 * a folder or a filter only changes which items show, and asks for nothing already held. The
 * grid and the carousel share one cache, so a tile that was seen is also there for the filmstrip.
 * Bounded (NFR-5): the oldest go first.
 */

/** Thumbnails kept in the view: several screens of the smallest tiles. */
export const KEEP_THUMBS = 1000;

interface Held {
  /** `null` for a file without a thumbnail. */
  url: string | null;
  /** Written again or renamed: shown until a new one arrives, but asked for again. */
  stale: boolean;
}

export class ThumbCache {
  /** Oldest first; the key is `<id>@<size step>`. */
  #held = new Map<string, Held>();
  #limit: number;

  constructor(limit = KEEP_THUMBS) {
    this.#limit = limit;
  }

  get size(): number {
    return this.#held.size;
  }

  /** The thumbnail made at exactly this size step, if it's current. */
  fresh(id: string, size: number): string | null | undefined {
    const held = this.#held.get(key(id, size));
    return held && !held.stale ? held.url : undefined;
  }

  /**
   * What to show for an item: its thumbnail at this size, else one of the nearest other size
   * (soft, but better than a blank tile), else `undefined` while none has come.
   */
  best(id: string, size: number): string | null | undefined {
    const own = this.#held.get(key(id, size));
    if (own) return own.url;
    for (let away = 1; away <= 5; away++) {
      for (const step of [size - away, size + away]) {
        const other = this.#held.get(key(id, step));
        if (other?.url) return other.url;
      }
    }
    return undefined;
  }

  set(id: string, size: number, url: string | null): void {
    const at = key(id, size);
    this.#held.delete(at);
    this.#held.set(at, { url, stale: false });
    for (const oldest of this.#held.keys()) {
      if (this.#held.size <= this.#limit) break;
      this.#held.delete(oldest);
    }
  }

  /** These files were written again or renamed: ask anew, showing the old thumbnail until then. */
  stale(ids: readonly string[]): void {
    const wanted = new Set(ids);
    for (const [at, held] of this.#held) {
      if (wanted.has(at.slice(0, at.lastIndexOf("@")))) held.stale = true;
    }
  }
}

function key(id: string, size: number): string {
  return `${id}@${size}`;
}
