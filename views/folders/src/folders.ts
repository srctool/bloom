// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Bloom contributors

/**
 * The folder tree (B2, FR-6): the folders with their counts, in the grid's order. It shows state
 * and reports which folder was chosen; the gallery's view docks or peeks it and filters by it.
 */
import type { FilterEvent } from "@srctool/bloom-protocol";
import {
  EVERYTHING,
  emptyMessage,
  type FolderNode,
  type FolderState,
  folderTree,
} from "@srctool/bloom-shared";
import { css, html, LitElement, nothing } from "lit";

/** Fired when a folder is chosen. */
export interface JumpDetail {
  /** `undefined` for everything. */
  section: string | undefined;
}

const FOLDER = html`<svg viewBox="0 0 16 16" aria-hidden="true">
  <path
    d="M1 4a1.5 1.5 0 0 1 1.5-1.5h3.6l1.6 1.8h5.8A1.5 1.5 0 0 1 15 5.8v6.7a1.5 1.5 0 0 1-1.5 1.5h-11A1.5 1.5 0 0 1 1 12.5z"
    fill="currentColor"
  />
</svg>`;

export class BloomFolders extends LitElement {
  static override properties = {
    folder: { attribute: false },
    root: { attribute: false },
    query: { attribute: false },
    current: { state: true },
    open: { state: true },
  };

  /* Finder's sidebar: compact rows, a chevron, a folder, the name, and a soft highlight. */
  static override styles = css`
    :host {
      display: block;
      height: 100%;
      overflow: auto;
      font-family: var(--camo-type-body-medium-family, system-ui, sans-serif);
      font-size: var(--camo-type-body-medium-size, 13px);
      background: var(--camo-color-surface-container-low, Canvas);
      color: var(--camo-color-on-surface, CanvasText);
      user-select: none;
    }
    p {
      margin: 8px 12px;
    }
    ul {
      margin: 0;
      padding: 0;
      list-style: none;
    }
    nav {
      padding: 6px 8px;
    }
    .folder {
      display: flex;
      align-items: center;
      height: 28px;
      padding: 0 8px 0 calc(var(--depth) * 16px + 2px);
      border-radius: 6px;
    }
    .folder:hover {
      background: var(--camo-color-surface-container-high, ButtonFace);
    }
    .folder.current {
      background: var(--camo-color-secondary-container, Highlight);
      color: var(--camo-color-on-secondary-container, HighlightText);
    }
    button {
      border: 0;
      background: none;
      color: inherit;
      font: inherit;
      cursor: default;
    }
    .toggle,
    .leaf {
      display: grid;
      place-items: center;
      flex: none;
      width: 18px;
      height: 100%;
      padding: 0;
    }
    .toggle svg {
      width: 10px;
      height: 10px;
      opacity: 0.6;
    }
    .toggle[aria-expanded="true"] svg {
      rotate: 90deg;
    }
    .choose {
      display: flex;
      flex: 1;
      align-items: center;
      gap: 6px;
      min-width: 0;
      height: 100%;
      padding: 0;
      text-align: left;
    }
    .choose svg {
      flex: none;
      width: 16px;
      height: 16px;
      color: var(--camo-color-primary, Highlight);
    }
    .path {
      flex: 1;
      overflow: hidden;
      white-space: nowrap;
      text-overflow: ellipsis;
    }
    .count {
      font-size: var(--camo-type-label-small-size, 11px);
      opacity: 0.6;
    }
    :focus-visible {
      outline: 2px solid var(--camo-color-primary, Highlight);
      outline-offset: -2px;
    }
  `;

  declare folder: FolderState | undefined;
  /** The project's name, for the row that shows everything. */
  declare root: string;
  /** What the counts are filtered by, as the grid is. */
  declare query: FilterEvent;
  declare private current: string | undefined;
  /** The paths of the folders showing their subfolders; the tree starts closed. */
  declare private open: Set<string>;

  constructor() {
    super();
    this.folder = undefined;
    this.root = "";
    this.query = EVERYTHING;
    this.current = undefined;
    this.open = new Set();
  }

  #choose(section: string | undefined) {
    this.current = section;
    const detail: JumpDetail = { section };
    this.dispatchEvent(new CustomEvent("bloom-jump", { detail }));
  }

  /** Arrows walk the visible rows; → opens a folder and ← closes it. */
  #keydown = (event: KeyboardEvent) => {
    const rows = [...this.renderRoot.querySelectorAll<HTMLButtonElement>(".choose")];
    const at = rows.indexOf(this.shadowRoot?.activeElement as HTMLButtonElement);
    if (at < 0) return;
    const path = rows[at]?.dataset.path;
    if (event.key === "ArrowDown" || event.key === "ArrowUp") {
      rows[at + (event.key === "ArrowDown" ? 1 : -1)]?.focus();
    } else if (event.key === "ArrowRight" && path !== undefined && !this.open.has(path)) {
      this.#toggle(path);
    } else if (event.key === "ArrowLeft" && path !== undefined && this.open.has(path)) {
      this.#toggle(path);
    } else {
      return;
    }
    event.preventDefault();
  };

  #status(): string | undefined {
    const folder = this.folder;
    if (!folder) return "Connecting to Croft…";
    if (folder.kind === "failed") return `Bloom couldn't open this folder. ${folder.message}`;
    if (folder.sections.length > 0) return undefined;
    return folder.kind === "walking" ? "Looking for folders…" : emptyMessage(this.query);
  }

  #toggle(path: string) {
    const open = new Set(this.open);
    if (!open.delete(path)) open.add(path);
    this.open = open;
  }

  #node(node: FolderNode, depth: number): unknown {
    const { name, path, count, children } = node;
    const open = this.open.has(path);
    return html`<li
      role="treeitem"
      aria-level=${depth + 1}
      aria-expanded=${children.length > 0 ? String(open) : nothing}
      aria-selected=${String(this.current === path)}
    >
      <div class="folder ${this.current === path ? "current" : ""}" style="--depth:${depth}">
        ${
          children.length > 0
            ? html`<button
                class="toggle"
                aria-label=${`${open ? "Collapse" : "Expand"} ${name}`}
                aria-expanded=${open}
                @click=${() => this.#toggle(path)}
              >
                <svg viewBox="0 0 10 10" aria-hidden="true">
                  <path d="M3 1l4 4-4 4" fill="none" stroke="currentColor" stroke-width="1.6" />
                </svg>
              </button>`
            : html`<span class="leaf"></span>`
        }
        <button
          class="choose"
          data-path=${path}
          title=${path || name}
          aria-current=${this.current === path ? "true" : "false"}
          @click=${() => this.#choose(path)}
        >
          ${FOLDER}
          <span class="path">${name}</span>
          <span class="count">${count}</span>
        </button>
      </div>
      ${open ? html`<ul role="group">${children.map((child) => this.#node(child, depth + 1))}</ul>` : nothing}
    </li>`;
  }

  override render() {
    const status = this.#status();
    const folder = this.folder;
    const sections = folder && folder.kind !== "failed" ? folder.sections : [];
    return html`${status ? html`<p role="status">${status}</p>` : nothing}
      <nav aria-label="Folders" @keydown=${this.#keydown}>
        <ul role="tree" aria-label="Folders">
          ${
            sections.length > 0
              ? html`<li role="treeitem" aria-level="1" aria-selected=${String(this.current === undefined)}>
                  <div class="folder ${this.current === undefined ? "current" : ""}" style="--depth:0">
                    <span class="leaf"></span>
                    <button
                      class="choose"
                      data-all
                      title=${this.root || "All"}
                      aria-current=${this.current === undefined ? "true" : "false"}
                      @click=${() => this.#choose(undefined)}
                    >
                      ${FOLDER}
                      <span class="path">${this.root || "All"}</span>
                      <span class="count">${sections.reduce((sum, each) => sum + each.count, 0)}</span>
                    </button>
                  </div>
                </li>`
              : nothing
          }
          ${folderTree(sections).map((node) => this.#node(node, 0))}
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
