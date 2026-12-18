// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Bloom contributors

import type { FilterEvent, IndexChanged, Item, PositionResult } from "@srctool/bloom-protocol";
/** The gallery view: connects the grid to Croft and the sidecar. */
import {
  Carousel,
  connectView,
  copyPath,
  EVERYTHING,
  type FolderState,
  followFolder,
  followTheme,
  GridWindow,
  hostSidecar,
  ItemInfo,
  onJump,
  type Range,
  rename,
  scoped,
  scopedSidecar,
  sendFilter,
  thumbLoader,
  trash,
} from "@srctool/bloom-shared";

import { writeClipboard } from "./clipboard.js";
import type { GridState, ShownDetail } from "./gallery.js";
import "./gallery.js";
import "./menu.js";
import "@srctool/bloom-viewer";

/** Where a context menu was asked for; the grid also says on which tile. */
interface MenuDetail {
  position: number;
  x: number;
  y: number;
}

document.body.style.margin = "0";
document.body.style.background = "var(--camo-color-surface, Canvas)";
document.body.style.color = "var(--camo-color-on-surface, CanvasText)";
const gallery = document.createElement("bloom-gallery");
document.body.append(gallery);
// The carousel lies over the grid, which keeps its place underneath (AC-3).
const viewer = document.createElement("bloom-viewer");
viewer.hidden = true;
document.body.append(viewer);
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

croft.ready.then(async ({ theme }) => {
  await followTheme(croft, document.documentElement.style, theme);
  const whole = hostSidecar(croft);
  // The grid and the carousel count positions within the folder chosen in the folders list.
  const sidecar = scopedSidecar(whole);
  const thumbs = await thumbLoader(croft, sidecar);
  const grid = new GridWindow(sidecar, thumbs, () => gallery.refresh());
  gallery.tiles = grid;
  gallery.addEventListener("bloom-shown", (event) => {
    const { visible, margin, size } = (event as CustomEvent<ShownDetail>).detail;
    grid.show(visible, margin, size).catch((error: unknown) => console.error(error));
  });

  const report = (error: unknown) => console.error(error);
  // Only the path bar uses the name, so it may come late or not at all.
  croft.request("projects.active").then((answer) => {
    const name = (answer as { project?: { name?: string } } | null)?.project?.name ?? "";
    gallery.root = name;
    viewer.root = name;
  }, report);
  const preload = (url: string) => {
    new Image().src = url;
  };
  const info = new ItemInfo(sidecar, () => {
    viewer.info = info.value;
  });
  const tell = () => {
    const id = viewer.infoOpen ? carousel.item?.id : undefined;
    info.show(id).catch(report);
  };
  const carousel: Carousel = new Carousel(sidecar, thumbs, preload, () => {
    const open = carousel.position !== undefined;
    viewer.hidden = !open;
    gallery.inert = open;
    if (carousel.position === undefined) {
      // A video must not keep playing behind the grid.
      viewer.item = undefined;
      viewer.media = undefined;
      tell();
      return;
    }
    viewer.position = carousel.position;
    viewer.total = carousel.total;
    viewer.item = carousel.item;
    viewer.media = carousel.media;
    viewer.thumb = carousel.thumb;
    viewer.strip = carousel.strip();
    tell();
  });
  viewer.addEventListener("bloom-info", tell);
  const leave = () => {
    const position = carousel.close();
    if (position !== undefined) gallery.reveal(position).catch(report);
  };
  // ⌘I in the grid: the panel is beside the carousel (B5), so open the item there with it.
  gallery.addEventListener("bloom-open-info", (event) => {
    viewer.toggleInfo(true);
    carousel.open((event as CustomEvent<number>).detail).catch(report);
    viewer.updateComplete.then(() => viewer.focus());
  });
  gallery.addEventListener("bloom-open", (event) => {
    carousel.open((event as CustomEvent<number>).detail).catch(report);
    viewer.updateComplete.then(() => viewer.focus());
  });
  viewer.addEventListener("bloom-range", (event) => {
    carousel.see((event as CustomEvent<Range>).detail).catch(report);
  });
  viewer.addEventListener("bloom-close", leave);
  viewer.addEventListener("bloom-step", (event) => {
    carousel.step((event as CustomEvent<number>).detail).catch(report);
  });
  viewer.addEventListener("bloom-goto", (event) => {
    carousel.open((event as CustomEvent<number>).detail).catch(report);
    // The button just used may leave the filmstrip; keep the keys working.
    viewer.focus();
  });

  // The context menu and ⌘⌫ (FR-12). Reveal and Open With wait for host methods.
  let target: Item | undefined;
  const offer = (item: Item | undefined, x: number, y: number) => {
    if (!item) return;
    target = item;
    const entries = [
      { id: "copy", label: "Copy Path" },
      { id: "rename", label: "Rename…" },
      { id: "trash", label: "Move to Trash…" },
    ];
    menu.open(x, y, entries).catch(report);
  };
  const toTrash = (item: Item | undefined) => {
    if (item) trash(croft, item).catch(report);
  };
  gallery.addEventListener("bloom-menu", (event) => {
    const { position, x, y } = (event as CustomEvent<MenuDetail>).detail;
    offer(grid.fresh(position), x, y);
  });
  viewer.addEventListener("bloom-menu", (event) => {
    const { x, y } = (event as CustomEvent<MenuDetail>).detail;
    offer(carousel.item, x, y);
  });
  gallery.addEventListener("bloom-trash", (event) => {
    toTrash(grid.fresh((event as CustomEvent<number>).detail));
  });
  viewer.addEventListener("bloom-trash", () => toTrash(carousel.item));
  menu.addEventListener("bloom-choose", (event) => {
    if (!target) return;
    const chosen = (event as CustomEvent<string>).detail;
    if (chosen === "copy") copyPath(croft, target, writeClipboard).catch(report);
    else if (chosen === "rename") rename(croft, target).catch(report);
    else if (chosen === "trash") toTrash(target);
  });

  /** The folder the user chose; `undefined` is everything. */
  let chosen: string | undefined;
  let latest: (FolderState & { kind: "walking" | "ready" }) | undefined;
  let shown = "";
  const show = (change?: IndexChanged) => {
    if (!latest) return;
    const view = scoped(latest.sections, chosen);
    sidecar.to(view.from, view.total);
    gallery.folder = { ...latest, sections: view.sections, total: view.total };
    grid.open(latest.indexId);
    // New files shift the positions after them, and another filter changes them all.
    const now = `${latest.indexId}:${view.from}:${view.total}`;
    if (now === shown && !change) return;
    shown = now;
    const stale = change && [...change.added, ...change.renamed].map((each) => each.id);
    // The selection stays with its file, which may now be elsewhere (FR-11).
    const selected = change && gallery.selection;
    const kept = selected === undefined ? undefined : grid.item(selected)?.id;
    if (stale) grid.stale(stale);
    grid.moved();
    gallery.invalidate();
    carousel.folder(latest.indexId, view.total, stale).catch(report);
    if (stale && carousel.item && stale.includes(carousel.item.id)) info.refresh().catch(report);
    if (selected !== undefined) {
      const params = { indexId: latest.indexId, id: kept ?? "" };
      sidecar.call("bloom.position", params).then(
        (result) => gallery.select((result as PositionResult).index),
        () => gallery.select(undefined),
      );
    }
  };

  // A folder acts as a filter: only it is shown, until another is chosen.
  await onJump(croft, (folder) => {
    chosen = folder;
    gallery.scope = folder;
    const open = carousel.position !== undefined;
    carousel.close();
    carousel.reset();
    grid.reset();
    gallery.restart();
    shown = "";
    show();
    if (open) {
      carousel
        .open(0)
        .then(() => carousel.again())
        .catch(report);
    }
  });

  const following = followFolder(croft, whole, (folder, change) => {
    if (folder.kind === "failed") {
      gallery.folder = folder;
      return;
    }
    latest = folder;
    show(change);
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
