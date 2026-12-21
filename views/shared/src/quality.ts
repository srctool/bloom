// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Bloom contributors

/**
 * The quality chip over the video controls (UI B8, FR-16, NFR-8): shown while a file is being
 * transcoded, so a picture that dropped to 1080p or 720p because the machine couldn't keep up
 * says so. `bloom.play.state` carries the quality of a transcode and nothing for a remux or a
 * direct play, which have no chip.
 */
import type { PlayState } from "@srctool/bloom-protocol";

export type Quality = NonNullable<PlayState["quality"]>;

export interface Chip {
  label: string;
  /** What hovering says. */
  title: string;
  /** The picture is smaller than the file's: the chip is drawn as a warning. */
  lowered: boolean;
}

const CHIPS: Record<Quality, Chip> = {
  source: { label: "Source", title: "Converted at the file's own size", lowered: false },
  "1080p": {
    label: "1080p",
    title: "Converted at 1080p: this computer can't convert it any faster",
    lowered: true,
  },
  "720p": {
    label: "720p",
    title: "Converted at 720p: this computer can't convert it any faster",
    lowered: true,
  },
};

/** The chip for a state's quality, or none when it has no quality (not a transcode). */
export function chipFor(quality: string | undefined): Chip | null {
  return quality !== undefined && Object.hasOwn(CHIPS, quality) ? CHIPS[quality as Quality] : null;
}

/**
 * What the viewer does with a state about a transcode that stepped down: the stream has ended on
 * purpose, so it asks for the picture again from where it is. `true` when `next` is that step
 * (a `starting` that follows a `playing`, with a quality that is lower than before).
 */
export function steppedDown(previous: PlayState | undefined, next: PlayState): boolean {
  if (previous?.state !== "playing" || next.state !== "starting") return false;
  const order: Array<string | undefined> = ["source", "1080p", "720p"];
  const [was, now] = [previous.quality, next.quality].map((q) => order.indexOf(q));
  return was !== undefined && now !== undefined && was >= 0 && now > was;
}
