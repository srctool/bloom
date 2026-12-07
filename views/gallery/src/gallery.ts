// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Bloom contributors

import { css, html, LitElement } from "lit";

export class BloomGallery extends LitElement {
  static override properties = { connected: { type: Boolean } };

  static override styles = css`
    :host {
      display: block;
      padding: 1rem;
      font-family: system-ui, sans-serif;
    }
  `;

  declare connected: boolean;

  constructor() {
    super();
    this.connected = false;
  }

  override render() {
    return html`<p role="status">${this.connected ? "Bloom is connected to Croft." : "Connecting to Croft…"}</p>`;
  }
}

customElements.define("bloom-gallery", BloomGallery);

declare global {
  interface HTMLElementTagNameMap {
    "bloom-gallery": BloomGallery;
  }
}
