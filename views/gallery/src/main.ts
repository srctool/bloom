// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Bloom contributors

/** The virtualized grid with sections (main). Spec: docs/design/04 - UI Specification.md. */
import type { ItemsResult } from "@srctool/bloom-protocol";
import { commandSidecar, connectView, followFolder, thumbLoader } from "@srctool/bloom-shared";

import "./gallery.js";

const gallery = document.createElement("bloom-gallery");
document.body.append(gallery);

// The grid itself arrives in M1-4; for now the view shows what the sidecar finds and the first
// screen's thumbnails.
const FIRST_SCREEN = 24;
const croft = connectView();
croft.ready.then(async () => {
  const sidecar = commandSidecar(croft);
  const thumbs = await thumbLoader(croft, sidecar);
  await followFolder(croft, sidecar, async (folder) => {
    gallery.folder = folder;
    if (folder.kind !== "ready") return;
    const params = { indexId: folder.indexId, from: 0, count: FIRST_SCREEN };
    const { items } = (await sidecar.call("bloom.items", params)) as ItemsResult;
    gallery.tiles = items.map((item) => ({ id: item.id, name: item.name, url: undefined }));
    await thumbs.load(
      folder.indexId,
      items.map((item) => item.id),
      2,
      (id, url) => {
        gallery.tiles = gallery.tiles.map((tile) => (tile.id === id ? { ...tile, url } : tile));
      },
    );
  });
});
