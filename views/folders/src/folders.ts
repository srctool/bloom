// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Bloom contributors

/**
 * The folders list (B2, FR-6): every section with its count, in the grid's order. It shows state
 * and reports which folder was chosen; telling the grid is `main.ts`'s job.
 */
import type { FilterEvent } from "@srctool/bloom-protocol";
import { EVERYTHING, emptyMessage, type FolderState, folderName } from "@srctool/bloom-shared";
import { css, html, LitElement, nothing } from "lit";

/** Fired when a folder is chosen. */
export interface JumpDetail {
  section: string;
}

export class BloomFolders extends LitElement {
  static override properties = {
    folder: { attribute: false },
    query: { attribute: false },
    current: { state: true },
  };

  static override styles = css`
    :host {
      display: block;
      height: 100vh;
      overflow: auto;
      font-family: system-ui, sans-serif;
      font-size: 13px;
    }
    p {
      margin: 8px 12px;
    }
    ul {
      margin: 0;
      padding: 4px;
      list-style: none;
    }
    button {
      display: flex;
      justify-content: space-between;
      gap: 8px;
      width: 100%;
      padding: 4px 8px;
      border: 0;
      border-radius: 6px;
      background: none;
      color: inherit;
      font: inherit;
      text-align: left;
      cursor: pointer;
    }
    button:hover,
    button[aria-current="true"] {
      background: color-mix(in srgb, currentColor 10%, transparent);
    }
    .path {
      overflow: hidden;
      white-space: nowrap;
      text-overflow: ellipsis;
    }
    .count {
      opacity: 0.6;
    }
  `;

  declare folder: FolderState | undefined;
  /** What the counts are filtered by, as the grid is. */
  declare query: FilterEvent;
  declare private current: string | undefined;

  constructor() {
    super();
    this.folder = undefined;
    this.query = EVERYTHING;
    this.current = undefined;
  }

  #choose(section: string) {
    this.current = section;
    const detail: JumpDetail = { section };
    this.dispatchEvent(new CustomEvent("bloom-jump", { detail }));
  }

  #status(): string | undefined {
    const folder = this.folder;
    if (!folder) return "Connecting to Croft…";
    if (folder.kind === "failed") return `Bloom couldn't open this folder. ${folder.message}`;
    if (folder.sections.length > 0) return undefined;
    return folder.kind === "walking" ? "Looking for folders…" : emptyMessage(this.query);
  }

  override render() {
    const status = this.#status();
    const folder = this.folder;
    const sections = folder && folder.kind !== "failed" ? folder.sections : [];
    return html`${status ? html`<p role="status">${status}</p>` : nothing}
      <nav aria-label="Folders">
        <ul>
          ${sections.map(
            ({ path, count }) => html`<li>
              <button
                title=${folderName(path)}
                aria-current=${this.current === path ? "true" : "false"}
                @click=${() => this.#choose(path)}
              >
                <span class="path">${folderName(path)}</span>
                <span class="count">${count}</span>
              </button>
            </li>`,
          )}
        </ul>
      </nav>`;
  }
}

customElements.define("bloom-folders", BloomFolders);

declare global {
  interface HTMLElementTagNameMap {
    "bloom-folders": BloomFolders;
  }
}
