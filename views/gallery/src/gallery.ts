// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Bloom contributors

/**
 * The grid (B1): sections of thumbnails, virtualized so only what's near the screen is in the
 * DOM (FR-4, FR-5, NFR-2). It shows state and reports what the user does and sees; fetching is
 * `main.ts`'s job.
 */
import "@lit-labs/virtualizer";

import type { VisibilityChangedEvent } from "@lit-labs/virtualizer/events.js";
import type { Filter, FilterEvent, Item } from "@srctool/bloom-protocol";
import {
  columnsFor,
  type Direction,
  EVERYTHING,
  emptyMessage,
  type FolderState,
  flatLayout,
  folderName,
  move,
  positionsIn,
  type Row,
  rowOf,
  scanMessage,
  stepSize,
  TILE_SIZES,
  tileEdge,
} from "@srctool/bloom-shared";
import { css, html, LitElement, nothing, type PropertyValues, svg } from "lit";

/** As in Apple Photos' All Photos: tiles nearly touch and run to the edges. */
const GAP = 2;
const PADDING = 0;
/** Toolbar padding; the grid itself has none. */
const BAR = 12;
/** Wheel distance of a trackpad pinch that makes one size step. */
const PINCH_STEP = 40;
/** Rows beyond the screen, on each side, whose thumbnails are asked for early. */
const MARGIN_ROWS = 6;
/** A pause in typing before the name filter is applied. */
const TYPING_MS = 200;
const ARROWS: Record<string, Direction> = {
  ArrowLeft: "left",
  ArrowRight: "right",
  ArrowUp: "up",
  ArrowDown: "down",
};

/** Stands in for a file that has no thumbnail. */
const FILE = svg`<svg viewBox="0 0 16 16" aria-hidden="true">
  <path d="M3.5 1.5h6l3 3v10h-9z" fill="none" stroke="currentColor" stroke-width="0.8" />
</svg>`;

/** What the grid reads about items; `GridWindow` provides it. */
export interface Tiles {
  item(position: number): Item | undefined;
  thumb(id: string): string | null | undefined;
}

/** What's remembered about the grid (FR-5). */
export interface GridState {
  size: number;
}

/** Fired when the part on screen, or the tile size, changes. */
export interface ShownDetail {
  visible: number[];
  margin: number[];
  size: number;
}

function formatSize(bytes: number): string {
  const units = ["bytes", "kB", "MB", "GB"];
  const unit = Math.min(units.length - 1, Math.floor(Math.log10(Math.max(1, bytes)) / 3));
  return `${(bytes / 1000 ** unit).toFixed(unit ? 1 : 0)} ${units[unit]}`;
}

/** The folder tree's toggle. */
const SIDEBAR = svg`<svg viewBox="0 0 16 16" aria-hidden="true">
  <rect x="1.5" y="2.5" width="13" height="11" rx="2" fill="none" stroke="currentColor" />
  <path d="M6 2.5v11" fill="none" stroke="currentColor" />
</svg>`;

export class BloomGallery extends LitElement {
  static override properties = {
    treeOpen: { type: Boolean },
    folder: { attribute: false },
    root: { attribute: false },
    scope: { attribute: false },
    query: { state: true },
    size: { type: Number },
    selected: { state: true },
    columns: { state: true },
    edge: { state: true },
  };

  static override styles = css`
    :host {
      display: flex;
      flex-direction: column;
      height: 100%;
      font-family: var(--camo-type-body-medium-family, system-ui, sans-serif);
      font-size: var(--camo-type-body-medium-size, 13px);
    }
    header {
      display: flex;
      justify-content: space-between;
      gap: 1rem;
      padding: 8px ${BAR}px;
      flex-wrap: wrap;
    }
    button,
    select,
    input[type="search"] {
      border: 1px solid var(--camo-color-outline-variant, ButtonBorder);
      border-radius: var(--camo-shape-small, 6px);
      background: var(--camo-color-surface-container, ButtonFace);
      color: var(--camo-color-on-surface, ButtonText);
      font: inherit;
    }
    button,
    select {
      cursor: pointer;
    }
    button:disabled {
      opacity: 0.4;
      cursor: default;
    }
    input {
      accent-color: var(--camo-color-primary, AccentColor);
    }
    :focus-visible {
      outline: 2px solid var(--camo-color-primary, Highlight);
    }
    .left {
      display: flex;
      align-items: center;
      gap: 8px;
    }
    .tree {
      display: grid;
      place-items: center;
      width: 28px;
      height: 24px;
      padding: 0;
    }
    .tree svg {
      width: 16px;
      height: 16px;
    }
    .tree[aria-expanded="true"] {
      background: var(--camo-color-secondary-container, ButtonFace);
      color: var(--camo-color-on-secondary-container, ButtonText);
    }
    .views {
      display: flex;
    }
    .views button {
      padding: 2px 12px;
    }
    .views button:first-child {
      border-radius: 6px 0 0 6px;
    }
    .views button:last-child {
      margin-left: -1px;
      border-radius: 0 6px 6px 0;
    }
    .views button[aria-pressed="true"] {
      background: var(--camo-color-primary, Highlight);
      border-color: var(--camo-color-primary, Highlight);
      color: var(--camo-color-on-primary, HighlightText);
    }
    .controls {
      display: flex;
      flex-wrap: wrap;
      gap: 12px;
    }
    lit-virtualizer[hidden] {
      display: none;
    }
    .scan {
      flex: 1;
      display: grid;
      place-content: center;
      justify-items: center;
      gap: 12px;
      color: var(--camo-color-on-surface-variant, GrayText);
    }
    .scan p {
      margin: 0;
    }
    /* No total to fill it to, so it only shows that the scan is moving. */
    .meter {
      position: relative;
      width: 220px;
      height: 4px;
      overflow: hidden;
      border-radius: 2px;
      background: var(--camo-color-surface-container-high, ButtonFace);
    }
    .meter::after {
      content: "";
      position: absolute;
      inset: 0 auto 0 0;
      width: 40%;
      border-radius: 2px;
      background: var(--camo-color-primary, Highlight);
      animation: scan 1.2s ease-in-out infinite;
    }
    @keyframes scan {
      from {
        transform: translateX(-100%);
      }
      to {
        transform: translateX(250%);
      }
    }
    @media (prefers-reduced-motion: reduce) {
      .meter::after {
        animation: none;
        width: 100%;
        opacity: 0.4;
      }
    }
    lit-virtualizer {
      flex: 1;
      min-height: 0;
      outline: none;
    }
    .row {
      box-sizing: border-box;
      padding: 0 ${PADDING}px ${GAP}px;
      display: flex;
      gap: ${GAP}px;
    }
    /* Square, cropped to fill; the name is in the info panel, so none is drawn here. */
    .tile {
      position: relative;
      flex: none;
      min-width: 0;
      overflow: hidden;
      background: var(--camo-color-surface-container, ButtonFace);
      cursor: default;
    }
    .tile img {
      display: block;
      width: 100%;
      height: 100%;
      object-fit: cover;
    }
    .tile svg {
      position: absolute;
      inset: 30%;
      width: 40%;
      height: 40%;
      color: var(--camo-color-on-surface-variant, GrayText);
    }
    .tile[aria-selected="true"] {
      outline: 3px solid var(--camo-color-primary, Highlight);
      outline-offset: -3px;
    }
    .badge {
      position: absolute;
      top: 4px;
      right: 4px;
      padding: 1px 6px;
      border-radius: 8px;
      background: var(--camo-color-inverse-surface, CanvasText);
      color: var(--camo-color-inverse-on-surface, Canvas);
    }
  `;

  declare folder: FolderState | undefined;
  /** The project's name, where the path bar starts. */
  declare root: string;
  /** The folder being shown, if one was chosen. */
  declare scope: string | undefined;
  declare private query: FilterEvent;
  declare size: number;
  /** Whether the folder tree is showing, docked or peeking. */
  declare treeOpen: boolean;
  /** The tile edge that fills the row; set when the width or the size changes. */
  declare private edge: number;
  declare private selected: number | undefined;
  declare private columns: number;
  tiles: Tiles | undefined;

  #rows: Row[] = [];
  #visible: [number, number] = [0, 0];
  #reported = "";
  #indexId: string | undefined;
  #typing: ReturnType<typeof setTimeout> | undefined;
  /** Typed but not yet applied. */
  #name: string | undefined;
  #pinch = 0;
  /** A scan has ended once: later walks show the media straight away (#69 B). */
  #loaded = false;
  #resize = new ResizeObserver(() => this.#measure());

  constructor() {
    super();
    this.treeOpen = false;
    this.folder = undefined;
    this.root = "";
    this.scope = undefined;
    this.query = EVERYTHING;
    this.size = 3;
    this.edge = TILE_SIZES[2];
    this.selected = undefined;
    this.columns = 1;
  }

  override connectedCallback() {
    super.connectedCallback();
    this.#resize.observe(this);
    // A trackpad pinch arrives as a wheel event with ctrlKey set, and the page would zoom unless
    // it's cancelled, so this listener can't be passive.
    this.addEventListener("wheel", this.#wheel, { passive: false });
    window.addEventListener("keydown", this.#zoomKeys);
  }

  override disconnectedCallback() {
    this.#resize.disconnect();
    this.removeEventListener("wheel", this.#wheel);
    window.removeEventListener("keydown", this.#zoomKeys);
    super.disconnectedCallback();
  }

  get remembered(): GridState {
    return { size: this.size };
  }

  restore(state: Partial<GridState> | null | undefined) {
    this.size = state?.size ?? this.size;
    this.#measure();
  }

  /** Another folder: from the top, with nothing selected. */
  restart() {
    this.selected = undefined;
    const list = this.renderRoot.querySelector("lit-virtualizer");
    if (list) list.scrollTop = 0;
    this.invalidate();
  }

  /** New items or thumbnails arrived. */
  /** The position of the selected tile. */
  get selection(): number | undefined {
    return this.selected;
  }

  /** Moves the selection without scrolling, for a file that changed position. */
  select(position: number | undefined) {
    this.selected = position;
    this.refresh();
  }

  refresh() {
    this.requestUpdate();
    this.renderRoot.querySelector("lit-virtualizer")?.requestUpdate();
  }

  /** Items may have moved: report what's on screen again, even if the rows look the same. */
  invalidate() {
    this.#reported = "";
    this.refresh();
  }

  /** Bigger tiles, fewer to a row, or the other way round (FR-4). */
  #zoom(zoom: "in" | "out") {
    const size = stepSize(this.size, zoom);
    if (size === this.size) return;
    this.size = size;
    this.#changed();
  }

  #wheel = (event: WheelEvent) => {
    if (!event.ctrlKey) return;
    event.preventDefault();
    // Pinching out sends a negative delta; add it up so a slow pinch still makes a step.
    this.#pinch -= event.deltaY;
    if (Math.abs(this.#pinch) < PINCH_STEP) return;
    this.#zoom(this.#pinch > 0 ? "in" : "out");
    this.#pinch = 0;
  };

  #zoomKeys = (event: KeyboardEvent) => {
    if (!(event.metaKey || event.ctrlKey) || this.checkVisibility?.() === false) return;
    if (event.key === "=" || event.key === "+") this.#zoom("in");
    else if (event.key === "-" || event.key === "_") this.#zoom("out");
    else return;
    event.preventDefault();
  };

  #measure() {
    const tile = TILE_SIZES[this.size - 1] ?? TILE_SIZES[2];
    const width = this.clientWidth - 2 * PADDING;
    this.columns = columnsFor(width, tile, GAP);
    this.edge = tileEdge(width, this.columns, GAP);
  }

  override willUpdate() {
    const folder = this.folder;
    const total =
      folder && folder.kind !== "failed" ? folder.sections.reduce((n, s) => n + s.count, 0) : 0;
    const indexId = folder && folder.kind !== "failed" ? folder.indexId : undefined;
    // Another filter: positions mean other items, so start from the top with no selection.
    if (indexId !== undefined && indexId !== this.#indexId) {
      if (this.#indexId !== undefined) {
        this.selected = undefined;
        const list = this.renderRoot.querySelector("lit-virtualizer");
        if (list) list.scrollTop = 0;
      }
      this.#indexId = indexId;
    }
    if (folder?.kind === "ready") this.#loaded = true;
    this.#rows = flatLayout(total, this.columns);
  }

  override updated(changed: PropertyValues) {
    if (changed.has("size")) this.#measure();
    this.#report();
  }

  #report() {
    const [first, last] = this.#visible;
    const visible = positionsIn(this.#rows, first, last);
    const margin = [
      ...positionsIn(this.#rows, last + 1, last + MARGIN_ROWS),
      ...positionsIn(this.#rows, first - MARGIN_ROWS, first - 1),
    ];
    const key = `${this.size}:${visible.join()}:${margin.join()}`;
    if (key === this.#reported || visible.length === 0) return;
    this.#reported = key;
    const detail: ShownDetail = { visible, margin, size: this.size };
    this.dispatchEvent(new CustomEvent("bloom-shown", { detail }));
  }

  /** Selects an item and brings it on screen, as when the carousel closes (AC-3). */
  async reveal(position: number) {
    this.selected = position;
    await this.updateComplete;
    const list = this.renderRoot.querySelector("lit-virtualizer");
    const row = rowOf(this.#rows, position);
    if (list && row !== undefined) {
      await list.updateComplete;
      list.element(row)?.scrollIntoView({ block: "nearest" });
    }
    list?.focus({ preventScroll: true });
    this.refresh();
  }

  /** Asks for the carousel on the given item, the selected one or the first on screen. */
  #tree(name: string) {
    this.dispatchEvent(new CustomEvent(name));
  }

  #show(position?: number) {
    const [first, last] = this.#visible;
    const at = position ?? this.selected ?? positionsIn(this.#rows, first, last)[0] ?? 0;
    this.dispatchEvent(new CustomEvent("bloom-open", { detail: at }));
  }

  #menu(position: number, x: number, y: number) {
    const detail = { position, x, y };
    this.dispatchEvent(new CustomEvent("bloom-menu", { detail }));
  }

  #changed() {
    this.dispatchEvent(new CustomEvent("bloom-state"));
  }

  #filter(change: Partial<FilterEvent>) {
    clearTimeout(this.#typing);
    // Changing something else must not lose a name still waiting for the typing pause.
    const typed = this.#name === undefined ? {} : { nameFilter: this.#name };
    this.#name = undefined;
    this.query = { ...this.query, ...typed, ...change };
    this.dispatchEvent(new CustomEvent("bloom-filter", { detail: this.query }));
  }

  #typed(nameFilter: string) {
    clearTimeout(this.#typing);
    this.#name = nameFilter;
    this.#typing = setTimeout(() => this.#filter({}), TYPING_MS);
  }

  #keydown(event: KeyboardEvent) {
    // Keys on a section header belong to its button.
    if (event.composedPath()[0] instanceof HTMLButtonElement) return;
    const direction = ARROWS[event.key];
    if ((event.metaKey || event.ctrlKey) && event.key.toLowerCase() === "i") {
      if (this.selected === undefined) return;
      this.dispatchEvent(new CustomEvent("bloom-open-info", { detail: this.selected }));
    } else if ((event.metaKey || event.ctrlKey) && event.key === "Backspace") {
      if (this.selected === undefined) return;
      this.dispatchEvent(new CustomEvent("bloom-trash", { detail: this.selected }));
    } else if (event.key === "ContextMenu" || (event.shiftKey && event.key === "F10")) {
      if (this.selected === undefined) return;
      const tile = this.renderRoot.querySelector(`#tile-${this.selected}`);
      const box = (tile ?? this).getBoundingClientRect();
      this.#menu(this.selected, box.left + box.width / 2, box.top + box.height / 2);
    } else if (event.key === "Escape") this.selected = undefined;
    else if ((event.key === "Enter" || event.key === " ") && this.selected !== undefined) {
      this.#show(this.selected);
    } else if (direction) {
      this.selected = move(this.#rows, this.selected, direction);
      const row = this.selected === undefined ? undefined : rowOf(this.#rows, this.selected);
      if (row !== undefined) {
        const list = this.renderRoot.querySelector("lit-virtualizer");
        list?.element(row)?.scrollIntoView({ block: "nearest" });
      }
    } else return;
    event.preventDefault();
    this.refresh();
  }

  #tile(position: number) {
    const item = this.tiles?.item(position);
    const url = item && this.tiles?.thumb(item.id);
    const label = item
      ? `${item.name}, ${folderName(item.section)}, ${formatSize(item.size)}`
      : "Loading";
    return html`<div
      class="tile"
      id="tile-${position}"
      role="gridcell"
      aria-label=${label}
      aria-selected=${this.selected === position}
      title=${item?.name ?? ""}
      style="width:${this.edge}px;height:${this.edge}px"
      @click=${() => {
        this.selected = position;
        this.refresh();
      }}
      @dblclick=${() => this.#show(position)}
      @contextmenu=${(event: MouseEvent) => {
        event.preventDefault();
        this.selected = position;
        this.refresh();
        this.#menu(position, event.clientX, event.clientY);
      }}
    >
      ${
        url
          ? html`<img src=${url} alt="" decoding="sync" />`
          : url === null || (item && item.kind !== "image")
            ? FILE
            : nothing
      }
      ${item?.kind === "video" ? html`<span class="badge">▶</span>` : nothing}
      ${item?.kind === "audio" ? html`<span class="badge">♪</span>` : nothing}
    </div>`;
  }

  #row = (row: Row) => {
    const positions = Array.from({ length: row.kind === "tiles" ? row.count : 0 }, (_, i) =>
      row.kind === "tiles" ? row.from + i : 0,
    );
    return html`<div class="row" role="row">${positions.map((p) => this.#tile(p))}</div>`;
  };

  #status(): string {
    switch (this.folder?.kind) {
      case "walking":
        return scanMessage(this.folder, this.#loaded) ? "" : "Looking for images and videos…";
      case "ready":
        return this.folder.total === 0 ? emptyMessage(this.query) : "";
      case "failed":
        return `Bloom couldn't open this folder. ${this.folder.message}`;
      default:
        return scanMessage(this.folder, this.#loaded) ? "" : "Connecting to Croft…";
    }
  }

  #pathbar() {
    const item = this.selected === undefined ? undefined : this.tiles?.item(this.selected);
    return html`<bloom-pathbar
      .root=${this.root}
      .section=${item?.section ?? this.scope ?? ""}
      .file=${item?.name}
    ></bloom-pathbar>`;
  }

  /** The loading screen, in place of the grid until the first scan ends (#69 B). */
  #scanning() {
    const message = scanMessage(this.folder, this.#loaded);
    if (message === undefined) return nothing;
    return html`<div class="scan" role="status">
      <div class="meter" aria-hidden="true"></div>
      <p>${message}</p>
    </div>`;
  }

  override render() {
    return html`<header>
        <div class="left">
          <!-- Hovering or focusing peeks the tree, a click docks it; main.ts owns which (FR-6). -->
          <button
            class="tree"
            aria-label="Folders"
            aria-expanded=${String(this.treeOpen)}
            aria-keyshortcuts="Meta+B Control+B"
            title="Folders (⌘B or Ctrl+B)"
            @pointerenter=${() => this.#tree("bloom-tree-enter")}
            @pointerleave=${() => this.#tree("bloom-tree-leave")}
            @focus=${() => this.#tree("bloom-tree-enter")}
            @blur=${() => this.#tree("bloom-tree-leave")}
            @click=${() => this.#tree("bloom-tree-click")}
          >
            ${SIDEBAR}
          </button>
          <div class="views" role="group" aria-label="View">
            <button aria-pressed="true">Grid</button>
            <button aria-pressed="false" @click=${() => this.#show()}>Carousel</button>
          </div>
        </div>
        <span role="status">${this.#status()}</span>
        <div class="controls">
          <label>
            Show
            <select
              @change=${(event: Event) =>
                this.#filter({ filter: (event.target as HTMLSelectElement).value as Filter })}
            >
              <option value="all">All</option>
              <option value="images">Images</option>
              <option value="videos">Videos</option>
            </select>
          </label>
          <input
            type="search"
            aria-label="Filter by name"
            placeholder="Filter by name"
            @input=${(event: Event) => this.#typed((event.target as HTMLInputElement).value)}
          />
          <label>
            Size
            <input
              type="range"
              min="1"
              max=${TILE_SIZES.length}
              .value=${String(this.size)}
              @input=${(event: Event) => {
                this.size = Number((event.target as HTMLInputElement).value);
                this.#changed();
              }}
            />
          </label>
        </div>
      </header>
      ${this.#scanning()}
      <lit-virtualizer
        ?hidden=${scanMessage(this.folder, this.#loaded) !== undefined}
        scroller
        role="grid"
        aria-label="Images and videos"
        tabindex="0"
        aria-activedescendant=${this.selected === undefined ? "" : `tile-${this.selected}`}
        .items=${this.#rows}
        .renderItem=${this.#row}
        @keydown=${this.#keydown}
        @visibilityChanged=${(event: VisibilityChangedEvent) => {
          this.#visible = [event.first, event.last];
          this.#report();
        }}
      ></lit-virtualizer>
      ${this.#pathbar()}`;
  }
}

customElements.define("bloom-gallery", BloomGallery);

declare global {
  interface HTMLElementTagNameMap {
    "bloom-gallery": BloomGallery;
  }
}
