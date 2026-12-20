// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Bloom contributors

/**
 * The info panel's content (B5, FR-10): what the sidecar knows about the selected file, put into
 * words. The panel's place, on the right and docked or peeking, belongs to the gallery's view.
 */
import { type Info, infoRows, type Played } from "@srctool/bloom-shared";
import { css, html, LitElement } from "lit";

export class BloomInfo extends LitElement {
  static override properties = {
    info: { attribute: false },
    played: { attribute: false },
    empty: { type: Boolean },
  };

  static override styles = css`
    :host {
      display: block;
      box-sizing: border-box;
      height: 100%;
      overflow: auto;
      padding: 12px;
      font-family: var(--camo-type-body-medium-family, system-ui, sans-serif);
      font-size: var(--camo-type-body-medium-size, 13px);
      color: var(--camo-color-on-surface, CanvasText);
    }
    h2 {
      margin: 0 0 8px;
      font-size: 13px;
    }
    dt {
      color: var(--camo-color-on-surface-variant, GrayText);
    }
    dd {
      margin: 0 0 8px;
      overflow-wrap: anywhere;
      user-select: text;
    }
    p {
      margin: 0;
      color: var(--camo-color-on-surface-variant, GrayText);
    }
  `;

  declare info: Info | undefined;
  /** What only the player knows about a video, for the file shown in the carousel. */
  declare played: Played | undefined;
  /** Nothing is selected, so there's nothing to read. */
  declare empty: boolean;

  constructor() {
    super();
    this.info = undefined;
    this.played = undefined;
    this.empty = true;
  }

  override render() {
    const { info } = this;
    let content = html`<p>Reading…</p>`;
    if (this.empty) content = html`<p>Select a picture or video to see its details.</p>`;
    else if (info && "error" in info) content = html`<p>Couldn't read this file's information.</p>`;
    else if (info) {
      content = html`<dl>
        ${infoRows(info, this.played).map(([label, value]) => html`<dt>${label}</dt><dd>${value}</dd>`)}
      </dl>`;
    }
    return html`<h2>Info</h2>${content}`;
  }
}

customElements.define("bloom-info", BloomInfo);

declare global {
  interface HTMLElementTagNameMap {
    "bloom-info": BloomInfo;
  }
}
