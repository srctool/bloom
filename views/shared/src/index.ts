// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Bloom contributors

/** What Bloom's views share: the connection to Croft and the way to the sidecar. */
export { connectView, type ViewClient } from "@srctool/sprout";
export { type EventHost, subscribe } from "./events.js";
export { type FolderState, followFolder, PROGRESS_TOPIC } from "./folder.js";
export { commandSidecar, fakeSidecar, type Host, type Sidecar } from "./sidecar.js";
export {
  type Show,
  THUMBS_TOPIC,
  type ThumbLoader,
  type ThumbStream,
  thumbLoader,
} from "./thumbs.js";
