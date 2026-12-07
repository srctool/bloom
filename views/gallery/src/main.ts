// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Bloom contributors

/** The virtualized grid with sections (main). Spec: docs/design/04 - UI Specification.md. */
import { commandSidecar, connectView, probeSidecar } from "@srctool/bloom-shared";

import "./gallery.js";

const gallery = document.createElement("bloom-gallery");
document.body.append(gallery);

// The grid itself arrives in M1-4; for now the view shows that Croft started it and whether
// its sidecar answers.
const croft = connectView();
croft.ready.then(async () => {
  gallery.connected = true;
  gallery.sidecar = (await probeSidecar(commandSidecar(croft))) ? "answers" : "silent";
});
