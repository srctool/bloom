// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Bloom contributors

export type { FfmpegProgress, FfmpegStatus, PlayState } from "@srctool/bloom-protocol";
export { connectView, type ViewClient } from "@srctool/sprout";
export { APPEND_TYPES, collectCaps, PLAY_TYPES, webviewCaps } from "./caps.js";
export { Carousel, type StripEntry } from "./carousel.js";
export { type Crumb, crumbs } from "./crumbs.js";
/** What Bloom's views share: the connection to Croft and the way to the sidecar. */
export { mayHavePages, needsDecoder } from "./decoded.js";
export {
  clampWidth,
  INFO_WIDTH,
  isInfoShortcut,
  isTreeShortcut,
  NARROW_PX,
  PEEK_CLOSE_MS,
  PEEK_OPEN_MS,
  restoredTree,
  TREE_WIDTH,
  TreeDock,
  type TreeState,
} from "./dock.js";
export { type EventHost, subscribe } from "./events.js";
export {
  type Card,
  cardFor,
  FfmpegGet,
  PROGRESS_TOPIC as FFMPEG_PROGRESS_TOPIC,
  percent,
} from "./ffmpegget.js";
export {
  copyPath,
  type FileRef,
  fileUri,
  nameProblem,
  relativePath,
  rename,
  trash,
} from "./files.js";
export {
  EVERYTHING,
  emptyMessage,
  FILTER_TOPIC,
  type FilterEvent,
  onFilter,
  SHOWS,
  sendFilter,
} from "./filter.js";
export {
  CHANGED_TOPIC,
  type FolderState,
  type Following,
  followFolder,
  PROGRESS_TOPIC,
} from "./folder.js";
export {
  type Address,
  FRAMES_AT_ONCE,
  type Frame,
  type Grab,
  KEEP_FRAMES,
  VideoFrames,
} from "./frames.js";
export * from "./fullscreen.js";
export { type Clock, centreFor, easeOut, GLIDE_MS, Glider } from "./glide.js";
export {
  type HostImages,
  hostImages,
  type ImageHost,
  type ImageSize,
  type Made,
  PENDING_MS,
} from "./hostimages.js";
export { bytes, duration, type Info, ItemInfo, infoRows, type Played } from "./info.js";
export {
  folderName,
  JUMP_TOPIC,
  jumpTarget,
  onJump,
  sendJump,
} from "./jump.js";
export {
  columnsFor,
  type Direction,
  flatLayout,
  layout,
  move,
  positionsIn,
  type Row,
  rowOf,
  sectionOf,
  stepSize,
  TILE_SIZES,
  tileEdge,
} from "./layout.js";
export {
  CAROUSEL,
  GRID,
  type Handoff,
  LayoutEvents,
  type Plan,
  planHandoff,
  readHandoff,
  readLayout,
  sameQuery,
  switchTo,
} from "./layouts.js";
export { loadingLabel, waitingForImage } from "./loading.js";
export {
  type BufferLike,
  KEEP_AHEAD_S,
  KEEP_BEHIND_S,
  MseController,
  type RangesLike,
  type Seek,
  seekDecision,
} from "./mse.js";
export {
  type MediaSourceLike,
  MsePlayer,
  type Platform,
  type PlayerHost,
  type Stream,
  type VideoLike,
  webviewPlatform,
} from "./mseplayer.js";
export { locate, openWith, parseFileUri, type Run, reveal } from "./opener.js";
export {
  advanceAfterEnd,
  canFloat,
  cannotShow,
  clock,
  keptByControl,
  plays,
  SPEEDS,
  scrubFraction,
  scrubTime,
  speeds,
  startsPan,
  togglePlay,
  volumeLevel,
} from "./playback.js";
export {
  KEEP_READY,
  type Loading,
  PRELOAD_EACH_SIDE,
  PRELOADS_AT_ONCE,
  Preloader,
  type Start,
} from "./preload.js";
export { type Chip, chipFor, type Quality, steppedDown } from "./quality.js";
export { scanMessage } from "./scan.js";
export { type Scoped, type ScopedSidecar, scoped, scopedSidecar } from "./scope.js";
export { fakeSidecar, type Host, hostSidecar, type Sidecar } from "./sidecar.js";
export { around, KEEP_URLS, type Media, MediaUrls } from "./slides.js";
export { hostStreams, PLAY_STATE_TOPIC, type StreamHost } from "./streamhost.js";
export { pull, type Read, type ReadResult, type Sink } from "./streampull.js";
export { inView, type Range, scrollFor } from "./strip.js";
export { applyTheme, followTheme, schemeOf } from "./theme.js";
export { KEEP_THUMBS, ThumbCache } from "./thumbcache.js";
export {
  type Show,
  THUMBS_TOPIC,
  type ThumbLoader,
  type ThumbStream,
  thumbLoader,
} from "./thumbs.js";
export {
  audioOf,
  type CaptionRun,
  type Change,
  type Cue,
  changeFor,
  cuesAt,
  defaultAudio,
  nextId,
  nextSubtitle,
  parseVtt,
  runs,
  subtitleOf,
  type TrackChoice,
  type Tracks,
  trackLabel,
} from "./tracks.js";
export { type FolderNode, folderTree } from "./tree.js";
export { GridWindow } from "./window.js";
export { fitted, MAX_SCALE, panned, type Size, type Zoom, zoomed } from "./zoom.js";
