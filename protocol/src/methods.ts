// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Bloom contributors

/**
 * Bloom's sidecar methods and events. The JSON Schemas in `protocol/schema/` are the source of
 * truth; these types are kept in step with them by hand until generating them is worth it.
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

// The payloads below mirror `protocol/schema/bloom.json` by hand.

export interface OpenParams {
  root: string;
  filter?: Filter;
  nameFilter?: string;
}
export interface Section {
  path: string;
  count: number;
}
export interface OpenResult {
  indexId: string;
  sections: Section[];
  total: number;
}
export interface Item {
  id: string;
  section: string;
  name: string;
  kind: MediaKind;
  width?: number;
  height?: number;
  durationMs?: number;
  size: number;
  mtime: number;
}
export interface ItemsParams {
  indexId: string;
  from: number;
  count: number;
}
export interface ItemsResult {
  items: Item[];
}
export interface PositionParams {
  indexId: string;
  id: string;
}
export interface PositionResult {
  index: number;
}
export interface IndexProgress {
  indexId: string;
  found: number;
  done: boolean;
}
export interface IndexChanged {
  indexId: string;
  /** New items, and items whose file was written again. */
  added: Item[];
  removed: string[];
  renamed: { id: string; name: string }[];
}
/** View to view: the folders list asks the grid to show a section. */
export interface JumpEvent {
  section: string;
}
/** View to view: the grid tells the folders list what it's filtered by. */
export interface FilterEvent {
  filter: Filter;
  nameFilter: string;
}
export interface MediaParams {
  id: string;
}
export interface MediaResult {
  url: string;
}
/** `bloom.image`: a picture the webview can't show, decoded by Bloom (FR-20). */
export interface ImageParams {
  id: string;
  /** The longer side wanted; at most 2560. */
  maxSize?: number;
  /** The page of a multi-page TIFF, from 0. */
  page?: number;
}
export interface ImageResult {
  /** A `data:` URL of a WebP. */
  url: string;
  /** The file's pages: 1 for everything but a multi-page TIFF. */
  pages: number;
}
export interface PlayCaps {
  /** Types an element plays: `video/mp4; codecs="avc1.640028"` (`canPlayType`). */
  mime: string[];
  /** Types a SourceBuffer takes (`MediaSource.isTypeSupported`). */
  mse: string[];
}
export interface PlayParams {
  id: string;
  caps: PlayCaps;
  at?: number;
  audioTrack?: number;
  subtitle?: number;
}
export interface AudioTrack {
  id: number;
  codec: string;
  language?: string;
  title?: string;
  channels?: number;
  default: boolean;
}
export interface SubtitleTrack {
  id: number;
  codec: string;
  language?: string;
  title?: string;
  image: boolean;
}
export interface PlayResult {
  playId: string;
  plan: PlayPlan;
  /** Present for the direct plan. */
  url?: string;
  /** Present for the remux plan: fragmented MP4, pulled with `streams.read`. */
  streamId?: string;
  mime: string;
  durationMs?: number;
  tracks: { audio: AudioTrack[]; subtitles: SubtitleTrack[] };
}
export interface TracksParams {
  playId: string;
  audioTrack?: number;
  subtitle?: number;
}
/** FFmpeg has stopped; ask the next stream with `bloom.play.seek` from where the player is. */
export interface TracksResult {
  streamId?: string;
}
export interface SubtitlesParams {
  id: string;
  track: number;
}
export interface SubtitlesResult {
  vtt: string;
}
export interface SeekParams {
  playId: string;
  /** Seconds into the file. */
  at: number;
}
export interface SeekResult {
  /** A new stream from that time; the old one is closed. */
  streamId: string;
}
export interface StopParams {
  playId: string;
}
/** Published as `bloom.play.state` (topic `srctool.bloom.play.state`). */
export interface PlayState {
  playId: string;
  state: "starting" | "playing" | "stalled" | "ended" | "failed";
  quality?: "source" | "1080p" | "720p";
  error?: { code: "bloom-ffmpeg-failed" | "bloom-transcode-too-slow"; message: string };
}
export interface InfoParams {
  id: string;
}
export interface InfoResult {
  name: string;
  folder: string;
  size: number;
  width?: number;
  height?: number;
  durationMs?: number;
  codec?: string;
  created?: number;
  modified?: number;
}
export interface ThumbsParams {
  indexId: string;
  ids: string[];
  size: number;
}
export interface ThumbsResult {
  streamId: string;
}
export interface Thumb {
  id: string;
  /** Base64; absent when `error` is set. */
  webp?: string;
  error?: "bloom-thumb-decode-failed";
}
export interface ThumbsEvent {
  streamId: string;
  thumbs: Thumb[];
  done: boolean;
}

export interface FfmpegStatus {
  found: boolean;
  /** A command name on `PATH`, or a path inside Bloom's storage. */
  path?: string;
  version?: string;
  source?: "system" | "downloaded" | "setting";
  /** Hardware H.264 encoders that work on this machine. */
  hardware: string[];
  tooOld?: boolean;
  /** A pinned build exists for this OS and CPU. */
  canGet?: boolean;
  /** The id of a download under way. */
  getting?: string;
}
export interface FfmpegGetResult {
  jobId: string;
}
/** Published as `bloom.ffmpeg.progress` (topic `srctool.bloom.ffmpeg.progress`). */
export interface FfmpegProgress {
  jobId: string;
  done: number;
  total: number;
  state: "running" | "verifying" | "unpacking" | "done" | "failed";
  error?: { code: "bloom-ffmpeg-failed"; message: string };
}
