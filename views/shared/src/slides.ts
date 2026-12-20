// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Bloom contributors

/**
 * What the carousel needs about the items around the shown one (FR-8): their positions, in the
 * grid's order, and their streaming addresses, with the neighbouring images preloaded so the
 * next step is quick (NFR-4).
 */
import type { Item, MediaResult, PlayCaps, PlayResult } from "@srctool/bloom-protocol";

import { webviewCaps } from "./caps.js";
import { type HostImages, PENDING_MS } from "./hostimages.js";
import type { Sidecar } from "./sidecar.js";

/** Addresses kept: the shown item, its neighbours and a few just left. */
export const KEEP_URLS = 12;

/**
 * `reduced` marks the host's 1600 px picture: right for fitting the window, but not for looking
 * closer, which asks for the original (`MediaUrls.original`).
 */
export type Media = { url: string; reduced?: true } | { error: string };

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
  /** Croft's image cache; without it, or when it can't help, `bloom.media` answers. */
  #images: HostImages | undefined;
  #pendingMs: number;
  /** What this webview plays, for a video's plan; none outside a page. */
  #caps: () => PlayCaps | undefined;
  /** Pictures the host is still making, so they aren't asked for twice. */
  #waiting = new Map<string, () => void>();
  /** Oldest first. */
  #held = new Map<string, Media>();
  /** Raised with each `want`, which makes the one before it stop. */
  #turn = 0;

  constructor(
    sidecar: Sidecar,
    preload: (id: string, url: string) => void,
    changed: () => void,
    keep?: (ids: string[]) => void,
    images?: HostImages,
    pendingMs = PENDING_MS,
    caps: () => PlayCaps | undefined = webviewCaps,
  ) {
    this.#caps = caps;
    this.#inRange = keep;
    this.#images = images;
    this.#pendingMs = pendingMs;
    this.#sidecar = sidecar;
    this.#preload = preload;
    this.#changed = changed;
  }

  get(id: string): Media | undefined {
    return this.#held.get(id);
  }

  /** The addresses of these files may have changed with them. */
  forget(ids: readonly string[]): void {
    for (const id of ids) {
      this.#held.delete(id);
      this.#waiting.get(id)?.();
    }
  }

  /** Swaps the host's reduced picture of this item for the original, for looking closer. */
  async original(item: Item): Promise<void> {
    const held = this.#held.get(item.id);
    if (!held || !("url" in held) || !held.reduced) return;
    await this.#fromSidecar(item);
    this.#changed();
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
      if (item.kind === "image" && this.#images && (await this.#fromHost(item, this.#images))) {
        this.#changed();
        continue;
      }
      await this.#fromSidecar(item);
      this.#changed();
    }
  }

  /**
   * Croft's 1600 px picture. `true` when it settled the item: ready (held) or pending (held when
   * it arrives, else the sidecar answers after `pendingMs`); `false` to use the sidecar now.
   */
  async #fromHost(item: Item, images: HostImages): Promise<boolean> {
    if (this.#waiting.has(item.id)) return true;
    const made = await images.ask(item, "carousel");
    if (made.state === "ready") {
      this.#keep(item.id, { url: made.url, reduced: true });
      this.#preload(item.id, made.url);
      return true;
    }
    if (made.state === "failed") return false;
    // Pending: the viewer keeps its loading state until the picture arrives.
    const done = () => {
      clearTimeout(timer);
      off();
      this.#waiting.delete(item.id);
    };
    const off = images.ready(item, "carousel", (url) => {
      done();
      this.#keep(item.id, { url, reduced: true });
      this.#preload(item.id, url);
      this.#changed();
    });
    const timer = setTimeout(() => {
      done();
      this.#fromSidecar(item).then(() => this.#changed());
    }, this.#pendingMs);
    this.#waiting.set(item.id, done);
    return true;
  }

  async #fromSidecar(item: Item): Promise<void> {
    const caps = item.kind === "video" ? this.#caps() : undefined;
    if (caps) {
      await this.#played(item, caps);
      return;
    }
    try {
      const { url } = (await this.#sidecar.call("bloom.media", { id: item.id })) as MediaResult;
      this.#keep(item.id, { url });
      if (item.kind === "image") this.#preload(item.id, url);
    } catch (error) {
      this.#keep(item.id, { error: error instanceof Error ? error.message : String(error) });
    }
  }

  /** A video goes through `bloom.play`, which probes it: the plan says how it reaches the player. */
  async #played(item: Item, caps: PlayCaps): Promise<void> {
    try {
      const played = (await this.#sidecar.call("bloom.play", { id: item.id, caps })) as PlayResult;
      if (played.plan === "direct" && played.url) {
        this.#keep(item.id, { url: played.url });
        return;
      }
      // The converted stream is M2-3's; until then the viewer says what is missing.
      const how = played.plan === "remux" ? "repacking" : "converting";
      this.#keep(item.id, { error: `This video needs ${how} to play, which Bloom can't do yet.` });
    } catch (error) {
      this.#keep(item.id, { error: error instanceof Error ? error.message : String(error) });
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
