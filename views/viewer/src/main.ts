// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Bloom contributors

/** The viewer view: the carousel layout's own view, connected to Croft and the sidecar. */
import {
  Arrival,
  CAROUSEL_LAYOUT,
  Carousel,
  commandSidecar,
  connectView,
  followFolder,
  GRID_LAYOUT,
  ItemInfo,
  onLayout,
  type Place,
  showLayout,
  thumbLoader,
} from "@srctool/bloom-shared";
import { itemMenu } from "@srctool/bloom-shared/menu";

import "./viewer.js";

document.body.style.margin = "0";
const viewer = document.createElement("bloom-viewer");
document.body.append(viewer);
const menu = document.createElement("bloom-menu");
menu.hidden = true;
document.body.append(menu);

const croft = connectView();
const report = (error: unknown) => console.error(error);

const started = croft.ready.then(async () => {
  const sidecar = commandSidecar(croft);
  const thumbs = await thumbLoader(croft, sidecar);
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
    if (carousel.position === undefined) {
      // A video must not keep playing behind the grid.
      viewer.item = undefined;
      viewer.media = undefined;
      viewer.position = 0;
      viewer.total = 0;
      viewer.strip = [];
      tell();
      return;
    }
    viewer.position = carousel.position;
    viewer.total = carousel.total;
    viewer.item = carousel.item;
    viewer.media = carousel.media;
    viewer.strip = carousel.strip();
    tell();
  });
  const following = followFolder(croft, sidecar, (folder, change) => {
    if (folder.kind === "failed") return;
    const stale = change && [...change.added, ...change.renamed].map((each) => each.id);
    carousel.folder(folder.indexId, folder.total, stale).catch(report);
    if (stale && carousel.item && stale.includes(carousel.item.id)) info.refresh().catch(report);
    arrival.folder(folder).catch(report);
  });
  const arrival: Arrival = new Arrival(sidecar, carousel, following);

  viewer.addEventListener("bloom-info", tell);
  viewer.addEventListener("bloom-close", () => {
    const id = carousel.item?.id;
    const place: Place = { position: carousel.position ?? 0, query: arrival.query };
    showLayout(croft, GRID_LAYOUT, id ? { ...place, id } : place).catch(report);
  });
  viewer.addEventListener("bloom-step", (event) => {
    carousel.step((event as CustomEvent<number>).detail).catch(report);
  });
  viewer.addEventListener("bloom-goto", (event) => {
    carousel.open((event as CustomEvent<number>).detail).catch(report);
    // The button just used may leave the filmstrip; keep the keys working.
    viewer.focus();
  });

  const actions = itemMenu(croft, menu);
  viewer.addEventListener("bloom-menu", (event) => {
    const { x, y } = (event as CustomEvent<{ x: number; y: number }>).detail;
    actions.offer(carousel.item, x, y);
  });
  viewer.addEventListener("bloom-trash", () => actions.trash(carousel.item));
  return arrival;
});

// Registered now, not once started: the layout's params say what to show.
onLayout(croft, (layoutId, place) => {
  started
    .then(async (arrival) => {
      if (layoutId !== CAROUSEL_LAYOUT) {
        arrival.leave();
        return;
      }
      if (place?.info) viewer.toggleInfo(true);
      const shown = place ? arrival.go(place) : arrival.back();
      await viewer.updateComplete;
      viewer.focus();
      await shown;
    })
    .catch(report);
});
