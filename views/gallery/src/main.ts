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
  hostImages,
  hostSidecar,
  INFO_WIDTH,
  ItemInfo,
  isInfoShortcut,
  isTreeShortcut,
  locate,
  NARROW_PX,
  openWith,
  type Played,
  Preloader,
  parseFileUri,
  type Range,
  rename,
  restoredTree,
  reveal,
  scoped,
  scopedSidecar,
  ThumbCache,
  TREE_WIDTH,
  TreeDock,
  thumbLoader,
  trash,
  VideoFrames,
} from "@srctool/bloom-shared";
import { writeClipboard } from "./clipboard.js";
import type { GridState, ShownDetail } from "./gallery.js";
import "./gallery.js";
import { grabFrame } from "./grab.js";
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

// The folder tree (FR-6) on the left and the info panel (FR-10) on the right are drawn here,
// beside the grid, because a peek has to lie over the grid and a view can't draw outside its own
// frame. Docked a drawer takes a column; peeking it floats, joined to its toggle like a tab.
const style = document.createElement("style");
style.textContent = `
  .frame { position: relative; display: flex; height: 100vh; overflow: hidden; }
  .main { position: relative; flex: 1; min-width: 0; }
  .side { flex: none; width: var(--width); min-width: 0; background: var(--camo-color-surface-container-low, Canvas); }
  .side[hidden], .divider[hidden] { display: none; }
  .side.peek { position: absolute; z-index: 3; top: var(--peek-top, 38px); bottom: 8px;
    border: 1px solid var(--camo-color-outline-variant, ButtonBorder); border-top: 0;
    box-shadow: 0 6px 24px rgb(0 0 0 / 0.28); overflow: hidden; }
  .side.left.peek { left: var(--peek-x, 0px); border-radius: 0 0 10px 10px; }
  .side.right.peek { right: var(--peek-x, 0px); border-radius: 0 0 10px 10px; }
  .side.right { border-left: 1px solid var(--camo-color-outline-variant, ButtonBorder); }
  .side.right.peek { border-left: 1px solid var(--camo-color-outline-variant, ButtonBorder); }
  .divider { flex: none; width: 5px; z-index: 2; touch-action: none; cursor: col-resize; }
  .divider.left { margin: 0 -2px 0 -2px; }
  .divider.right { margin: 0 -2px 0 -2px; }
  .divider:hover, .divider.dragging, .divider:focus-visible { background: var(--camo-color-primary, Highlight); opacity: 0.5; outline: none; }
`;
document.head.append(style);
const frame = document.createElement("div");
frame.className = "frame";
const main = document.createElement("div");
main.className = "main";
const gallery = document.createElement("bloom-gallery");
main.append(gallery);
// The carousel lies over the grid, which keeps its place underneath (AC-3).
const viewer = document.createElement("bloom-viewer");
viewer.hidden = true;
main.append(viewer);
const menu = document.createElement("bloom-menu");
menu.hidden = true;
document.body.append(menu);

const tree: BloomFolders = document.createElement("bloom-folders");
const infoPanel = document.createElement("bloom-info");

/** The bar showing now: the carousel's while it's open, else the grid's. */
const bar = () => (viewer.hidden ? gallery : viewer);

interface Drawer {
  side: HTMLElement;
  divider: HTMLElement;
  dock: TreeDock;
  width: number;
  setWidth(width: number): void;
  /** Follows the window's width: below `NARROW_PX` the drawer only peeks. */
  watchNarrow(): void;
}

/** A drawer beside the main view: the same rules for the tree and for the info panel (#69 A7). */
function drawer(
  edge: "left" | "right",
  label: string,
  content: HTMLElement,
  toggle: "tree" | "info",
  start: number,
  changed: () => void,
): Drawer {
  const side = document.createElement("aside");
  side.className = `side ${edge}`;
  side.hidden = true;
  side.append(content);
  const divider = document.createElement("div");
  divider.className = `divider ${edge}`;
  divider.hidden = true;
  divider.tabIndex = 0;
  divider.setAttribute("role", "separator");
  divider.setAttribute("aria-orientation", "vertical");
  divider.setAttribute("aria-label", `${label} width`);
  divider.setAttribute("aria-valuemin", String(TREE_WIDTH.min));
  divider.setAttribute("aria-valuemax", String(TREE_WIDTH.max));
  const self: Drawer = {
    side,
    divider,
    width: start,
    setWidth(width) {
      self.width = clampWidth(width);
      side.style.setProperty("--width", `${self.width}px`);
      divider.setAttribute("aria-valuenow", String(self.width));
    },
    watchNarrow() {
      // The window's own width stands in for the host's side panel, which a view can't measure yet.
      const narrow = matchMedia(`(max-width: ${NARROW_PX - 1}px)`);
      self.dock.setNarrow(narrow.matches);
      narrow.addEventListener("change", () => self.dock.setNarrow(narrow.matches));
    },
    dock: new TreeDock(
      { set: (run, ms) => setTimeout(run, ms), clear: (handle) => clearTimeout(handle as number) },
      () => {
        side.hidden = !self.dock.visible;
        side.classList.toggle("peek", !self.dock.takesSpace);
        divider.hidden = !self.dock.takesSpace;
        if (self.dock.peeking) {
          // Flush under the toolbar and lined up with its toggle, which turns into a tab, so the
          // two read as one piece (#69 A8).
          const box = frame.getBoundingClientRect();
          const header = bar().shadowRoot?.querySelector(".bar")?.getBoundingClientRect();
          const button = bar()
            .shadowRoot?.querySelector(`[data-toggle="${toggle}"]`)
            ?.getBoundingClientRect();
          if (header)
            side.style.setProperty("--peek-top", `${Math.round(header.bottom - box.top)}px`);
          if (button) {
            const x = edge === "left" ? button.left - box.left : box.right - button.right;
            side.style.setProperty("--peek-x", `${Math.max(0, Math.round(x))}px`);
          }
        }
        changed();
      },
    ),
  };
  self.setWidth(start);
  side.addEventListener("pointerenter", () => self.dock.enter());
  side.addEventListener("pointerleave", () => self.dock.leave());
  side.addEventListener("focusin", () => self.dock.enter());
  side.addEventListener("focusout", () => self.dock.leave());
  divider.addEventListener("pointerdown", (event) => {
    divider.setPointerCapture(event.pointerId);
    divider.classList.add("dragging");
  });
  divider.addEventListener("pointermove", (event) => {
    if (!divider.hasPointerCapture(event.pointerId)) return;
    const box = frame.getBoundingClientRect();
    self.setWidth(edge === "left" ? event.clientX - box.left : box.right - event.clientX);
  });
  for (const done of ["pointerup", "pointercancel"]) {
    divider.addEventListener(done, () => divider.classList.remove("dragging"));
  }
  divider.addEventListener("keydown", (event) => {
    if (event.key !== "ArrowLeft" && event.key !== "ArrowRight") return;
    event.preventDefault();
    // Arrows move the edge the way they point; a right drawer grows as its edge goes left.
    const sign = (event.key === "ArrowRight" ? 1 : -1) * (edge === "left" ? 1 : -1);
    self.setWidth(self.width + sign * TREE_WIDTH.step);
  });
  return self;
}

// What the info panel shows: the carousel's item, else the grid's selected one. It's asked for
// only while the panel is visible.
let tell = () => {};
const folders = drawer("left", "Folder tree", tree, "tree", TREE_WIDTH.start, () => {
  gallery.treeOpen = folders.dock.visible;
  viewer.treeOpen = folders.dock.visible;
  gallery.treePeeking = viewer.treePeeking = folders.dock.peeking && !folders.dock.takesSpace;
});
const details = drawer("right", "Info panel", infoPanel, "info", INFO_WIDTH, () => {
  gallery.infoVisible = details.dock.visible;
  viewer.infoVisible = details.dock.visible;
  gallery.infoPeeking = viewer.infoPeeking = details.dock.peeking && !details.dock.takesSpace;
  tell();
});
frame.append(folders.side, folders.divider, main, details.divider, details.side);
document.body.append(frame);
folders.watchNarrow();
details.watchNarrow();

for (const [name, drawn] of [
  ["tree", folders],
  ["info", details],
] as const) {
  for (const [event, run] of [
    [`bloom-${name}-enter`, () => drawn.dock.enter()],
    [`bloom-${name}-leave`, () => drawn.dock.leave()],
    [`bloom-${name}-click`, () => drawn.dock.click()],
  ] as const) {
    gallery.addEventListener(event, run);
    viewer.addEventListener(event, run);
  }
}
// In the capture phase, so the shortcuts and Esc work wherever focus is, the carousel included.
document.addEventListener(
  "keydown",
  (event) => {
    if (isTreeShortcut(event)) {
      event.preventDefault();
      event.stopPropagation();
      folders.dock.click();
    } else if (isInfoShortcut(event)) {
      event.preventDefault();
      event.stopPropagation();
      details.dock.click();
    } else if (event.key === "Escape" && (folders.dock.escape() || details.dock.escape())) {
      event.preventDefault();
      event.stopPropagation();
    }
  },
  true,
);

const croft = connectView();

// The tile size and the docking and width of both drawers are the view's state, which the host
// keeps (FR-4, FR-6, FR-10).
type Drawn = { docked?: boolean; width?: number };
let saved: (GridState & { tree?: Drawn; info?: Drawn }) | undefined;
croft.handle("lifecycle.saveState", () => ({
  state: {
    ...gallery.remembered,
    tree: { docked: folders.dock.docked, width: folders.width },
    info: { docked: details.dock.docked, width: details.width },
  },
}));
croft.handle("lifecycle.restoreState", (params) => {
  saved = (params as { state: typeof saved }).state;
  gallery.restore(saved);
  const tree = restoredTree(saved?.tree);
  folders.setWidth(tree.width);
  folders.dock.restore(tree.docked);
  const panel = restoredTree({ width: INFO_WIDTH, ...saved?.info });
  details.setWidth(panel.width);
  details.dock.restore(panel.docked);
  return null;
});

croft.ready.then(async ({ theme }) => {
  await followTheme(croft, document.documentElement.style, theme);
  const whole = hostSidecar(croft);
  // The grid and the carousel count positions within the folder chosen in the folders list.
  const sidecar = scopedSidecar(whole);
  const thumbs = await thumbLoader(croft, sidecar);
  const cache = new ThumbCache();
  // Croft's image cache (0.4.0): grid and carousel pictures it already has at the right size.
  const images = hostImages(croft);
  const grid = new GridWindow(sidecar, thumbs, () => gallery.refresh(), cache, images);
  gallery.tiles = grid;
  // First frames and lengths of the videos on screen, a few at a time (Q6). The host's stream
  // address is asked for only for those.
  const frames = new VideoFrames(
    async (id) => {
      try {
        return ((await sidecar.call("bloom.media", { id })) as { url?: string }).url;
      } catch {
        return undefined;
      }
    },
    grabFrame,
    () => gallery.refresh(),
  );
  gallery.frames = frames;
  gallery.addEventListener("bloom-shown", (event) => {
    const { visible, margin, size } = (event as CustomEvent<ShownDetail>).detail;
    frames.want(
      visible.flatMap((position) => {
        const item = grid.item(position);
        return item?.kind === "video" ? [item.id] : [];
      }),
    );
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
  // Pictures beside the shown one load in the background at the lowest priority, two at a time,
  // nearest first; a jump drops the ones out of range. Kept decoded: an image only started would
  // be dropped and decoded again when the carousel steps onto it (#69 C, #94).
  const preloads = new Preloader((_id, url) => {
    const image = new Image();
    image.fetchPriority = "low";
    image.src = url;
    return {
      done: image.decode().catch(() => {}),
      // Letting go of the address stops a load still under way.
      cancel: () => image.removeAttribute("src"),
    };
  });
  const info = new ItemInfo(sidecar, () => {
    infoPanel.info = info.value;
  });
  tell = () => {
    const selected = gallery.selection;
    const id = details.dock.visible
      ? (carousel.item?.id ?? (selected === undefined ? undefined : grid.item(selected)?.id))
      : undefined;
    infoPanel.empty = id === undefined;
    info.show(id).catch(report);
  };
  // The panel can be open before the sidecar is asked about anything.
  gallery.addEventListener("bloom-select", () => tell());
  viewer.addEventListener("bloom-played", (event) => {
    infoPanel.played = (event as CustomEvent<Played | undefined>).detail;
  });
  const carousel: Carousel = new Carousel(
    sidecar,
    thumbs,
    (id, url) => preloads.preload(id, url),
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
    (ids) => preloads.keep(ids),
    images,
  );
  viewer.addEventListener("bloom-original", () => {
    carousel.original().catch(report);
  });
  const leave = () => {
    const position = carousel.close();
    if (position !== undefined) gallery.reveal(position).catch(report);
  };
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

  // The context menu and ⌘⌫ (FR-12). Reveal and Open With go through the host (0.2.0).
  let target: Item | undefined;
  const offer = (item: Item | undefined, x: number, y: number) => {
    if (!item) return;
    target = item;
    const entries = [
      { id: "reveal", label: "Reveal" },
      { id: "with", label: "Open With…" },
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
    if (chosen === "reveal") reveal(croft, target).catch(report);
    else if (chosen === "with") openWith(croft, target).catch(report);
    else if (chosen === "copy") copyPath(croft, target, writeClipboard).catch(report);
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
    folders.dock.pick();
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
  // The opener for media files from any sprout's file tree (FR-13): Croft hands over the files'
  // addresses and the first one opens in the carousel, in the grid's order.
  croft.handle("openers.handle", async (params) => {
    const [uri] = (params as { uris?: string[] } | undefined)?.uris ?? [];
    const file = uri === undefined ? undefined : parseFileUri(uri);
    if (!file) return { handled: false };
    const active = (await croft.request("projects.active")) as { project?: { id?: string } } | null;
    if (active?.project?.id !== file.project) return { handled: false };
    await following;
    if (!latest) return { handled: false };
    const position = await locate(whole, latest.indexId, latest.sections, file);
    if (position === undefined) return { handled: false };
    // Every folder is shown again, so the position is the one in the whole index.
    if (chosen !== undefined) {
      carousel.close();
      choose(undefined);
    }
    await carousel.open(position);
    viewer.updateComplete.then(() => viewer.focus());
    return { handled: true };
  });
  // The carousel's "Show" is the grid's: one filter, so switching views keeps it (#13).
  viewer.addEventListener("bloom-show", (event) => {
    gallery.show((event as CustomEvent<FilterEvent["filter"]>).detail);
  });
  gallery.addEventListener("bloom-filter", (event) => {
    const query = (event as CustomEvent<FilterEvent>).detail;
    viewer.query = query;
    tree.query = query;
    following.then((folder) => folder.query(query)).catch(report);
  });
  await following;
});
