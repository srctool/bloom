// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Bloom contributors

/** What the video player decides without a screen (FR-9). */

export const SPEEDS: readonly number[] = [0.25, 0.5, 1, 1.25, 1.5, 2];

/** The speeds to offer; the webview's own menu may have set one that isn't in the list. */
export function speeds(current: number): readonly number[] {
  return SPEEDS.includes(current) ? SPEEDS : [...SPEEDS, current].sort((a, b) => a - b);
}

/** Kinds that play: both go through `bloom.play` and the one control bar (FR-9, FR-18). */
export function plays(kind: string | undefined): boolean {
  return kind === "video" || kind === "audio";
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

/** A time as a player shows it: `0:07`, `12:03` or `1:02:03`; nothing known shows as `0:00`. */
export function clock(seconds: number): string {
  const total = Number.isFinite(seconds) && seconds > 0 ? Math.floor(seconds) : 0;
  const hours = Math.floor(total / 3600);
  const minutes = Math.floor((total % 3600) / 60);
  const rest = String(total % 60).padStart(2, "0");
  return hours ? `${hours}:${String(minutes).padStart(2, "0")}:${rest}` : `${minutes}:${rest}`;
}

/** Where the scrub bar's value (0 to 1) puts the video; before the length is known, at the start. */
export function scrubTime(fraction: number, duration: number): number {
  if (!Number.isFinite(duration) || duration <= 0) return 0;
  return Math.min(Math.max(fraction, 0), 1) * duration;
}

/** The scrub bar's value, 0 to 1. */
export function scrubFraction(time: number, duration: number): number {
  if (!Number.isFinite(duration) || duration <= 0) return 0;
  return Math.min(Math.max(time / duration, 0), 1);
}

/** What the volume button shows: muted (or at zero), low or high. */
export function volumeLevel(volume: number, muted: boolean): "muted" | "low" | "high" {
  if (muted || volume <= 0) return "muted";
  return volume < 0.5 ? "low" : "high";
}

/** Whether the webview can float this video in its own window. */
export function canFloat(
  doc: { pictureInPictureEnabled?: boolean },
  video: { disablePictureInPicture?: boolean; requestPictureInPicture?: unknown },
): boolean {
  return (
    doc.pictureInPictureEnabled === true &&
    video.disablePictureInPicture !== true &&
    typeof video.requestPictureInPicture === "function"
  );
}

/**
 * How far the carousel moves when a video ends, or `undefined` for staying: only with the Videos
 * filter, with Loop off, and not past the last of the filtered items (no wrap-around). Everything
 * else (All, Images, Loop, the end of the list) leaves a finished video where it is (FR-9, #96).
 */
export function advanceAfterEnd(
  filter: string,
  loop: boolean,
  position: number,
  total: number,
): 1 | undefined {
  if (filter !== "videos" || loop) return undefined;
  return position < total - 1 ? 1 : undefined;
}

/**
 * Whether a press on the stage starts a pan. A press that begins on a control must not: the stage
 * would capture the pointer, and the release and the click would go to the stage instead of the
 * button (#109). `path` is the tag names from the pressed element outwards, shadow trees
 * included, as `composedPath()` gives them: the video bar is `bloom-controls`, so the press seen
 * from the stage names the bar and not the button inside it.
 */
export function startsPan(button: number, path: readonly string[]): boolean {
  if (button !== 0) return false;
  return !path.some((tag) =>
    ["button", "video", "bloom-controls", "input"].includes(tag.toLowerCase()),
  );
}
