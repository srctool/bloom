// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Bloom contributors

export { connectView, type ViewClient } from "@srctool/sprout";
/** What Bloom's views share: the connection to Croft and the way to the sidecar. */
export { Arrival } from "./arrival.js";
export { Carousel, type StripEntry } from "./carousel.js";
export { type EventHost, subscribe } from "./events.js";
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
  onFilter,
  sendFilter,
} from "./filter.js";
export {
  CHANGED_TOPIC,
  type FolderState,
  type Following,
  followFolder,
  PROGRESS_TOPIC,
} from "./folder.js";
export { bytes, duration, type Info, ItemInfo, infoRows, type Played } from "./info.js";
export { folderName, JUMP_TOPIC, jumpTarget, onJump, sendJump } from "./jump.js";
export {
  columnsFor,
  type Direction,
  layout,
  move,
  positionsIn,
  type Row,
  rowOf,
  sectionOf,
  TILE_SIZES,
} from "./layout.js";
export { cannotShow, keptByControl, SPEEDS, speeds, togglePlay } from "./playback.js";
export { commandSidecar, fakeSidecar, type Host, type Sidecar } from "./sidecar.js";
export { around, KEEP_URLS, type Media, MediaUrls } from "./slides.js";
export {
  type Show,
  THUMBS_TOPIC,
  type ThumbLoader,
  type ThumbStream,
  thumbLoader,
} from "./thumbs.js";
export { GridWindow, KEEP_THUMBS } from "./window.js";
export {
  CAROUSEL_LAYOUT,
  GRID_LAYOUT,
  type LayoutHost,
  onLayout,
  type Place,
  showLayout,
} from "./workbench.js";
export { fitted, MAX_SCALE, panned, type Size, type Zoom, zoomed } from "./zoom.js";
