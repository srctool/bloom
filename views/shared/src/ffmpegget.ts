// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Bloom contributors

/**
 * The Get FFmpeg card's state (UI B4 and B9, FR-17): a video that needs FFmpeg offers to get it,
 * shows the download's progress, and either asks the viewer to try the file again or says what
 * went wrong with a Retry. The download itself runs in the sidecar; this follows
 * `bloom.ffmpeg.progress`.
 */
import type { FfmpegProgress, FfmpegStatus } from "@srctool/bloom-protocol";
import { type EventHost, subscribe } from "./events.js";
import type { Sidecar } from "./sidecar.js";

export const PROGRESS_TOPIC = "srctool.bloom.ffmpeg.progress";

export type Card =
  /** Nothing to show: FFmpeg is there, or the file doesn't need it. */
  | { kind: "none" }
  | { kind: "offer" }
  /** This computer has no pinned build to download: only an FFmpeg of its own helps. */
  | { kind: "unavailable" }
  | { kind: "running"; text: string; fraction: number | undefined }
  | { kind: "failed"; message: string }
  | { kind: "done" };

/** Whole percent, or `undefined` while the size isn't known. */
export function percent(done: number, total: number): number | undefined {
  if (total <= 0) return undefined;
  return Math.min(100, Math.floor((done / total) * 100));
}

function megabytes(bytes: number): string {
  return `${(bytes / (1024 * 1024)).toFixed(0)} MB`;
}

/** What the card says for a progress event. */
export function cardFor(progress: FfmpegProgress): Card {
  switch (progress.state) {
    case "failed":
      return { kind: "failed", message: progress.error?.message ?? "Couldn't get FFmpeg." };
    case "done":
      return { kind: "done" };
    case "verifying":
      return { kind: "running", text: "Checking FFmpeg…", fraction: 1 };
    case "unpacking":
      return { kind: "running", text: "Setting up FFmpeg…", fraction: 1 };
    default: {
      const shown = percent(progress.done, progress.total);
      const text =
        shown === undefined
          ? `Downloading FFmpeg… ${megabytes(progress.done)}`
          : `Downloading FFmpeg… ${shown} %`;
      return { kind: "running", text, fraction: shown === undefined ? undefined : shown / 100 };
    }
  }
}

export class FfmpegGet {
  #sidecar: Sidecar;
  #changed: () => void;
  #listen: Promise<void> | undefined;
  #events: EventHost;
  #job: string | undefined;
  /** Told when FFmpeg is in place, so the file that needed it is tried again. */
  onReady: () => void = () => {};
  card: Card = { kind: "none" };

  constructor(sidecar: Sidecar, events: EventHost, changed: () => void) {
    this.#sidecar = sidecar;
    this.#events = events;
    this.#changed = changed;
  }

  #set(card: Card): void {
    this.card = card;
    this.#changed();
  }

  /** Asks whether FFmpeg is there, for a file that needed it: the card offers it if not. */
  async need(): Promise<void> {
    if (this.card.kind === "running") return;
    try {
      const status = (await this.#sidecar.call("bloom.ffmpeg.status", {})) as FfmpegStatus;
      if (status.found) this.#set({ kind: "none" });
      else if (status.getting) this.#follow(status.getting);
      else this.#set({ kind: status.canGet ? "offer" : "unavailable" });
    } catch {
      // Without an answer there is nothing to offer: the message the file gave stands.
      this.#set({ kind: "none" });
    }
  }

  /** The Get FFmpeg button, and Retry after a failure. */
  async get(): Promise<void> {
    this.#set({ kind: "running", text: "Downloading FFmpeg…", fraction: undefined });
    try {
      await this.#watch();
      const { jobId } = (await this.#sidecar.call("bloom.ffmpeg.get", {})) as { jobId: string };
      this.#job = jobId;
    } catch (error) {
      const message = error instanceof Error ? error.message : String(error);
      this.#set({ kind: "failed", message });
    }
  }

  #follow(job: string): void {
    this.#job = job;
    this.#set({ kind: "running", text: "Downloading FFmpeg…", fraction: undefined });
    this.#watch().catch(() => {});
  }

  #watch(): Promise<void> {
    this.#listen ??= subscribe(this.#events, PROGRESS_TOPIC, (payload) =>
      this.#progress(payload as FfmpegProgress),
    );
    return this.#listen;
  }

  #progress(progress: FfmpegProgress): void {
    // Progress of a job that began before this one (or in another window) isn't this card's.
    if (this.#job !== undefined && progress.jobId !== this.#job) return;
    this.#job ??= progress.jobId;
    const card = cardFor(progress);
    this.#set(card);
    if (card.kind === "done") {
      this.#job = undefined;
      this.onReady();
    } else if (card.kind === "failed") this.#job = undefined;
  }
}
