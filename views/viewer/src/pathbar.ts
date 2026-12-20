// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Bloom contributors

/** Finder's path bar: the folders down to the selected file, and its name. */
import { crumbs } from "@srctool/bloom-shared";
import { css, html, LitElement, svg } from "lit";

const FOLDER = svg`<path d="M1 4a1.5 1.5 0 0 1 1.5-1.5h3.6l1.6 1.8h5.8A1.5 1.5 0 0 1 15 5.8v6.7a1.5 1.5 0 0 1-1.5 1.5h-11A1.5 1.5 0 0 1 1 12.5z" fill="currentColor" />`;
const FILE = svg`<path d="M3.5 1.5h6l3 3v10h-9z" fill="none" stroke="currentColor" stroke-width="1.2" />`;

export class BloomPathbar extends LitElement {
  static override properties = {
    root: {},
    section: {},
    file: {},
  };

  static override styles = css`
    :host {
      display: flex;
      align-items: center;
      gap: 12px;
      flex: none;
      min-width: 0;
      padding: 4px 12px;
      border-top: 1px solid var(--camo-color-outline-variant, ButtonBorder);
      background: var(--camo-color-surface-container-low, Canvas);
      color: var(--camo-color-on-surface-variant, GrayText);
      font-size: var(--camo-type-body-small-size, 12px);
      user-select: text;
    }
    ol {
      flex: 1;
      min-width: 0;
      display: flex;
      align-items: center;
      margin: 0;
      padding: 0;
      list-style: none;
      white-space: nowrap;
    }
    li {
      display: flex;
      align-items: center;
      gap: 4px;
      min-width: 0;
    }
    li + li::before {
      content: "›";
      padding: 0 6px 0 2px;
    }
    /* Only long names give way, as in Finder; the file's name last. */
    li.short {
      flex-shrink: 0;
    }
    li:last-child {
      flex-shrink: 0.2;
    }
    span {
      overflow: hidden;
      text-overflow: ellipsis;
    }
    svg {
      flex: none;
      width: 14px;
      height: 14px;
    }
    .folder svg {
      color: var(--camo-color-primary, Highlight);
    }
  `;

  declare root: string;
  declare section: string;
  declare file: string | undefined;

  constructor() {
    super();
    this.root = "";
    this.section = "";
    this.file = undefined;
  }

  override render() {
    return html`<ol aria-label="Path">
      ${crumbs(this.root, this.section, this.file).map(
        ({ name, folder }) => html`<li
          class="${folder ? "folder" : "file"} ${name.length <= 20 ? "short" : ""}"
          title=${name}
        >
          <svg viewBox="0 0 16 16" aria-hidden="true">${folder ? FOLDER : FILE}</svg>
          <span>${name}</span>
        </li>`,
      )}
    </ol>`;
  }
}

customElements.define("bloom-pathbar", BloomPathbar);

declare global {
  interface HTMLElementTagNameMap {
    "bloom-pathbar": BloomPathbar;
  }
}
