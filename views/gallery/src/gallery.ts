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

export interface Tile {
  id: string;
  name: string;
  /** `undefined` until the thumbnail arrives, or when there is none. */
  url: string | undefined;
}

export class BloomGallery extends LitElement {
  static override properties = { folder: { attribute: false }, tiles: { attribute: false } };

  static override styles = css`
    :host {
      display: block;
      padding: 1rem;
      font-family: system-ui, sans-serif;
    }
    ul {
      display: flex;
      flex-wrap: wrap;
      gap: 0.5rem;
      padding: 0;
      list-style: none;
    }
    li,
    img {
      width: 96px;
      height: 96px;
      object-fit: contain;
      background: #eee;
      overflow: hidden;
      font-size: 0.7rem;
    }
  `;

  declare folder: FolderState | undefined;
  declare tiles: Tile[];

  constructor() {
    super();
    this.folder = undefined;
    this.tiles = [];
  }

  override render() {
    return html`<p role="status">${describe(this.folder)}</p>
      <ul>
        ${this.tiles.map(
          (tile) => html`<li title=${tile.name}>
            ${tile.url ? html`<img src=${tile.url} alt=${tile.name} />` : tile.name}
          </li>`,
        )}
      </ul>`;
  }
}

customElements.define("bloom-gallery", BloomGallery);

declare global {
  interface HTMLElementTagNameMap {
    "bloom-gallery": BloomGallery;
  }
}
