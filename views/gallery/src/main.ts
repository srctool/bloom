// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Bloom contributors

import type { BloomFolders, JumpDetail } from "@srctool/bloom-folders";
import type { FilterEvent, IndexChanged, Item, PositionResult } from "@srctool/bloom-protocol";
/** The gallery view: connects the grid to Croft and the sidecar. */
import {
  Carousel,
  clampWidth,
  connectView,
  copyPath,
  type FolderState,
  followFolder,
  followTheme,
  GridWindow,
  hostSidecar,
  ItemInfo,
  isTreeShortcut,
  KEEP_URLS,
  NARROW_PX,
  type Range,
  rename,
  restoredTree,
  scoped,
  scopedSidecar,
  ThumbCache,
  TREE_WIDTH,
  TreeDock,
  thumbLoader,
  trash,
} from "@srctool/bloom-shared";
import { writeClipboard } from "./clipboard.js";
import type { GridState, ShownDetail } from "./gallery.js";
import "./gallery.js";
import "./menu.js";
import "@srctool/bloom-folders";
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

// The folder tree (FR-6) is drawn here, beside the grid, because a peek has to lie over the grid
// and a view can't draw outside its own frame. Docked it takes a column; peeking it floats.
const style = document.createElement("style");
style.textContent = `
  .frame { position: relative; display: flex; height: 100vh; overflow: hidden; }
  .main { position: relative; flex: 1; min-width: 0; }
  .side { flex: none; width: var(--tree-width); min-width: 0; background: var(--camo-color-surface-container-low, Canvas); }
  .side[hidden], .divider[hidden] { display: none; }
  .side.peek { position: absolute; z-index: 3; top: var(--peek-top, 40px); bottom: 8px; left: 8px;
    border: 1px solid var(--camo-color-outline-variant, ButtonBorder); border-radius: 10px;
    box-shadow: 0 6px 24px rgb(0 0 0 / 0.28); overflow: hidden; }
  .divider { flex: none; width: 5px; margin: 0 -2px; z-index: 2; cursor: col-resize; touch-action: none; }
  .divider:hover, .divider.dragging, .divider:focus-visible { background: var(--camo-color-primary, Highlight); opacity: 0.5; outline: none; }
`;
document.head.append(style);
const frame = document.createElement("div");
frame.className = "frame";
const side = document.createElement("aside");
side.className = "side";
side.hidden = true;
const tree: BloomFolders = document.createElement("bloom-folders");
side.append(tree);
const divider = document.createElement("div");
divider.className = "divider";
divider.hidden = true;
divider.tabIndex = 0;
divider.setAttribute("role", "separator");
divider.setAttribute("aria-orientation", "vertical");
divider.setAttribute("aria-label", "Folder tree width");
divider.setAttribute("aria-valuemin", String(TREE_WIDTH.min));
divider.setAttribute("aria-valuemax", String(TREE_WIDTH.max));
const main = document.createElement("div");
main.className = "main";
frame.append(side, divider, main);
document.body.append(frame);
const gallery = document.createElement("bloom-gallery");
main.append(gallery);
// The carousel lies over the grid, which keeps its place underneath (AC-3).
const viewer = document.createElement("bloom-viewer");
viewer.hidden = true;
main.append(viewer);
const menu = document.createElement("bloom-menu");
menu.hidden = true;
document.body.append(menu);

let treeWidth: number = TREE_WIDTH.start;
const dock = new TreeDock(
  { set: (run, ms) => setTimeout(run, ms), clear: (handle) => clearTimeout(handle as number) },
  () => {
    side.hidden = !dock.visible;
    side.classList.toggle("peek", !dock.takesSpace);
    divider.hidden = !dock.takesSpace;
    gallery.treeOpen = dock.visible;
    viewer.treeOpen = dock.visible;
    if (dock.peeking) {
      // Under the toolbar, so the toggle stays reachable while the tree is open; the carousel
      // has its own toggle in its own toolbar.
      const bar = viewer.hidden ? gallery : viewer;
      const toggle = bar.shadowRoot?.querySelector(".tree")?.getBoundingClientRect();
      if (toggle) side.style.setProperty("--peek-top", `${Math.round(toggle.bottom) + 4}px`);
    }
  },
);
const setWidth = (width: number) => {
  treeWidth = clampWidth(width);
  frame.style.setProperty("--tree-width", `${treeWidth}px`);
  divider.setAttribute("aria-valuenow", String(treeWidth));
};
setWidth(treeWidth);
// The window's own width stands in for the host's side panel, which a view can't measure yet.
const narrow = matchMedia(`(max-width: ${NARROW_PX - 1}px)`);
dock.setNarrow(narrow.matches);
narrow.addEventListener("change", () => dock.setNarrow(narrow.matches));

for (const [event, run] of [
  ["bloom-tree-enter", () => dock.enter()],
  ["bloom-tree-leave", () => dock.leave()],
  ["bloom-tree-click", () => dock.click()],
] as const) {
  gallery.addEventListener(event, run);
  viewer.addEventListener(event, run);
}
side.addEventListener("pointerenter", () => dock.enter());
side.addEventListener("pointerleave", () => dock.leave());
side.addEventListener("focusin", () => dock.enter());
side.addEventListener("focusout", () => dock.leave());
// In the capture phase, so the shortcut and Esc work wherever focus is, the carousel included.
document.addEventListener(
  "keydown",
  (event) => {
    if (isTreeShortcut(event)) {
      event.preventDefault();
      event.stopPropagation();
      dock.click();
    } else if (event.key === "Escape" && dock.escape()) {
      event.preventDefault();
      event.stopPropagation();
    }
  },
  true,
);
divider.addEventListener("pointerdown", (event) => {
  divider.setPointerCapture(event.pointerId);
  divider.classList.add("dragging");
});
divider.addEventListener("pointermove", (event) => {
  if (divider.hasPointerCapture(event.pointerId)) {
    setWidth(event.clientX - frame.getBoundingClientRect().left);
  }
});
for (const done of ["pointerup", "pointercancel"]) {
  divider.addEventListener(done, () => divider.classList.remove("dragging"));
}
divider.addEventListener("keydown", (event) => {
  const step = event.key === "ArrowLeft" ? -TREE_WIDTH.step : TREE_WIDTH.step;
  if (event.key !== "ArrowLeft" && event.key !== "ArrowRight") return;
  event.preventDefault();
  setWidth(treeWidth + step);
});

const croft = connectView();

// Collapsed sections, the tile size, and the tree's docking and width are the view's state,
// which the host keeps (FR-5, FR-6).
let saved: (GridState & { tree?: { docked?: boolean; width?: number } }) | undefined;
croft.handle("lifecycle.saveState", () => ({
  state: { ...gallery.remembered, tree: { docked: dock.docked, width: treeWidth } },
}));
croft.handle("lifecycle.restoreState", (params) => {
  saved = (params as { state: typeof saved }).state;
  gallery.restore(saved);
  const tree = restoredTree(saved?.tree);
  setWidth(tree.width);
  dock.restore(tree.docked);
  return null;
});

croft.ready.then(async ({ theme }) => {
  await followTheme(croft, document.documentElement.style, theme);
  const whole = hostSidecar(croft);
  // The grid and the carousel count positions within the folder chosen in the folders list.
  const sidecar = scopedSidecar(whole);
  const thumbs = await thumbLoader(croft, sidecar);
  const cache = new ThumbCache();
  const grid = new GridWindow(sidecar, thumbs, () => gallery.refresh(), cache);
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
    tree.root = name;
  }, report);
  // Decoded pictures are kept for the items around the shown one: an image that was only
  // started would be dropped and decoded again when the carousel steps onto it (#69 C).
  const decoded = new Map<string, HTMLImageElement>();
  const preload = (id: string, url: string) => {
    const image = new Image();
    image.src = url;
    image.decode().catch(() => {});
    decoded.delete(id);
    decoded.set(id, image);
    for (const oldest of decoded.keys()) {
      if (decoded.size <= KEEP_URLS) break;
      decoded.delete(oldest);
    }
  };
  const info = new ItemInfo(sidecar, () => {
    viewer.info = info.value;
  });
  const tell = () => {
    const id = viewer.infoOpen ? carousel.item?.id : undefined;
    info.show(id).catch(report);
  };
  const carousel: Carousel = new Carousel(
    sidecar,
    thumbs,
    preload,
    () => {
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
    },
    cache,
  );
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
  const choose = (folder: string | undefined) => {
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
  };
  tree.addEventListener("bloom-jump", (event) => {
    // A peek goes away with the choice; a docked tree stays (FR-6).
    dock.pick();
    choose((event as CustomEvent<JumpDetail>).detail.section);
  });

  const following = followFolder(croft, whole, (folder, change) => {
    // The tree lists every folder, whichever one the grid is scoped to.
    tree.folder = folder;
    if (folder.kind === "failed") {
      gallery.folder = folder;
      return;
    }
    latest = folder;
    show(change);
  });
  gallery.addEventListener("bloom-filter", (event) => {
    const query = (event as CustomEvent<FilterEvent>).detail;
    tree.query = query;
    following.then((folder) => folder.query(query)).catch(report);
  });
  await following;
});
