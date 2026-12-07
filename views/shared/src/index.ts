// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Bloom contributors

/** What Bloom's views share: the connection to Croft and the way to the sidecar. */
export { connectView, type ViewClient } from "@srctool/sprout";
export { probeSidecar } from "./probe.js";
export { commandSidecar, fakeSidecar, type Host, type Sidecar } from "./sidecar.js";
