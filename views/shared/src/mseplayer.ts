// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Bloom contributors

import { type BufferLike, MseController, type SourceLike } from "./mse.js";
import { pull, type Read } from "./streampull.js";
/**
 * The player of a converted video (FR-16): a `<video>` fed through Media Source Extensions from a
 * host stream. It joins the buffer controller, the stream puller and `bloom.play.seek`; a webview
 * that refuses any of it ends in `failed`, which the viewer shows as its error state rather than
 * a black player.
 */
import type { Tracks } from "./tracks.js";

/** What of a `MediaSource` the player uses. */
export interface MediaSourceLike extends SourceLike {
  duration: number;
  addSourceBuffer(mime: string): BufferLike;
  addEventListener(type: "sourceopen", listener: () => void): void;
}

/** What of the `<video>` the player uses. */
export interface VideoLike {
  src: string;
  currentTime: number;
  addEventListener(type: "seeking" | "timeupdate", listener: () => void): void;
  removeEventListener(type: "seeking" | "timeupdate", listener: () => void): void;
}

/** The webview's pieces, given so a test can stand in for them. */
export interface Platform {
  /** `undefined` when the webview has no Media Source Extensions. */
  create: (() => MediaSourceLike) | undefined;
  supports: (mime: string) => boolean;
  url: (source: MediaSourceLike) => string;
  revoke: (url: string) => void;
}

export interface Stream {
  playId: string;
  streamId: string;
  mime: string;
  durationMs?: number;
  /** The audio tracks and subtitles the file has (FR-19). */
  tracks?: Tracks;
}

export interface PlayerHost {
  read: Read;
  /** `bloom.play.seek`: a new stream from that time; the old one is closed. */
  seek: (playId: string, at: number) => Promise<string>;
}

export class MsePlayer {
  readonly #video: VideoLike;
  readonly #host: PlayerHost;
  readonly #stream: Stream;
  readonly #failed: (reason: string) => void;
  readonly #platform: Platform;
  #controller: MseController | undefined;
  #url: string | undefined;
  /** Raised by every stream started; a pull of an older one is stale. */
  #turn = 0;
  #dead = false;
  readonly #seeking = () => this.#onSeeking();
  readonly #ticking = () => this.#controller?.tick();

  constructor(
    video: VideoLike,
    stream: Stream,
    host: PlayerHost,
    platform: Platform,
    failed: (reason: string) => void,
  ) {
    this.#video = video;
    this.#stream = stream;
    this.#host = host;
    this.#platform = platform;
    this.#failed = failed;
  }

  /** Attaches to the video and starts reading the stream. */
  start(): void {
    const { create, supports } = this.#platform;
    if (!create || !supports(this.#stream.mime)) {
      this.#fail("This webview can't play converted video.");
      return;
    }
    let source: MediaSourceLike;
    try {
      source = create();
    } catch (error) {
      this.#fail(`This webview can't play converted video: ${String(error)}`);
      return;
    }
    source.addEventListener("sourceopen", () => this.#open(source));
    this.#url = this.#platform.url(source);
    this.#video.src = this.#url;
    this.#video.addEventListener("seeking", this.#seeking);
    this.#video.addEventListener("timeupdate", this.#ticking);
  }

  stop(): void {
    this.#dead = true;
    this.#turn++;
    this.#video.removeEventListener("seeking", this.#seeking);
    this.#video.removeEventListener("timeupdate", this.#ticking);
    if (this.#url) this.#platform.revoke(this.#url);
    this.#url = undefined;
  }

  /**
   * The same picture again from the current time, as a transcode that stepped down asks for:
   * its stream ended on purpose and a new one starts at the lower quality.
   */
  resume(): void {
    this.#restart(this.#video.currentTime);
  }

  #open(source: MediaSourceLike): void {
    if (this.#controller || this.#dead) return;
    try {
      const buffer = source.addSourceBuffer(this.#stream.mime);
      if (this.#stream.durationMs) source.duration = this.#stream.durationMs / 1000;
      this.#controller = new MseController(source, buffer, {
        now: () => this.#video.currentTime,
        failed: (reason) => this.#fail(reason),
      });
    } catch (error) {
      this.#fail(`This webview refused the video's format: ${String(error)}`);
      return;
    }
    this.#read(this.#stream.streamId);
  }

  #onSeeking(): void {
    const controller = this.#controller;
    if (!controller || controller.failed) return;
    const time = this.#video.currentTime;
    if (controller.seek(time) === "restart") this.#restart(time);
  }

  #restart(at: number): void {
    const controller = this.#controller;
    if (!controller || controller.failed || this.#dead) return;
    const turn = ++this.#turn;
    const ready = controller.restart(at);
    this.#host
      .seek(this.#stream.playId, at)
      .then(async (streamId) => {
        await ready;
        if (turn === this.#turn) this.#read(streamId);
      })
      .catch((error) => {
        if (turn === this.#turn) this.#fail(`The video couldn't go there: ${String(error)}`);
      });
  }

  #read(streamId: string): void {
    const controller = this.#controller;
    if (!controller) return;
    const turn = this.#turn;
    pull(this.#host.read, streamId, controller, () => turn === this.#turn && !this.#dead).catch(
      (error) => {
        if (turn === this.#turn) this.#fail(`The video stream failed: ${String(error)}`);
      },
    );
  }

  #fail(reason: string): void {
    if (this.#dead) return;
    this.stop();
    this.#failed(reason);
  }
}

/** The real webview's pieces; `create` is `undefined` where `MediaSource` doesn't exist. */
export function webviewPlatform(): Platform {
  const has = typeof MediaSource !== "undefined";
  return {
    create: has ? () => new MediaSource() as unknown as MediaSourceLike : undefined,
    supports: (mime) => has && MediaSource.isTypeSupported(mime),
    url: (source) => URL.createObjectURL(source as unknown as MediaSource),
    revoke: (url) => URL.revokeObjectURL(url),
  };
}
