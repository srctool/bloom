// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Bloom contributors

import type { BloomFolders, JumpDetail } from "@srctool/bloom-folders";
import type {
  FilterEvent,
  IndexChanged,
  Item,
  ItemsResult,
  PositionResult,
} from "@srctool/bloom-protocol";
/** The gallery view: connects the grid to Croft and the sidecar. */
import {
  CAROUSEL,
  connectView,
  copyPath,
  EVERYTHING,
  type FolderState,
  followFolder,
  followTheme,
  GRID,
  GridWindow,
  hostImages,
  hostSidecar,
  INFO_WIDTH,
  ItemInfo,
  isInfoShortcut,
  isTreeShortcut,
  LayoutEvents,
  locate,
  openWith,
  parseFileUri,
  planHandoff,
  readLayout,
  rename,
  restoredTree,
  reveal,
  scoped,
  scopedSidecar,
  switchTo,
  ThumbCache,
  TREE_WIDTH,
  thumbLoader,
  trash,
  VideoFrames,
} from "@srctool/bloom-shared";
import { writeClipboard } from "./clipboard.js";
import type { GridState, ShownDetail } from "./gallery.js";
import "./gallery.js";
import { grabFrame } from "./grab.js";
import "./menu.js";
import { chromeStyle, drawer } from "./drawer.js";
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
document.head.append(chromeStyle());
const frame = document.createElement("div");
frame.className = "frame";
const main = document.createElement("div");
main.className = "main";
const gallery = document.createElement("bloom-gallery");
main.append(gallery);
const menu = document.createElement("bloom-menu");
menu.hidden = true;
document.body.append(menu);

const tree: BloomFolders = document.createElement("bloom-folders");
const infoPanel = document.createElement("bloom-info");

const surroundings = { frame, bar: () => gallery as HTMLElement };

// What the info panel shows: the carousel's item, else the grid's selected one. It's asked for
// only while the panel is visible.
let tell = () => {};
const folders = drawer(surroundings, "left", "Folder tree", tree, "tree", TREE_WIDTH.start, () => {
  gallery.treeOpen = folders.dock.visible;
  gallery.treePeeking = folders.dock.peeking && !folders.dock.takesSpace;
});
const details = drawer(surroundings, "right", "Info panel", infoPanel, "info", INFO_WIDTH, () => {
  gallery.infoVisible = details.dock.visible;
  gallery.infoPeeking = details.dock.peeking && !details.dock.takesSpace;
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
const layoutEvents = new LayoutEvents();
croft.onNotification("workbench.layoutChanged", (params) => layoutEvents.push(params));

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
  // A video's thumbnail is asked of the sidecar (FFmpeg) only once the view's own grab of its first
  // frame has failed; a webview that plays the file needs no FFmpeg (FR-4, #83).
  const grabFailed = (id: string) => {
    const frame = frames.get(id);
    return frame !== undefined && frame.url === undefined;
  };
  const grid = new GridWindow(
    sidecar,
    thumbs,
    () => gallery.refresh(),
    cache,
    images,
    (item) => item.kind === "video" && !grabFailed(item.id),
  );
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
    () => {
      gallery.refresh();
      askForFailedFrames();
    },
    undefined,
    async (id) => {
      try {
        return ((await sidecar.call("bloom.info", { id })) as { durationMs?: number }).durationMs;
      } catch {
        return undefined;
      }
    },
  );
  /** What the grid showed last, to ask again for the videos whose grab has since failed. */
  let lastShown: ShownDetail | undefined;
  const asked = new Set<string>();
  const askForFailedFrames = () => {
    if (!lastShown) return;
    const now = lastShown.visible.flatMap((position) => {
      const item = grid.item(position);
      return item?.kind === "video" && grabFailed(item.id) && !asked.has(item.id) ? [item.id] : [];
    });
    if (now.length === 0) return;
    for (const id of now) asked.add(id);
    const { visible, margin, size } = lastShown;
    grid.show(visible, margin, size).catch((error: unknown) => console.error(error));
  };
  gallery.frames = frames;
  gallery.addEventListener("bloom-shown", (event) => {
    const { visible, margin, size } = (event as CustomEvent<ShownDetail>).detail;
    lastShown = (event as CustomEvent<ShownDetail>).detail;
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
    tree.root = name;
  }, report);
  const info = new ItemInfo(sidecar, () => {
    infoPanel.info = info.value;
  });
  tell = () => {
    const selected = gallery.selection;
    const id = details.dock.visible && selected !== undefined ? grid.item(selected)?.id : undefined;
    infoPanel.empty = id === undefined;
    info.show(id).catch(report);
  };
  // The panel can be open before the sidecar is asked about anything.
  gallery.addEventListener("bloom-select", () => tell());
  // The carousel is its own view and layout (#64): choosing a picture hands it over.
  const query = { current: EVERYTHING as FilterEvent };
  const openCarousel = (item: Item | undefined) => {
    if (!item) return;
    switchTo(croft, CAROUSEL, {
      id: item.id,
      query: query.current,
      scope: chosen,
      tree: { docked: folders.dock.docked, width: folders.width },
    }).catch(report);
  };
  gallery.addEventListener("bloom-open", (event) => {
    openCarousel(grid.item((event as CustomEvent<number>).detail));
  });
  // Back from the carousel: the same files and filter, with the item it was on in view.
  let wantReveal: string | undefined;
  const revealWanted = async () => {
    if (wantReveal === undefined || !latest) return;
    const id = wantReveal;
    try {
      const params = { indexId: latest.indexId, id };
      const { index } = (await sidecar.call("bloom.position", params)) as PositionResult;
      if (wantReveal === id) {
        wantReveal = undefined;
        await gallery.reveal(index);
      }
    } catch {
      // Not found yet (still walking) or filtered out: the next folder update tries again.
    }
  };
  // Taken once everything is set up (below), so a switch that loads this page isn't missed.
  const onLayout = (params: unknown) => {
    const layout = readLayout(params);
    if (layout?.layoutId !== GRID) return;
    const { tree: shared } = layout.handoff;
    if (shared) {
      folders.setWidth(shared.width);
      folders.dock.restore(shared.docked);
    }
    const plan = planHandoff({ scope: chosen, query: query.current }, layout.handoff);
    if (plan.scopeChanged) choose(plan.scope);
    if (plan.queryChanged) gallery.show(plan.query.filter);
    wantReveal = layout.handoff.id;
    revealWanted().catch(report);
  };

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
  gallery.addEventListener("bloom-trash", (event) => {
    toTrash(grid.fresh((event as CustomEvent<number>).detail));
  });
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
    revealWanted().catch(report);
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
    grid.reset();
    gallery.restart();
    shown = "";
    show();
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
    if (chosen !== undefined) choose(undefined);
    const { items } = (await whole.call("bloom.items", {
      indexId: latest.indexId,
      from: position,
      count: 1,
    })) as ItemsResult;
    openCarousel(items[0]);
    return { handled: true };
  });
  gallery.addEventListener("bloom-filter", (event) => {
    const asked = (event as CustomEvent<FilterEvent>).detail;
    query.current = asked;
    tree.query = asked;
    following.then((folder) => folder.query(asked)).catch(report);
  });
  layoutEvents.ready(onLayout);
  await following;
});
