// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Bloom contributors

/** What the video player decides without a screen (FR-9). */

export const SPEEDS: readonly number[] = [0.25, 0.5, 1, 1.25, 1.5, 2];

/** The speeds to offer; the webview's own menu may have set one that isn't in the list. */
export function speeds(current: number): readonly number[] {
  return SPEEDS.includes(current) ? SPEEDS : [...SPEEDS, current].sort((a, b) => a - b);
}

export interface Playable {
  readonly paused: boolean;
  readonly ended: boolean;
  play(): Promise<void>;
  pause(): void;
}

export function togglePlay(video: Playable): void {
  // A refusal also reaches the element as an error event, which is what the user is told about.
  if (video.paused || video.ended) video.play().catch(() => {});
  else video.pause();
}

/**
 * A webview that can decode a file's sound but not its picture loads it without any size: for the
 * user that is a format it can't play.
 */
export function cannotShow(video: { videoWidth: number; videoHeight: number }): boolean {
  return video.videoWidth === 0 || video.videoHeight === 0;
}

/** Whether the focused control keeps `key` for itself, instead of the carousel taking it. */
export function keptByControl(key: string, tag: string): boolean {
  if (key === "Escape") return false;
  if (tag === "SELECT" || tag === "INPUT") return true;
  return tag === "BUTTON" && (key === " " || key === "Enter");
}
