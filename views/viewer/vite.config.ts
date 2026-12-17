// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Bloom contributors

import { defineConfig } from "vite";

export default defineConfig({
  // The host serves the view from a path it chooses.
  base: "./",
  // Views have no network (`connect-src 'none'`), and the polyfill fetches.
  build: { modulePreload: { polyfill: false } },
});
