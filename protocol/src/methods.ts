// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Bloom contributors

/**
 * Bloom's sidecar methods and events. The JSON Schemas in `protocol/schema/` are the source of
 * truth; these types are generated from them once Croft's plugin API v0 schemas exist (Croft L0-3).
 * Spec: docs/design/03 - Protocol.md
 */

export type MediaKind = "image" | "video" | "audio";
export type Filter = "all" | "images" | "videos" | "audio";
export type PlayPlan = "direct" | "remux" | "transcode";

export const METHODS = [
  "bloom.open",
  "bloom.items",
  "bloom.thumbs",
  "bloom.thumbs.cancel",
  "bloom.media",
  "bloom.info",
  "bloom.position",
  "bloom.play",
  "bloom.play.seek",
  "bloom.play.tracks",
  "bloom.play.stop",
  "bloom.subtitles",
  "bloom.image",
  "bloom.ffmpeg.status",
  "bloom.ffmpeg.get",
  "bloom.ffmpeg.remove",
] as const;

export type Method = (typeof METHODS)[number];
