// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Bloom contributors

import { resolve } from "node:path";

import { defineConfig } from "vite";

export default defineConfig({
  // The host serves the view from a path it chooses.
  base: "./",
  build: {
    // Views have no network (`connect-src 'none'`), and the polyfill fetches.
    modulePreload: { polyfill: false },
    // The grid and the carousel are two views of one part (#64): two pages, shared chunks.
    rollupOptions: {
      input: {
        index: resolve(import.meta.dirname, "index.html"),
        carousel: resolve(import.meta.dirname, "carousel.html"),
      },
    },
  },
});
