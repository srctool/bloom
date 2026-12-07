// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Bloom contributors

/** What Bloom's views share: the connection to Croft and the way to the sidecar. */
export { connectView, type ViewClient } from "@srctool/sprout";
export { type EventHost, subscribe } from "./events.js";
export {
  EVERYTHING,
  emptyMessage,
  FILTER_TOPIC,
  onFilter,
  sendFilter,
} from "./filter.js";
export { type FolderState, type Following, followFolder, PROGRESS_TOPIC } from "./folder.js";
export { folderName, JUMP_TOPIC, jumpTarget, onJump, sendJump } from "./jump.js";
export {
  columnsFor,
  type Direction,
  layout,
  move,
  positionsIn,
  type Row,
  rowOf,
  TILE_SIZES,
} from "./layout.js";
export { commandSidecar, fakeSidecar, type Host, type Sidecar } from "./sidecar.js";
export {
  type Show,
  THUMBS_TOPIC,
  type ThumbLoader,
  type ThumbStream,
  thumbLoader,
} from "./thumbs.js";
export { GridWindow, KEEP_THUMBS } from "./window.js";
