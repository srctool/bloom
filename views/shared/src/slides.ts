// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Bloom contributors

/**
 * What the carousel needs about the items around the shown one (FR-8): their positions, in the
 * grid's order, and their streaming addresses, with the neighbouring images preloaded so the
 * next step is quick (NFR-4).
 */
import type { ImageResult, Item, MediaResult, PlayCaps, PlayResult } from "@srctool/bloom-protocol";

import { webviewCaps } from "./caps.js";
import { mayHavePages, needsDecoder } from "./decoded.js";
import { type HostImages, PENDING_MS } from "./hostimages.js";
import type { Stream } from "./mseplayer.js";
import { plays } from "./playback.js";
import type { Sidecar } from "./sidecar.js";
import { audioOf, type Change, changeFor, type TrackChoice, type Tracks } from "./tracks.js";

/** Addresses kept: the shown item, its neighbours and a few just left. */
export const KEEP_URLS = 12;

/**
 * `reduced` marks the host's 1600 px picture: right for fitting the window, but not for looking
 * closer, which asks for the original (`MediaUrls.original`).
 */
export type Media =
  | {
      url: string;
      reduced?: true;
      pages?: number;
      page?: number;
      tracks?: Tracks;
      choice?: TrackChoice;
    }
  | { stream: Stream; choice?: TrackChoice }
  /** `needsFfmpeg`: the file plays once FFmpeg is there (Get FFmpeg, FR-17). */
  | { error: string; needsFfmpeg?: true };

/** Codes of the sidecar's errors that Get FFmpeg answers. */
const NEEDS_FFMPEG = ["bloom-video-play-unsupported", "bloom-ffmpeg-missing"];

function failure(error: unknown): Media {
  const code = (error as { data?: { code?: unknown } } | null)?.data?.code;
  const error_ = error instanceof Error ? error.message : String(error);
  return typeof code === "string" && NEEDS_FFMPEG.includes(code)
    ? { error: error_, needsFfmpeg: true }
    : { error: error_ };
}

/** The tracks, when the file has any to choose from. */
function withTracks(tracks: Tracks | undefined): { tracks?: Tracks } {
  return tracks && (tracks.audio.length > 0 || tracks.subtitles.length > 0) ? { tracks } : {};
}

/** The choice, when one was made: a file nobody chose tracks for has none. */
function withChoice(choice: TrackChoice): { choice?: TrackChoice } {
  return Object.keys(choice).length > 0 ? { choice } : {};
}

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
  /** What this webview plays, for a video's or audio file's plan; none outside a page. */
  #caps: () => PlayCaps | undefined;
  /** Pictures the host is still making, so they aren't asked for twice. */
  #waiting = new Map<string, () => void>();
  /** Oldest first. */
  #held = new Map<string, Media>();
  /** Raised with each `want`, which makes the one before it stop. */
  #turn = 0;
  /** The item `want` was last asked to show first. */
  #shown: string | undefined;
  /** The page of a multi-page file each item shows, when it isn't the first. */
  #pageOf = new Map<string, number>();
  /** The audio track and subtitles picked for each video (FR-19): a handful of small objects. */
  #choices = new Map<string, TrackChoice>();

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
      this.#drop(id);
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

  /** Shows another page of a multi-page picture (a TIFF), from 0. */
  async showPage(item: Item, page: number): Promise<void> {
    this.#pageOf.set(item.id, page);
    await this.#fromSidecar(item);
    this.#changed();
  }

  /**
   * Applies a track choice to the shown video. `restream`: FFmpeg was told and has stopped, so the
   * player asks for its next stream from where it is. `replay`: the play couldn't take the
   * choice, so it was asked for again with it. `none`: only what the viewer draws changes.
   */
  async choose(item: Item, wanted: TrackChoice): Promise<Change> {
    const held = this.#held.get(item.id);
    const tracks =
      held && ("stream" in held ? held.stream.tracks : "tracks" in held ? held.tracks : undefined);
    if (!held || !tracks) return "none";
    const before = this.#choices.get(item.id) ?? {};
    const next: TrackChoice = { ...before, ...wanted };
    const streamed = "stream" in held;
    const change = changeFor(tracks, streamed, before, next);
    this.#choices.set(item.id, next);
    if (change === "restream" && "stream" in held) {
      const audioTrack = audioOf(tracks, next);
      await this.#sidecar.call("bloom.play.tracks", {
        playId: held.stream.playId,
        ...(audioTrack === undefined ? {} : { audioTrack }),
      });
    } else if (change === "replay") {
      this.#drop(item.id);
      await this.#fromSidecar(item);
    }
    // The held media tells the menu what is chosen.
    const now = this.#held.get(item.id);
    if (now && !("error" in now)) this.#held.set(item.id, { ...now, choice: next });
    this.#changed();
    return change;
  }

  /** The text of a subtitle track as WebVTT. */
  async subtitles(item: Item, track: number): Promise<string> {
    const { vtt } = (await this.#sidecar.call("bloom.subtitles", { id: item.id, track })) as {
      vtt: string;
    };
    return vtt;
  }

  /** Gets the addresses of `items`, the shown one first. */
  async want(items: readonly Item[]): Promise<void> {
    const turn = ++this.#turn;
    // A stream is read once, by the player showing it: any but the shown item's is let go.
    const shown = items[0]?.id;
    for (const id of [...this.#held.keys()]) if (id !== shown) this.#dropStream(id);
    this.#shown = shown;
    this.#inRange?.(items.filter((item) => item.kind === "image").map((item) => item.id));
    for (const item of items) {
      if (turn !== this.#turn) return;
      const held = this.#held.get(item.id);
      if (held && "url" in held) {
        this.#keep(item.id, held);
        continue;
      }
      // A TIFF may have pages, which only Bloom's decoder knows; the host's picture is page 0.
      const host = item.kind === "image" && !mayHavePages(item.name) ? this.#images : undefined;
      if (host && (await this.#fromHost(item, host))) {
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
    const caps = plays(item.kind) ? this.#caps() : undefined;
    if (caps) {
      await this.#played(item, caps);
      return;
    }
    try {
      if (item.kind === "image" && needsDecoder(item.name)) {
        const page = this.#pageOf.get(item.id) ?? 0;
        const decoded = (await this.#sidecar.call("bloom.image", {
          id: item.id,
          ...(page > 0 ? { page } : {}),
        })) as ImageResult;
        this.#keep(item.id, {
          url: decoded.url,
          ...(decoded.pages > 1 ? { pages: decoded.pages, page } : {}),
        });
        this.#preload(item.id, decoded.url);
        return;
      }
      const { url } = (await this.#sidecar.call("bloom.media", { id: item.id })) as MediaResult;
      this.#keep(item.id, { url });
      if (item.kind === "image") this.#preload(item.id, url);
    } catch (error) {
      this.#keep(item.id, { error: error instanceof Error ? error.message : String(error) });
    }
  }

  /** A video or audio file goes through `bloom.play`, which probes it: the plan says how it reaches the player. */
  async #played(item: Item, caps: PlayCaps): Promise<void> {
    try {
      const choice = this.#choices.get(item.id) ?? {};
      const audioTrack = choice.audio;
      const subtitle = choice.subtitle ?? undefined;
      const played = (await this.#sidecar.call("bloom.play", {
        id: item.id,
        caps,
        ...(audioTrack === undefined ? {} : { audioTrack }),
        ...(subtitle === undefined ? {} : { subtitle }),
      })) as PlayResult;
      if (played.plan === "direct" && played.url) {
        this.#keep(item.id, {
          url: played.url,
          ...withTracks(played.tracks),
          ...withChoice(choice),
        });
        return;
      }
      if (played.streamId === undefined) {
        this.#keep(item.id, { error: "The file came without a stream to play." });
        return;
      }
      const stream: Stream = {
        playId: played.playId,
        streamId: played.streamId,
        mime: played.mime,
        ...withTracks(played.tracks),
        ...(played.durationMs === undefined ? {} : { durationMs: played.durationMs }),
      };
      // Only the shown video is converted for playing; for a neighbour (asked while it was shown
      // first, then stepped away from) FFmpeg stops again, and it is asked when it is shown.
      if (item.id !== this.#shown) {
        this.#stop(stream);
        return;
      }
      this.#keep(item.id, { stream, ...withChoice(choice) });
    } catch (error) {
      this.#keep(item.id, failure(error));
    }
  }

  #keep(id: string, media: Media): void {
    this.#drop(id);
    this.#held.set(id, media);
    for (const oldest of this.#held.keys()) {
      if (this.#held.size <= KEEP_URLS) break;
      this.#drop(oldest);
    }
  }

  /** Lets go of everything held that is playing from a stream, as the carousel closes. */
  release(): void {
    for (const id of [...this.#held.keys()]) this.#dropStream(id);
    this.#shown = undefined;
  }

  #drop(id: string): void {
    this.#dropStream(id);
    this.#held.delete(id);
  }

  #dropStream(id: string): void {
    const held = this.#held.get(id);
    if (!held || !("stream" in held)) return;
    this.#held.delete(id);
    this.#stop(held.stream);
  }

  /** FFmpeg for a play nobody watches any more is stopped; the sidecar may be gone already. */
  #stop(stream: Stream): void {
    this.#sidecar.call("bloom.play.stop", { playId: stream.playId }).catch(() => {});
  }
}
