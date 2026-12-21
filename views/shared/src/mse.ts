// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Bloom contributors

/**
 * What a Media Source Extensions buffer needs decided without a screen (FR-9, FR-16): the queue
 * of chunks waiting for a `SourceBuffer` that takes one append at a time, back-pressure towards
 * the stream, trimming what was played, what a seek means, and the end of the stream.
 *
 * The controller only knows the small parts of `MediaSource` and `SourceBuffer` it uses, so the
 * tests give it fakes. Whether a real webview (WebKit, WebView2, WebKitGTK) behaves the same is
 * checked by hand in the host (Q7).
 */

export interface RangesLike {
  readonly length: number;
  start(index: number): number;
  end(index: number): number;
}

export interface BufferLike {
  readonly updating: boolean;
  readonly buffered: RangesLike;
  timestampOffset: number;
  appendBuffer(data: Uint8Array): void;
  remove(start: number, end: number): void;
  abort(): void;
  addEventListener(type: "updateend" | "error", listener: () => void): void;
}

export interface SourceLike {
  readonly readyState: "closed" | "open" | "ended";
  endOfStream(): void;
}

/** Seconds kept behind the playhead; what is older is removed. */
export const KEEP_BEHIND_S = 30;
/** Seconds the stream may run ahead of the playhead before it is made to wait. */
export const KEEP_AHEAD_S = 90;
/** Bytes that may wait for the buffer before the stream is made to wait. */
export const MAX_QUEUED = 4 * 1024 * 1024;
/** A time this far past the buffered end is waited for rather than restarted: it's about to arrive. */
export const NEAR_S = 3;

export type Seek =
  /** The picture is already there: the element finds it by itself. */
  | "buffered"
  /** The stream is running towards it, close by: wait. */
  | "wait"
  /** Neither: ask for a new stream from that time (`bloom.play.seek`). */
  | "restart";

/** The ranges as `[start, end]` pairs. */
export function rangesOf(ranges: RangesLike): Array<[number, number]> {
  const pairs: Array<[number, number]> = [];
  for (let i = 0; i < ranges.length; i++) pairs.push([ranges.start(i), ranges.end(i)]);
  return pairs;
}

/**
 * What a seek to `time` means for what is buffered. `streaming` is whether the current stream
 * still delivers (not ended), since only then is waiting for data right.
 */
export function seekDecision(time: number, ranges: RangesLike, streaming: boolean): Seek {
  const pairs = rangesOf(ranges);
  for (const [start, end] of pairs) {
    if (time >= start && time < end) return "buffered";
  }
  const last = pairs.at(-1);
  if (streaming && last && time >= last[1] && time - last[1] <= NEAR_S) return "wait";
  return "restart";
}

type Op =
  | { kind: "append"; data: Uint8Array }
  | { kind: "remove"; start: number; end: number }
  | { kind: "offset"; seconds: number; done: () => void }
  | { kind: "end" };

export interface Options {
  /** The element's current time. */
  now: () => number;
  /** The buffer can't go on: the player shows its error state. */
  failed: (reason: string) => void;
  maxQueued?: number;
  keepBehind?: number;
  keepAhead?: number;
}

function isQuota(error: unknown): boolean {
  return (
    typeof error === "object" &&
    error !== null &&
    "name" in error &&
    (error.name === "QuotaExceededError" || error.name === "QuotaExceeded")
  );
}

export class MseController {
  readonly #source: SourceLike;
  readonly #buffer: BufferLike;
  readonly #opts: Required<Options>;
  #ops: Op[] = [];
  #queued = 0;
  /** An operation was given to the buffer and its `updateend` hasn't come. */
  #busy = false;
  #ended = false;
  #dead = false;
  /** Quota errors in a row; one is answered by making room, a second one is a failure. */
  #quota = 0;
  #waiting: Array<() => void> = [];

  constructor(source: SourceLike, buffer: BufferLike, opts: Options) {
    this.#source = source;
    this.#buffer = buffer;
    this.#opts = {
      maxQueued: MAX_QUEUED,
      keepBehind: KEEP_BEHIND_S,
      keepAhead: KEEP_AHEAD_S,
      ...opts,
    };
    buffer.addEventListener("updateend", () => this.#settled());
    buffer.addEventListener("error", () => this.#fail("The video's buffer reported an error."));
  }

  get queued(): number {
    return this.#queued;
  }

  get failed(): boolean {
    return this.#dead;
  }

  /** `false` once `end()` was called and until the next `restart()`: no more data is expected. */
  get streaming(): boolean {
    return !this.#ended;
  }

  /** Appends are made in the order given, one at a time. */
  append(data: Uint8Array): void {
    if (this.#dead || this.#ended || data.length === 0) return;
    this.#ops.push({ kind: "append", data });
    this.#queued += data.length;
    this.#pump();
  }

  /** No more chunks: the source is ended once everything queued is in the buffer. */
  end(): void {
    if (this.#dead || this.#ended) return;
    this.#ended = true;
    this.#ops.push({ kind: "end" });
    this.#pump();
  }

  /**
   * Resolves when the stream may be read again: little is waiting for the buffer and the picture
   * isn't far ahead of the playhead. Called again with `tick()` as playback goes on.
   */
  ready(): Promise<void> {
    if (this.#dead || this.#roomy()) return Promise.resolve();
    return new Promise((resolve) => this.#waiting.push(resolve));
  }

  /** Playback moved: trims what is behind and lets a waiting stream go on. */
  tick(): void {
    if (this.#dead) return;
    this.#trim();
    this.#pump();
    this.#release();
  }

  seek(time: number): Seek {
    return seekDecision(time, this.#buffer.buffered, !this.#ended);
  }

  /**
   * A new stream starts at `at` seconds: what was queued and buffered is dropped, and its time
   * stamps (which FFmpeg starts at zero) are moved to `at`. Resolves when the buffer is ready.
   */
  restart(at: number): Promise<void> {
    if (this.#dead) return Promise.resolve();
    this.#ops = [];
    this.#queued = 0;
    this.#ended = false;
    this.#quota = 0;
    if (this.#buffer.updating) {
      try {
        this.#buffer.abort();
        // A real abort also fires updateend; the buffer's own `updating` still guards the pump.
        this.#busy = false;
      } catch {
        // An append already over; the remove below follows its updateend.
      }
    }
    return new Promise((resolve) => {
      this.#ops.push({ kind: "remove", start: 0, end: Number.MAX_SAFE_INTEGER });
      this.#ops.push({ kind: "offset", seconds: at, done: resolve });
      this.#release();
      this.#pump();
    });
  }

  #roomy(): boolean {
    if (this.#queued >= this.#opts.maxQueued) return false;
    const ahead = this.#aheadOf(this.#opts.now());
    return ahead < this.#opts.keepAhead;
  }

  /** Seconds buffered beyond `time` in the range that holds it. */
  #aheadOf(time: number): number {
    const ranges = this.#buffer.buffered;
    for (let i = 0; i < ranges.length; i++) {
      if (time >= ranges.start(i) && time <= ranges.end(i)) return ranges.end(i) - time;
    }
    return 0;
  }

  #release(): void {
    if (this.#waiting.length === 0 || !(this.#dead || this.#roomy())) return;
    const waiting = this.#waiting;
    this.#waiting = [];
    for (const resolve of waiting) resolve();
  }

  #trim(): void {
    const before = this.#opts.now() - this.#opts.keepBehind;
    if (before <= 0 || this.#ops.some((op) => op.kind === "remove")) return;
    const ranges = this.#buffer.buffered;
    if (ranges.length === 0 || ranges.start(0) >= before) return;
    // Only up to the range that holds the playhead, so a gap in front of it isn't touched.
    this.#ops.unshift({ kind: "remove", start: 0, end: before });
  }

  #settled(): void {
    this.#busy = false;
    this.#quota = 0;
    this.#trim();
    this.#pump();
    this.#release();
  }

  #pump(): void {
    if (this.#dead || this.#busy || this.#buffer.updating) return;
    const op = this.#ops.shift();
    if (!op) return;
    switch (op.kind) {
      case "append":
        this.#queued -= op.data.length;
        try {
          this.#buffer.appendBuffer(op.data);
          this.#busy = true;
        } catch (error) {
          this.#refused(op, error);
        }
        return;
      case "remove":
        try {
          this.#buffer.remove(op.start, op.end);
          this.#busy = true;
        } catch (error) {
          this.#fail(`The video's buffer couldn't be trimmed: ${String(error)}`);
        }
        return;
      case "offset":
        this.#buffer.timestampOffset = op.seconds;
        op.done();
        this.#pump();
        return;
      case "end":
        if (this.#source.readyState === "open") {
          try {
            this.#source.endOfStream();
          } catch (error) {
            this.#fail(`The video couldn't be ended: ${String(error)}`);
          }
        }
        this.#pump();
        this.#release();
    }
  }

  /** The buffer refused a chunk. A full one is made room in once; anything else is a failure. */
  #refused(op: Op & { kind: "append" }, error: unknown): void {
    if (!isQuota(error)) {
      this.#fail(`The video's buffer refused data: ${String(error)}`);
      return;
    }
    const before = this.#opts.now() - 1;
    const ranges = this.#buffer.buffered;
    const room = before > 0 && ranges.length > 0 && ranges.start(0) < before;
    if (this.#quota > 0 || !room) {
      this.#fail("The video doesn't fit in the webview's buffer.");
      return;
    }
    this.#quota++;
    // Back at the front, behind the removal of what was already played.
    this.#queued += op.data.length;
    this.#ops.unshift({ kind: "remove", start: 0, end: before }, op);
    this.#pump();
  }

  #fail(reason: string): void {
    if (this.#dead) return;
    this.#dead = true;
    this.#ops = [];
    this.#queued = 0;
    this.#release();
    this.#opts.failed(reason);
  }
}
