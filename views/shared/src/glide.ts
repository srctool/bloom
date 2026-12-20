// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Bloom contributors

/**
 * The filmstrip's glide (FR-8, NFR-4, #92): when the shown item changes the strip eases to keep it
 * in the middle, as Finder's does. A new target while it moves starts from where it is and
 * doesn't wait for the last one, so holding an arrow key follows the latest item and queues
 * nothing. With reduced motion it jumps.
 */

/** How long one glide takes, in milliseconds. */
export const GLIDE_MS = 220;

/** Where the strip scrolls to so `position` is in the middle, kept inside the strip's ends. */
export function centreFor(position: number, width: number, cell: number, total: number): number {
  const middle = position * cell - (width - cell) / 2;
  const end = Math.max(0, total * cell - width);
  return Math.min(Math.max(0, middle), end);
}

/** Fast at first, slow at the end: 0 to 1 in, 0 to 1 out. */
export function easeOut(t: number): number {
  const left = 1 - Math.min(Math.max(t, 0), 1);
  return 1 - left * left * left;
}

/** What `Glider` needs from the page, so it can run without one. */
export interface Clock {
  /** Calls `run` with the time on the next frame; returns what `cancel` needs. */
  frame(run: (now: number) => void): number;
  cancel(handle: number): void;
}

export class Glider {
  #read: () => number;
  #write: (x: number) => void;
  #clock: Clock;
  #reduced: () => boolean;
  #from = 0;
  #to = 0;
  #start: number | undefined;
  #handle: number | undefined;

  constructor(
    read: () => number,
    write: (x: number) => void,
    clock: Clock,
    reduced: () => boolean,
  ) {
    this.#read = read;
    this.#write = write;
    this.#clock = clock;
    this.#reduced = reduced;
  }

  get moving(): boolean {
    return this.#handle !== undefined;
  }

  /** Glides to `x`, from wherever the strip is now; or jumps when asked to or when motion is reduced. */
  to(x: number, jump = false): void {
    if (jump || this.#reduced()) {
      this.stop();
      this.#write(x);
      return;
    }
    this.#from = this.#read();
    this.#to = x;
    this.#start = undefined;
    if (this.#handle === undefined) this.#handle = this.#clock.frame(this.#tick);
  }

  /** Stops where it is, for a hand that takes over the strip. */
  stop(): void {
    if (this.#handle !== undefined) this.#clock.cancel(this.#handle);
    this.#handle = undefined;
  }

  readonly #tick = (now: number) => {
    this.#start ??= now;
    const t = (now - this.#start) / GLIDE_MS;
    this.#write(this.#from + (this.#to - this.#from) * easeOut(t));
    this.#handle = t < 1 ? this.#clock.frame(this.#tick) : undefined;
  };
}
