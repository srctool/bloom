// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Bloom contributors

import { css, html, LitElement } from "lit";

export class BloomGallery extends LitElement {
  static override properties = { connected: { type: Boolean }, sidecar: { type: String } };

  static override styles = css`
    :host {
      display: block;
      padding: 1rem;
      font-family: system-ui, sans-serif;
    }
  `;

  declare connected: boolean;
  declare sidecar: "waiting" | "answers" | "silent";

  constructor() {
    super();
    this.connected = false;
    this.sidecar = "waiting";
  }

  override render() {
    const sidecar = {
      waiting: "",
      answers: " Its sidecar answers.",
      silent: " Its sidecar doesn't answer.",
    }[this.sidecar];
    const status = this.connected
      ? `Bloom is connected to Croft.${sidecar}`
      : "Connecting to Croft…";
    return html`<p role="status">${status}</p>`;
  }
}

customElements.define("bloom-gallery", BloomGallery);

declare global {
  interface HTMLElementTagNameMap {
    "bloom-gallery": BloomGallery;
  }
}
