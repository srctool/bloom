// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Bloom contributors

/** The gallery view: connects the grid to Croft and the sidecar. */
import {
  commandSidecar,
  connectView,
  followFolder,
  GridWindow,
  onJump,
  thumbLoader,
} from "@srctool/bloom-shared";

import type { GridState, ShownDetail } from "./gallery.js";
import "./gallery.js";

document.body.style.margin = "0";
const gallery = document.createElement("bloom-gallery");
document.body.append(gallery);

const croft = connectView();

// Collapsed sections and the tile size are the view's state, which the host keeps (FR-5).
let saved: GridState | undefined;
croft.handle("lifecycle.saveState", () => ({ state: { ...gallery.remembered } }));
croft.handle("lifecycle.restoreState", (params) => {
  saved = (params as { state: GridState }).state;
  gallery.restore(saved);
  return null;
});

croft.ready.then(async () => {
  const sidecar = commandSidecar(croft);
  const grid = new GridWindow(sidecar, await thumbLoader(croft, sidecar), () => gallery.refresh());
  gallery.tiles = grid;
  gallery.addEventListener("bloom-shown", (event) => {
    const { visible, margin, size } = (event as CustomEvent<ShownDetail>).detail;
    grid.show(visible, margin, size).catch((error: unknown) => console.error(error));
  });

  await onJump(croft, (section) => {
    gallery.jump(section).catch((error: unknown) => console.error(error));
  });

  let total = -1;
  await followFolder(croft, sidecar, (folder) => {
    gallery.folder = folder;
    if (folder.kind === "failed") return;
    grid.open(folder.indexId);
    // New files shift the positions after them.
    if (folder.total !== total) {
      total = folder.total;
      grid.moved();
      gallery.invalidate();
    }
  });
});
