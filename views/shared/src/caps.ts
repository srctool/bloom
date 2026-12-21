// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Bloom contributors

/**
 * What this webview can play, as `bloom.play` wants it (FR-16, BL-5): which media types an
 * element plays by itself (`canPlayType`) and which a Media Source Extensions buffer takes
 * (`MediaSource.isTypeSupported`). The sidecar picks direct, remux or transcode from these and
 * from what `ffprobe` finds, so each entry names a container and one codec, which the sidecar
 * matches by codec family (`avc1`, `mp4a.40`, …).
 */
import type { PlayCaps } from "@srctool/bloom-protocol";

// One representative of each codec family; a webview that plays H.264 High Level 4.0 plays the
// family, and the sidecar knows the 10-bit and 4:2:2 profiles webviews refuse.
const H264 = "avc1.640028";
const HEVC = "hvc1.1.6.L120.B0";
const AV1 = "av01.0.08M.08";
const VP9 = "vp09.00.10.08";
const AAC = "mp4a.40.2";

/** Types an element may play: a container with one codec, or a bare type that names its codec. */
export const PLAY_TYPES: readonly string[] = [
  ...[H264, HEVC, AV1, VP9, AAC, "flac", "opus", "ac-3", "ec-3"].map(
    (codec) => `video/mp4; codecs="${codec}"`,
  ),
  ...[H264, HEVC, AAC].map((codec) => `video/quicktime; codecs="${codec}"`),
  ...["vp8", VP9, AV1, "opus", "vorbis"].map((codec) => `video/webm; codecs="${codec}"`),
  ...[H264, HEVC, VP9, AV1, AAC, "opus", "vorbis", "flac", "ac-3", "ec-3"].map(
    (codec) => `video/x-matroska; codecs="${codec}"`,
  ),
  ...["theora", "vorbis", "opus"].map((codec) => `video/ogg; codecs="${codec}"`),
  ...[AAC, "flac", "opus"].map((codec) => `audio/mp4; codecs="${codec}"`),
  ...["opus", "vorbis"].map((codec) => `audio/webm; codecs="${codec}"`),
  ...["opus", "vorbis", "flac"].map((codec) => `audio/ogg; codecs="${codec}"`),
  "audio/mpeg",
  "audio/flac",
  "audio/wav",
];

/** Types a buffer may be given: what a remux copies and a transcode makes, in fragmented MP4. */
export const APPEND_TYPES: readonly string[] = [
  ...[H264, HEVC, AV1, VP9, AAC, "opus", "flac", "ac-3", "ec-3"].map(
    (codec) => `video/mp4; codecs="${codec}"`,
  ),
  ...[AAC, "opus", "flac"].map((codec) => `audio/mp4; codecs="${codec}"`),
];

/**
 * The types of `PLAY_TYPES` and `APPEND_TYPES` that the two checks accept. Without Media Source
 * Extensions (`appends` undefined) nothing can be remuxed or transcoded.
 */
export function collectCaps(
  plays: (type: string) => boolean,
  appends: ((type: string) => boolean) | undefined,
): PlayCaps {
  return {
    mime: PLAY_TYPES.filter((type) => plays(type)),
    mse: appends ? APPEND_TYPES.filter((type) => appends(type)) : [],
  };
}

let known: PlayCaps | undefined;

/**
 * What this webview reports, asked once. `undefined` outside a page (a test), where nothing is
 * played and `bloom.media` stays the way to an address.
 */
export function webviewCaps(): PlayCaps | undefined {
  if (typeof document === "undefined") return undefined;
  known ??= collectCaps(
    // `canPlayType` answers "", "maybe" or "probably".
    (type) => document.createElement("video").canPlayType(type) !== "",
    typeof MediaSource === "undefined" ? undefined : (type) => MediaSource.isTypeSupported(type),
  );
  return known;
}
