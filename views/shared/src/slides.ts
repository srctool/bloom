// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Bloom contributors

/**
 * What the carousel needs about the items around the shown one (FR-8): their positions, in the
 * grid's order, and their streaming addresses, with the neighbouring images preloaded so the
 * next step is quick (NFR-4).
 */
import type { Item, MediaResult } from "@srctool/bloom-protocol";

import type { Sidecar } from "./sidecar.js";

/** Addresses kept: the shown item, its neighbours and a few just left. */
export const KEEP_URLS = 12;

export type Media = { url: string } | { error: string };

/** `position` and up to `radius` on each side of it, nearest first, the next before the previous. */
export function around(position: number, total: number, radius: number): number[] {
  const positions: number[] = [];
  for (let step = 0; step <= radius; step++) {
    for (const at of step === 0 ? [position] : [position + step, position - step]) {
      if (at >= 0 && at < total) positions.push(at);
    }
  }
  return positions;
}

export class MediaUrls {
  #sidecar: Sidecar;
  #preload: (id: string, url: string) => void;
  /** Told which pictures are in range before their addresses are asked for. */
  #inRange: ((ids: string[]) => void) | undefined;
  #changed: () => void;
  /** Oldest first. */
  #held = new Map<string, Media>();
  /** Raised with each `want`, which makes the one before it stop. */
  #turn = 0;

  constructor(
    sidecar: Sidecar,
    preload: (id: string, url: string) => void,
    changed: () => void,
    keep?: (ids: string[]) => void,
  ) {
    this.#inRange = keep;
    this.#sidecar = sidecar;
    this.#preload = preload;
    this.#changed = changed;
  }

  get(id: string): Media | undefined {
    return this.#held.get(id);
  }

  /** The addresses of these files may have changed with them. */
  forget(ids: readonly string[]): void {
    for (const id of ids) this.#held.delete(id);
  }

  /** Gets the addresses of `items`, the shown one first. */
  async want(items: readonly Item[]): Promise<void> {
    const turn = ++this.#turn;
    this.#inRange?.(items.filter((item) => item.kind === "image").map((item) => item.id));
    for (const item of items) {
      if (turn !== this.#turn) return;
      const held = this.#held.get(item.id);
      if (held && "url" in held) {
        this.#keep(item.id, held);
        continue;
      }
      try {
        const { url } = (await this.#sidecar.call("bloom.media", { id: item.id })) as MediaResult;
        this.#keep(item.id, { url });
        if (item.kind === "image") this.#preload(item.id, url);
      } catch (error) {
        this.#keep(item.id, { error: error instanceof Error ? error.message : String(error) });
      }
      this.#changed();
    }
  }

  #keep(id: string, media: Media): void {
    this.#held.delete(id);
    this.#held.set(id, media);
    for (const oldest of this.#held.keys()) {
      if (this.#held.size <= KEEP_URLS) break;
      this.#held.delete(oldest);
    }
  }
}
