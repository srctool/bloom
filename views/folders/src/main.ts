// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Bloom contributors

/** The folders view: lists the open folder's sections and sends the grid to the one chosen. */
import {
  connectView,
  followFolder,
  followTheme,
  hostSidecar,
  onFilter,
  sendJump,
} from "@srctool/bloom-shared";

import type { JumpDetail } from "./folders.js";
import "./folders.js";

document.body.style.margin = "0";
document.body.style.background = "var(--camo-color-surface-container-low, Canvas)";
document.body.style.color = "var(--camo-color-on-surface, CanvasText)";
const folders = document.createElement("bloom-folders");
document.body.append(folders);

const croft = connectView();

croft.ready.then(async ({ theme }) => {
  await followTheme(croft, document.documentElement.style, theme);
  croft.request("projects.active").then(
    (answer) => {
      folders.root = (answer as { project?: { name?: string } } | null)?.project?.name ?? "";
    },
    (error: unknown) => console.error(error),
  );
  folders.addEventListener("bloom-jump", (event) => {
    const { section } = (event as CustomEvent<JumpDetail>).detail;
    sendJump(croft, section).catch((error: unknown) => console.error(error));
  });
  // The same folder as the grid's, so the sidecar answers both from one index.
  const following = followFolder(croft, hostSidecar(croft), (folder) => {
    folders.folder = folder;
  });
  await onFilter(croft, (query) => {
    folders.query = query;
    following.then((folder) => folder.query(query)).catch((error: unknown) => console.error(error));
  });
});
