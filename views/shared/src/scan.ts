// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Bloom contributors

import type { FolderState } from "./folder.js";

/**
 * The text of the loading screen shown while the folder is first scanned (#69 B), or `undefined`
 * when the media should show. The walk doesn't know how many files there are before it ends, so
 * the screen counts what was found instead of showing "n of total".
 *
 * `loaded` is true once a scan has finished: later filters and changes on disk show the media
 * straight away and never bring the screen back.
 */
export function scanMessage(folder: FolderState | undefined, loaded: boolean): string | undefined {
  if (loaded || folder?.kind === "ready" || folder?.kind === "failed") return undefined;
  if (!folder) return "Connecting to Croft…";
  const { total } = folder;
  return total === 0 ? "Scanning…" : `Scanning… ${total.toLocaleString("en-US")} found`;
}
