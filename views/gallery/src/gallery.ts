// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Bloom contributors

import type { FolderState } from "@srctool/bloom-shared";
import { css, html, LitElement } from "lit";

function describe(folder: FolderState | undefined): string {
  switch (folder?.kind) {
    case "walking":
      return `Looking for images and videos… ${folder.found} found.`;
    case "ready":
      return folder.total === 0
        ? "No images or videos in this folder."
        : `${folder.total} items in ${folder.folders} folders.`;
    case "failed":
      return `Bloom couldn't open this folder. ${folder.message}`;
    default:
      return "Connecting to Croft…";
  }
}

export class BloomGallery extends LitElement {
  static override properties = { folder: { attribute: false } };

  static override styles = css`
    :host {
      display: block;
      padding: 1rem;
      font-family: system-ui, sans-serif;
    }
  `;

  declare folder: FolderState | undefined;

  constructor() {
    super();
    this.folder = undefined;
  }

  override render() {
    return html`<p role="status">${describe(this.folder)}</p>`;
  }
}

customElements.define("bloom-gallery", BloomGallery);

declare global {
  interface HTMLElementTagNameMap {
    "bloom-gallery": BloomGallery;
  }
}
