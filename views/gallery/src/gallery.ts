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
  folderName,
  jumpTarget,
  layout,
  move,
  positionsIn,
  type Row,
  rowOf,
  sectionOf,
  TILE_SIZES,
} from "@srctool/bloom-shared";
import { css, html, LitElement, nothing, type PropertyValues } from "lit";

const GAP = 8;
const PADDING = 12;
/** Rows beyond the screen, on each side, whose thumbnails are asked for early. */
const MARGIN_ROWS = 3;
/** A pause in typing before the name filter is applied. */
const TYPING_MS = 200;
const ARROWS: Record<string, Direction> = {
  ArrowLeft: "left",
  ArrowRight: "right",
  ArrowUp: "up",
  ArrowDown: "down",
};

/** What the grid reads about items; `GridWindow` provides it. */
export interface Tiles {
  item(position: number): Item | undefined;
  thumb(id: string): string | null | undefined;
}

/** What's remembered about the grid (FR-5). */
export interface GridState {
  collapsed: string[];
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

export class BloomGallery extends LitElement {
  static override properties = {
    folder: { attribute: false },
    query: { state: true },
    size: { type: Number },
    collapsed: { attribute: false },
    selected: { state: true },
    columns: { state: true },
  };

  static override styles = css`
    :host {
      display: flex;
      flex-direction: column;
      height: 100vh;
      font-family: system-ui, sans-serif;
      font-size: 13px;
    }
    header {
      display: flex;
      justify-content: space-between;
      gap: 1rem;
      padding: 8px ${PADDING}px;
      flex-wrap: wrap;
    }
    .controls {
      display: flex;
      flex-wrap: wrap;
      gap: 12px;
    }
    lit-virtualizer {
      flex: 1;
      outline: none;
    }
    .section,
    .row {
      width: 100%;
      box-sizing: border-box;
      padding: 0 ${PADDING}px;
    }
    .section button {
      width: 100%;
      padding: 8px 0 6px;
      border: 0;
      background: none;
      color: inherit;
      font: inherit;
      font-weight: 600;
      text-align: left;
      cursor: pointer;
    }
    .row {
      display: flex;
      gap: ${GAP}px;
      padding-bottom: ${GAP}px;
    }
    .tile {
      position: relative;
      flex: none;
      border-radius: 6px;
      background: color-mix(in srgb, currentColor 8%, transparent);
      overflow: hidden;
    }
    .tile img {
      width: 100%;
      height: 100%;
      object-fit: contain;
    }
    .tile[aria-selected="true"] {
      outline: 3px solid Highlight;
    }
    .name {
      position: absolute;
      inset: auto 4px 4px;
      overflow: hidden;
      white-space: nowrap;
      text-overflow: ellipsis;
    }
    .badge {
      position: absolute;
      top: 4px;
      right: 4px;
      padding: 1px 6px;
      border-radius: 8px;
      background: rgb(0 0 0 / 60%);
      color: white;
    }
  `;

  declare folder: FolderState | undefined;
  declare private query: FilterEvent;
  declare size: number;
  declare collapsed: Set<string>;
  declare private selected: number | undefined;
  declare private columns: number;
  tiles: Tiles | undefined;

  #rows: Row[] = [];
  #visible: [number, number] = [0, 0];
  #reported = "";
  #indexId: string | undefined;
  #typing: ReturnType<typeof setTimeout> | undefined;
  /** To be revealed once the view has a size again: a layout can hide it. */
  #unrevealed: number | undefined;
  /** Typed but not yet applied. */
  #name: string | undefined;
  #resize = new ResizeObserver(() => this.#measure());

  constructor() {
    super();
    this.folder = undefined;
    this.query = EVERYTHING;
    this.size = 3;
    this.collapsed = new Set();
    this.selected = undefined;
    this.columns = 1;
  }

  override connectedCallback() {
    super.connectedCallback();
    this.#resize.observe(this);
  }

  override disconnectedCallback() {
    this.#resize.disconnect();
    super.disconnectedCallback();
  }

  get remembered(): GridState {
    return { collapsed: [...this.collapsed], size: this.size };
  }

  restore(state: Partial<GridState> | null | undefined) {
    this.collapsed = new Set(state?.collapsed ?? []);
    this.size = state?.size ?? this.size;
    this.#measure();
  }

  /** The filter that's applied, which the carousel reads through too. */
  get filter(): FilterEvent {
    return this.query;
  }

  /** The position of the selected tile. */
  get selection(): number | undefined {
    return this.selected;
  }

  /** Moves the selection without scrolling, for a file that changed position. */
  select(position: number | undefined) {
    this.selected = position;
    this.refresh();
  }

  /** New items or thumbnails arrived. */
  refresh() {
    this.requestUpdate();
    this.renderRoot.querySelector("lit-virtualizer")?.requestUpdate();
  }

  /** Items may have moved: report what's on screen again, even if the rows look the same. */
  invalidate() {
    this.#reported = "";
    this.refresh();
  }

  #measure() {
    const tile = TILE_SIZES[this.size - 1] ?? TILE_SIZES[2];
    this.columns = columnsFor(this.clientWidth - 2 * PADDING, tile, GAP);
    const waiting = this.#unrevealed;
    if (waiting !== undefined && this.clientWidth > 0) {
      this.#unrevealed = undefined;
      this.reveal(waiting).catch((error: unknown) => console.error(error));
    }
  }

  override willUpdate() {
    const folder = this.folder;
    const sections = folder && folder.kind !== "failed" ? folder.sections : [];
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
    this.#rows = layout(sections, this.columns, this.collapsed);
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
    const folder = this.folder;
    if (!folder || folder.kind === "failed") return;
    if (this.clientWidth === 0) {
      this.#unrevealed = position;
      return;
    }
    const section = sectionOf(folder.sections, position);
    if (section !== undefined && this.collapsed.has(section)) this.#toggle(section);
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
  #show(position?: number) {
    const [first, last] = this.#visible;
    const at = position ?? this.selected ?? positionsIn(this.#rows, first, last)[0] ?? 0;
    this.dispatchEvent(new CustomEvent("bloom-open", { detail: at }));
  }

  #menu(position: number, x: number, y: number) {
    const detail = { position, x, y };
    this.dispatchEvent(new CustomEvent("bloom-menu", { detail }));
  }

  /** Scrolls a section to the top, expanding it first if needed (FR-6). */
  async jump(section: string) {
    const folder = this.folder;
    if (!folder || folder.kind === "failed") return;
    const target = jumpTarget(folder.sections, this.columns, this.collapsed, section);
    if (!target) return;
    if (this.collapsed.has(section)) {
      this.collapsed = target.collapsed;
      this.#changed();
    }
    await this.updateComplete;
    const list = this.renderRoot.querySelector("lit-virtualizer");
    await list?.updateComplete;
    list?.element(target.row)?.scrollIntoView({ block: "start" });
  }

  #changed() {
    this.dispatchEvent(new CustomEvent("bloom-state"));
  }

  #toggle(path: string) {
    const collapsed = new Set(this.collapsed);
    if (!collapsed.delete(path)) collapsed.add(path);
    this.collapsed = collapsed;
    this.#changed();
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
    const edge = TILE_SIZES[this.size - 1] ?? TILE_SIZES[2];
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
      style="width:${edge}px;height:${edge}px"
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
      ${url ? html`<img src=${url} alt="" />` : html`<span class="name">${item?.name}</span>`}
      ${item?.kind === "video" ? html`<span class="badge">▶</span>` : nothing}
      ${item?.kind === "audio" ? html`<span class="badge">♪</span>` : nothing}
    </div>`;
  }

  #row = (row: Row) => {
    if (row.kind === "header") {
      return html`<div class="section" role="row">
        <div role="rowheader">
          <button aria-expanded=${!row.collapsed} @click=${() => this.#toggle(row.path)}>
            ${row.collapsed ? "▸" : "▾"} ${folderName(row.path)} (${row.count})
          </button>
        </div>
      </div>`;
    }
    const positions = Array.from({ length: row.count }, (_, i) => row.from + i);
    return html`<div class="row" role="row">${positions.map((p) => this.#tile(p))}</div>`;
  };

  #status(): string {
    switch (this.folder?.kind) {
      case "walking":
        return `Looking for images and videos… ${this.folder.total} found.`;
      case "ready":
        return this.folder.total === 0 ? emptyMessage(this.query) : `${this.folder.total} items`;
      case "failed":
        return `Bloom couldn't open this folder. ${this.folder.message}`;
      default:
        return "Connecting to Croft…";
    }
  }

  override render() {
    return html`<header>
        <span role="status">${this.#status()}</span>
        <div class="controls">
          <button @click=${() => this.#show()}>Carousel</button>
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
      <lit-virtualizer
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
      ></lit-virtualizer>`;
  }
}

customElements.define("bloom-gallery", BloomGallery);

declare global {
  interface HTMLElementTagNameMap {
    "bloom-gallery": BloomGallery;
  }
}
