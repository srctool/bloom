// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Bloom contributors

/**
 * The carousel view: the second workbench layout (ADR-68, #64). It follows the same folder through
 * its own index, and what the grid hands over with the switch (the item, the filter, the folder)
 * decides what it shows first.
 */
import type { FilterEvent, IndexChanged, Item, PositionResult } from "@srctool/bloom-protocol";
import {
  CAROUSEL,
  Carousel,
  connectView,
  copyPath,
  EVERYTHING,
  FfmpegGet,
  type FolderState,
  followFolder,
  followFullScreen,
  followTheme,
  GRID,
  type Handoff,
  hostImages,
  hostSidecar,
  hostStreams,
  INFO_WIDTH,
  ItemInfo,
  isInfoShortcut,
  isTreeShortcut,
  LayoutEvents,
  openWith,
  type Played,
  Preloader,
  planHandoff,
  type Range,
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
} from "@srctool/bloom-shared";
import { writeClipboard } from "./clipboard.js";
import { chromeStyle, drawer } from "./drawer.js";
import "./menu.js";
import "@srctool/bloom-folders";
import "@srctool/bloom-viewer";
import type { BloomFolders, JumpDetail } from "@srctool/bloom-folders";
import type { BloomViewer } from "@srctool/bloom-viewer";

document.body.style.margin = "0";
document.body.style.background = "var(--camo-color-surface, Canvas)";
document.body.style.color = "var(--camo-color-on-surface, CanvasText)";
document.head.append(chromeStyle());

const frame = document.createElement("div");
frame.className = "frame";
const main = document.createElement("div");
main.className = "main";
const viewer = document.createElement("bloom-viewer") as BloomViewer;
main.append(viewer);
const menu = document.createElement("bloom-menu");
menu.hidden = true;
document.body.append(menu);
const infoPanel = document.createElement("bloom-info");
// The same folder tree as the grid's (FR-6): a folder picked here moves the carousel.
const tree: BloomFolders = document.createElement("bloom-folders");
const surroundings = { frame, bar: () => viewer as HTMLElement };
const folders = drawer(surroundings, "left", "Folder tree", tree, "tree", TREE_WIDTH.start, () => {
  viewer.treeOpen = folders.dock.visible;
  viewer.treePeeking = folders.dock.peeking && !folders.dock.takesSpace;
});

let tell = () => {};
const details = drawer(surroundings, "right", "Info panel", infoPanel, "info", INFO_WIDTH, () => {
  viewer.infoVisible = details.dock.visible;
  viewer.infoPeeking = details.dock.peeking && !details.dock.takesSpace;
  tell();
});
frame.append(folders.side, folders.divider, main, details.divider, details.side);
document.body.append(frame);
folders.watchNarrow();
details.watchNarrow();
for (const [event, run] of [
  ["bloom-tree-enter", () => folders.dock.enter()],
  ["bloom-tree-leave", () => folders.dock.leave()],
  ["bloom-tree-click", () => folders.dock.click()],
  ["bloom-info-enter", () => details.dock.enter()],
  ["bloom-info-leave", () => details.dock.leave()],
  ["bloom-info-click", () => details.dock.click()],
] as const) {
  viewer.addEventListener(event, run);
}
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

// The info panel's docking and width are this view's state, which the host keeps (FR-10).
croft.handle("lifecycle.saveState", () => ({
  state: {
    tree: { docked: folders.dock.docked, width: folders.width },
    info: { docked: details.dock.docked, width: details.width },
  },
}));
croft.handle("lifecycle.restoreState", (params) => {
  const saved = (
    params as {
      state?: {
        tree?: { docked?: boolean; width?: number };
        info?: { docked?: boolean; width?: number };
      };
    }
  ).state;
  const shared = restoredTree(saved?.tree);
  folders.setWidth(shared.width);
  folders.dock.restore(shared.docked);
  const panel = restoredTree({ width: INFO_WIDTH, ...saved?.info });
  details.setWidth(panel.width);
  details.dock.restore(panel.docked);
  return null;
});

croft.ready.then(async ({ theme }) => {
  await followTheme(croft, document.documentElement.style, theme);
  const whole = hostSidecar(croft);
  const sidecar = scopedSidecar(whole);
  const thumbs = await thumbLoader(croft, sidecar);
  const images = hostImages(croft);
  const report = (error: unknown) => console.error(error);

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
    const id = details.dock.visible ? carousel.item?.id : undefined;
    infoPanel.empty = id === undefined;
    info.show(id).catch(report);
  };
  // Converted videos (remux, transcode) arrive as streams and play through Media Source Extensions.
  viewer.streams = hostStreams(croft, sidecar);
  // A video that needs FFmpeg offers to get it, and plays once it is there (FR-17, AC-12).
  const getting = new FfmpegGet(sidecar, croft, () => viewer.requestUpdate());
  getting.onReady = () => {
    carousel.retry().catch(report);
  };
  viewer.ffmpeg = getting;
  viewer.addEventListener("bloom-played", (event) => {
    infoPanel.played = (event as CustomEvent<Played | undefined>).detail;
  });

  /** The carousel layout is the one showing; otherwise nothing is loaded or played here. */
  let active = false;
  let query: FilterEvent = EVERYTHING;
  let scope: string | undefined;
  let latest: (FolderState & { kind: "walking" | "ready" }) | undefined;
  let shown = "";
  /** The item the grid handed over, opened once the index has it. */
  let wantOpen: string | undefined;

  const carousel: Carousel = new Carousel(
    sidecar,
    thumbs,
    (id, url) => preloads.preload(id, url),
    () => {
      if (carousel.position === undefined) {
        // A video must not keep playing behind the grid.
        viewer.item = undefined;
        viewer.media = undefined;
        viewer.strip = [];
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
    new ThumbCache(),
    (ids) => preloads.keep(ids),
    images,
  );
  followFullScreen(croft, viewer, (error) => {
    report(error);
    viewer.notice = "Full screen isn't available here.";
  });
  // Audio track and subtitles of the shown video (FR-19, B8).
  viewer.tracksHost = {
    choose: (choice) => carousel.chooseTracks(choice),
    subtitles: (track) => carousel.subtitles(track),
  };
  viewer.addEventListener("bloom-original", () => {
    carousel.original().catch(report);
  });
  viewer.addEventListener("bloom-page", (event) => {
    carousel.showPage((event as CustomEvent<number>).detail).catch(report);
  });
  viewer.addEventListener("bloom-range", (event) => {
    carousel.see((event as CustomEvent<Range>).detail).catch(report);
  });
  viewer.addEventListener("bloom-step", (event) => {
    carousel.step((event as CustomEvent<number>).detail).catch(report);
  });
  viewer.addEventListener("bloom-goto", (event) => {
    carousel.open((event as CustomEvent<number>).detail).catch(report);
    // The button just used may leave the filmstrip; keep the keys working.
    viewer.focus();
  });
  // Back to the grid, with the same files and filter and this item in view (FR-8).
  const leave = () => {
    const handoff: Handoff = {
      id: carousel.item?.id,
      query,
      scope,
      tree: { docked: folders.dock.docked, width: folders.width },
    };
    active = false;
    carousel.close();
    switchTo(croft, GRID, handoff).catch(report);
  };
  viewer.addEventListener("bloom-close", leave);

  // The context menu and ⌘⌫ (FR-12).
  let target: Item | undefined;
  const toTrash = (item: Item | undefined) => {
    if (item) trash(croft, item).catch(report);
  };
  viewer.addEventListener("bloom-menu", (event) => {
    const { x, y } = (event as CustomEvent<{ x: number; y: number }>).detail;
    target = carousel.item;
    if (!target) return;
    const entries = [
      { id: "reveal", label: "Reveal" },
      { id: "with", label: "Open With…" },
      { id: "copy", label: "Copy Path" },
      { id: "rename", label: "Rename…" },
      { id: "trash", label: "Move to Trash…" },
    ];
    menu.open(x, y, entries).catch(report);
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

  /** Opens what was handed over (or the first item) once the index can say where it is. */
  const settle = async () => {
    if (!active || !latest || carousel.total === 0) return;
    const id = wantOpen;
    if (id === undefined) {
      if (carousel.position !== undefined) return;
      await carousel.open(0);
      // Opened with nothing picked, as after a folder switch: the keys work without a click.
      viewer.updateComplete.then(() => viewer.focus());
      return;
    }
    try {
      const params = { indexId: latest.indexId, id };
      const { index } = (await sidecar.call("bloom.position", params)) as PositionResult;
      if (wantOpen !== id) return;
      wantOpen = undefined;
      await carousel.open(index);
    } catch {
      // Still walking: the next folder update tries again. Once it is done the item isn't
      // there (the filter hides it, or it was moved), so the first one opens.
      if (latest.kind === "ready" && wantOpen === id) {
        wantOpen = undefined;
        await carousel.open(0);
      }
    }
    viewer.updateComplete.then(() => viewer.focus());
  };

  const show = (change?: IndexChanged) => {
    if (!latest) return;
    const view = scoped(latest.sections, scope);
    sidecar.to(view.from, view.total);
    const now = `${latest.indexId}:${view.from}:${view.total}`;
    if (now === shown && !change) {
      settle().catch(report);
      return;
    }
    shown = now;
    const stale = change && [...change.added, ...change.renamed].map((each) => each.id);
    carousel.folder(latest.indexId, view.total, stale).then(settle).catch(report);
    if (stale && carousel.item && stale.includes(carousel.item.id)) info.refresh().catch(report);
  };

  const following = followFolder(croft, whole, (folder, change) => {
    // The tree lists every folder, whichever one the carousel is scoped to.
    tree.folder = folder;
    if (folder.kind === "failed") return;
    latest = folder;
    show(change);
  });

  // A folder picked in the tree moves the carousel to it, on its first item (FR-6).
  tree.addEventListener("bloom-jump", (event) => {
    // A peek goes away with the choice; a docked tree stays.
    folders.dock.pick();
    scope = (event as CustomEvent<JumpDetail>).detail.section;
    wantOpen = undefined;
    drop();
    show();
    // The focus is on the tree's row: hand the arrow keys back to the carousel.
    viewer.focus();
  });
  croft.request("projects.active").then((answer) => {
    tree.root = (answer as { project?: { name?: string } } | null)?.project?.name ?? "";
  }, report);

  /** The positions of what was shown mean nothing now: drop them, and wait for the new ones. */
  const drop = () => {
    shown = "";
    carousel.close();
    carousel.reset();
  };
  const take = (handoff: Handoff) => {
    if (handoff.tree) {
      folders.setWidth(handoff.tree.width);
      folders.dock.restore(handoff.tree.docked);
    }
    const plan = planHandoff({ scope, query }, handoff);
    active = true;
    wantOpen = handoff.id;
    if (plan.scopeChanged || plan.queryChanged) drop();
    scope = plan.scope;
    if (plan.queryChanged) {
      // Another index: nothing of the old one is shown, and the new one tells when it is there.
      query = plan.query;
      viewer.query = query;
      tree.query = query;
      latest = undefined;
      following.then((folder) => folder.query(query)).catch(report);
      return;
    }
    // The same index with another folder (or the same one): scope it and show it now, there is
    // no folder update coming that would do it (#104).
    show();
  };
  // Registered at the start (below), so a switch that loads this page isn't missed.
  const onLayout = (params: unknown) => {
    const layout = readLayout(params);
    if (!layout) return;
    if (layout.layoutId === CAROUSEL) take(layout.handoff);
    else {
      // Another layout is showing (also when the host's switcher chose it): stop here.
      active = false;
      wantOpen = undefined;
      carousel.close();
    }
  };
  // The "Show" choice here is the grid's too: it travels back with the switch (#13).
  viewer.addEventListener("bloom-show", (event) => {
    query = { ...query, filter: (event as CustomEvent<FilterEvent["filter"]>).detail };
    viewer.query = query;
    tree.query = query;
    shown = "";
    following.then((folder) => folder.query(query)).catch(report);
  });

  // A switch that came while this page was starting is taken first; opened by the host's own
  // switcher there is none, so start from the layout the host says is showing.
  if (layoutEvents.ready(onLayout)) {
    await following;
    return;
  }
  try {
    const current = (await croft.request("workbench.current")) as { layoutId?: string } | null;
    if (current?.layoutId === CAROUSEL) take({});
  } catch {
    // A host without layouts: the grid is all there is.
  }
  await following;
});
