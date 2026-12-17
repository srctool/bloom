// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Bloom contributors

import type { FilterEvent, PositionResult } from "@srctool/bloom-protocol";
/** The gallery view: connects the grid to Croft and the sidecar. */
import {
  CAROUSEL_LAYOUT,
  commandSidecar,
  connectView,
  EVERYTHING,
  followFolder,
  GRID_LAYOUT,
  GridWindow,
  onJump,
  onLayout,
  type Place,
  sendFilter,
  showLayout,
  thumbLoader,
} from "@srctool/bloom-shared";
import { itemMenu } from "@srctool/bloom-shared/menu";

import type { GridState, ShownDetail } from "./gallery.js";
import "./gallery.js";

/** Where a context menu was asked for; the grid also says on which tile. */
interface MenuDetail {
  position: number;
  x: number;
  y: number;
}

document.body.style.margin = "0";
const gallery = document.createElement("bloom-gallery");
document.body.append(gallery);
const menu = document.createElement("bloom-menu");
menu.hidden = true;
document.body.append(menu);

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
  const report = (error: unknown) => console.error(error);
  const reveal = async ({ id, position }: Place) => {
    const folder = gallery.folder;
    if (!folder || folder.kind === "failed") return;
    let at = position;
    if (id !== undefined) {
      try {
        const params = { indexId: folder.indexId, id };
        at = ((await sidecar.call("bloom.position", params)) as PositionResult).index;
      } catch {
        // The file is gone: stay near where it was.
      }
    }
    if (folder.total > 0) await gallery.reveal(Math.min(at, folder.total - 1));
  };
  // Back from the carousel, on the file it was showing (AC-3). Registered before anything is
  // awaited, so no switch is missed.
  onLayout(croft, (layoutId, place) => {
    if (layoutId === GRID_LAYOUT && place) reveal(place).catch(report);
  });
  const thumbs = await thumbLoader(croft, sidecar);
  const grid = new GridWindow(sidecar, thumbs, () => gallery.refresh());
  gallery.tiles = grid;
  gallery.addEventListener("bloom-shown", (event) => {
    const { visible, margin, size } = (event as CustomEvent<ShownDetail>).detail;
    grid.show(visible, margin, size).catch((error: unknown) => console.error(error));
  });

  const toCarousel = (position: number, info = false) => {
    const folder = gallery.folder;
    if (!folder || folder.kind === "failed" || folder.total === 0) return;
    const id = grid.item(position)?.id;
    const place: Place = { position, query: gallery.filter, info, ...(id ? { id } : {}) };
    showLayout(croft, CAROUSEL_LAYOUT, place).catch(report);
  };
  // ⌘I in the grid: the panel is beside the carousel (B5), so open the item there with it.
  gallery.addEventListener("bloom-open-info", (event) => {
    toCarousel((event as CustomEvent<number>).detail, true);
  });
  gallery.addEventListener("bloom-open", (event) => {
    toCarousel((event as CustomEvent<number>).detail);
  });

  // The context menu and ⌘⌫ (FR-12).
  const actions = itemMenu(croft, menu);
  gallery.addEventListener("bloom-menu", (event) => {
    const { position, x, y } = (event as CustomEvent<MenuDetail>).detail;
    actions.offer(grid.item(position), x, y);
  });
  gallery.addEventListener("bloom-trash", (event) => {
    actions.trash(grid.item((event as CustomEvent<number>).detail));
  });

  await onJump(croft, (section) => {
    gallery.jump(section).catch(report);
  });

  let shown = "";
  const following = followFolder(croft, sidecar, (folder, change) => {
    gallery.folder = folder;
    if (folder.kind === "failed") return;
    grid.open(folder.indexId);
    // New files shift the positions after them, and another filter changes them all.
    const now = `${folder.indexId}:${folder.total}`;
    if (now === shown && !change) return;
    shown = now;
    const stale = change && [...change.added, ...change.renamed].map((each) => each.id);
    // The selection stays with its file, which may now be elsewhere (FR-11).
    const selected = change && gallery.selection;
    const kept = selected === undefined ? undefined : grid.item(selected)?.id;
    if (stale) grid.stale(stale);
    grid.moved();
    gallery.invalidate();
    if (selected !== undefined) {
      const params = { indexId: folder.indexId, id: kept ?? "" };
      sidecar.call("bloom.position", params).then(
        (result) => gallery.select((result as PositionResult).index),
        () => gallery.select(undefined),
      );
    }
  });
  gallery.addEventListener("bloom-filter", (event) => {
    const query = (event as CustomEvent<FilterEvent>).detail;
    following.then((folder) => folder.query(query)).catch(report);
    sendFilter(croft, query).catch(report);
  });
  // A reloaded grid starts unfiltered, so the folders list must too.
  await sendFilter(croft, EVERYTHING);
  await following;
});
