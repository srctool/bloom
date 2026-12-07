// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Bloom contributors

/** The folders view: lists the open folder's sections and sends the grid to the one chosen. */
import { commandSidecar, connectView, followFolder, sendJump } from "@srctool/bloom-shared";

import type { JumpDetail } from "./folders.js";
import "./folders.js";

document.body.style.margin = "0";
const folders = document.createElement("bloom-folders");
document.body.append(folders);

const croft = connectView();

croft.ready.then(async () => {
  folders.addEventListener("bloom-jump", (event) => {
    const { section } = (event as CustomEvent<JumpDetail>).detail;
    sendJump(croft, section).catch((error: unknown) => console.error(error));
  });
  // The same folder as the grid's, so the sidecar answers both from one index.
  await followFolder(croft, commandSidecar(croft), (folder) => {
    folders.folder = folder;
  });
});
