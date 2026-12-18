// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Bloom contributors

/**
 * The carousel (B3, B4, FR-8, FR-9): one item fitted to the window and a filmstrip, with zoom and
 * pan for images and the webview's player for videos. It shows what it's given and reports what the
 * user asks for; `Carousel` decides which item that is.
 */
import {
  cannotShow,
  fitted,
  type Info,
  infoRows,
  inView,
  keptByControl,
  type Media,
  type Played,
  panned,
  type Range,
  type StripEntry,
  scrollFor,
  speeds,
  togglePlay,
  type Zoom,
  zoomed,
} from "@srctool/bloom-shared";
import { css, html, LitElement, nothing, type PropertyValues, svg } from "lit";
import { keyed } from "lit/directives/keyed.js";
import { repeat } from "lit/directives/repeat.js";
import "./pathbar.js";

/** Loading longer than this shows a spinner over the last image. */
const SLOW_MS = 300;
const STEP = 1.25;
/** A filmstrip cell with its gap, and how many are drawn beyond each edge. */
const CELL = 60;
const BESIDE = 4;

export interface ViewerItem {
  name: string;
  kind: "image" | "video" | "audio";
  /** The folder below the project. */
  section?: string;
}

interface Picture {
  url: string;
  name: string;
  width: number;
  height: number;
}

/** The folder tree's toggle. */
const SIDEBAR = svg`<svg viewBox="0 0 16 16" aria-hidden="true">
  <rect x="1.5" y="2.5" width="13" height="11" rx="2" fill="none" stroke="currentColor" />
  <path d="M6 2.5v11" fill="none" stroke="currentColor" />
</svg>`;

export class BloomViewer extends LitElement {
  static override properties = {
    treeOpen: { type: Boolean },
    item: { attribute: false },
    root: { attribute: false },
    media: { attribute: false },
    thumb: { attribute: false },
    position: { type: Number },
    total: { type: Number },
    strip: { attribute: false },
    picture: { state: true },
    view: { state: true },
    slow: { state: true },
    broken: { state: true },
    notice: { state: true },
    loop: { state: true },
    speed: { state: true },
    info: { attribute: false },
    showInfo: { state: true },
    played: { state: true },
  };

  static override styles = css`
    :host {
      /* Over the grid's column only: a docked folder tree stays beside the carousel. */
      position: absolute;
      inset: 0;
      z-index: 1;
      display: flex;
      flex-direction: column;
      background: var(--camo-color-surface, Canvas);
      color: var(--camo-color-on-surface, CanvasText);
      font-family: var(--camo-type-body-medium-family, system-ui, sans-serif);
      font-size: var(--camo-type-body-medium-size, 13px);
      outline: none;
    }
    :host([hidden]) {
      display: none;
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
    header {
      display: flex;
      align-items: center;
      gap: 8px;
      padding: 8px 12px;
    }
    .notice {
      flex: 1;
    }
    .body {
      display: flex;
      flex: 1;
      min-height: 0;
    }
    aside {
      width: 260px;
      max-width: 40%;
      overflow: auto;
      padding: 8px 12px;
      border-left: 1px solid var(--camo-color-outline-variant, ButtonBorder);
    }
    aside h2 {
      margin: 0 0 8px;
      font-size: 13px;
    }
    aside dt {
      color: var(--camo-color-on-surface-variant, GrayText);
    }
    aside dd {
      margin: 0 0 8px;
      overflow-wrap: anywhere;
      user-select: text;
    }
    .stage {
      position: relative;
      flex: 1;
      overflow: hidden;
      touch-action: none;
    }
    .stage img.soon {
      position: static;
      width: 100%;
      height: 100%;
      object-fit: contain;
      transform: none;
    }
    .stage img {
      position: absolute;
      top: 50%;
      left: 50%;
      max-width: none;
      user-select: none;
    }
    .stage video {
      width: 100%;
      height: 100%;
      object-fit: contain;
    }
    .message {
      position: absolute;
      inset: 0;
      display: grid;
      place-content: center;
      padding: 24px;
      text-align: center;
    }
    .spinner {
      position: absolute;
      top: 12px;
      right: 12px;
      width: 20px;
      height: 20px;
      border: 2px solid var(--camo-color-outline-variant, ButtonBorder);
      border-top-color: currentColor;
      border-radius: 50%;
      animation: turn 0.8s linear infinite;
    }
    @keyframes turn {
      to {
        rotate: 1turn;
      }
    }
    /* An arrow shows only while the pointer is on its own side, or the keys are on it. */
    .side {
      position: absolute;
      top: 0;
      bottom: 0;
      display: flex;
      align-items: center;
      width: 88px;
      padding: 0 8px;
      box-sizing: border-box;
    }
    .previous {
      left: 0;
    }
    .next {
      right: 0;
      justify-content: flex-end;
    }
    .step {
      padding: 12px 8px;
    }
    .step,
    .step:disabled {
      opacity: 0;
    }
    .side:hover .step:enabled,
    .step:focus-visible {
      opacity: 1;
    }
    .strip {
      flex: none;
      width: 100%;
      padding: 8px 0;
      overflow-x: auto;
      overflow-y: hidden;
      border-top: 1px solid var(--camo-color-outline-variant, ButtonBorder);
      background: var(--camo-color-surface-container-low, Canvas);
    }
    /* As long as all the items, centred when they don't fill the strip. */
    .track {
      position: relative;
      height: 56px;
      margin: 0 auto;
    }
    .strip button {
      position: absolute;
      top: 0;
      width: 56px;
      height: 56px;
      padding: 0;
      border: 2px solid transparent;
      background: var(--camo-color-surface-container, ButtonFace);
      overflow: hidden;
    }
    .strip button[aria-current="true"] {
      border-color: var(--camo-color-primary, Highlight);
    }
    .strip img {
      width: 100%;
      height: 100%;
      object-fit: cover;
    }
    .announce {
      position: absolute;
      width: 1px;
      height: 1px;
      overflow: hidden;
      clip-path: inset(50%);
    }
  `;

  /** Whether the folder tree is showing, docked or peeking. */
  declare treeOpen: boolean;
  declare item: ViewerItem | undefined;
  /** The project's name, where the path bar starts. */
  declare root: string;
  declare media: Media | undefined;
  /** A small copy of the item, shown until the file itself has arrived. */
  declare thumb: string | undefined;
  declare position: number;
  declare total: number;
  declare strip: StripEntry[];
  declare private picture: Picture | undefined;
  /** `undefined` while fitted, so it stays fitted as the window changes. */
  declare private view: Zoom | undefined;
  declare private slow: boolean;
  declare private broken: boolean;
  declare private notice: string;
  /** Loop and speed stay as chosen from one video to the next. */
  declare private loop: boolean;
  declare private speed: number;
  declare info: Info | undefined;
  declare private showInfo: boolean;
  /** The video on screen, once the player knows its size and length. */
  declare private played: (Played & { url: string }) | undefined;

  #wanted: string | undefined;
  #timer: ReturnType<typeof setTimeout> | undefined;
  #box = { width: 0, height: 0 };
  #drag: { x: number; y: number } | undefined;
  #resize = new ResizeObserver((entries) => {
    for (const entry of entries) {
      if (entry.target.classList.contains("strip")) this.#follow();
      else {
        this.#box = entry.contentRect;
        this.requestUpdate();
      }
    }
  });
  /** What the strip last asked for. */
  #range: Range = { from: 0, to: 0 };

  constructor() {
    super();
    this.treeOpen = false;
    this.item = undefined;
    this.root = "";
    this.media = undefined;
    this.thumb = undefined;
    this.position = 0;
    this.total = 0;
    this.strip = [];
    this.picture = undefined;
    this.view = undefined;
    this.slow = false;
    this.broken = false;
    this.notice = "";
    this.loop = false;
    this.speed = 1;
    this.info = undefined;
    this.showInfo = false;
    this.played = undefined;
    this.addEventListener("keydown", (event) => this.#keydown(event));
  }

  override connectedCallback() {
    super.connectedCallback();
    // Focusable, to take the keys. Not in the constructor: an element may not add attributes there.
    this.tabIndex = -1;
  }

  override firstUpdated() {
    for (const each of this.renderRoot.querySelectorAll(".stage, .strip")) {
      this.#resize.observe(each);
    }
  }

  override updated(changed: PropertyValues) {
    if (changed.has("position") || changed.has("total")) this.#follow();
  }

  /** Keeps the shown item in view in the strip; scrolling by hand leaves it where it is. */
  #follow() {
    const strip = this.renderRoot.querySelector<HTMLElement>(".strip");
    if (!strip?.clientWidth) return;
    const to = scrollFor(this.position, strip.scrollLeft, strip.clientWidth, CELL);
    if (to !== undefined) strip.scrollLeft = to;
    this.#see();
  }

  #see() {
    const strip = this.renderRoot.querySelector<HTMLElement>(".strip");
    if (!strip?.clientWidth) return;
    const range = inView(strip.scrollLeft, strip.clientWidth, CELL, this.total, BESIDE);
    if (range.from === this.#range.from && range.to === this.#range.to) return;
    this.#range = range;
    this.#emit("bloom-range", range);
  }

  override disconnectedCallback() {
    this.#resize.disconnect();
    clearTimeout(this.#timer);
    super.disconnectedCallback();
  }

  override willUpdate(changed: PropertyValues) {
    if (changed.has("item") || changed.has("media")) this.#load();
  }

  get #url(): string | undefined {
    const { item, media } = this;
    return item && item.kind !== "audio" && media && "url" in media ? media.url : undefined;
  }

  /** The new image replaces the old one only once it has arrived, so stepping doesn't flash. */
  #load() {
    const { item, media } = this;
    const url = this.#url;
    if (url === this.#wanted) return;
    // The player of the file being left goes away; keep the keys working if it had them.
    if (this.shadowRoot?.activeElement?.tagName === "VIDEO") this.focus();
    this.#wanted = url;
    this.#arrived();
    this.broken = false;
    this.notice = "";
    if (url === undefined) {
      // Still waiting for the address: keep the last picture. Otherwise there's none to show.
      if (item && (item.kind !== "image" || media)) this.picture = undefined;
      return;
    }
    this.#waiting();
    if (item?.kind === "video") {
      this.picture = undefined;
      return;
    }
    const name = item?.name ?? "";
    const loading = new Image();
    loading.onload = () => {
      if (url !== this.#wanted) return;
      this.#arrived();
      this.view = undefined;
      this.picture = { url, name, width: loading.naturalWidth, height: loading.naturalHeight };
    };
    loading.onerror = () => {
      if (url !== this.#wanted) return;
      this.#failed();
    };
    loading.src = url;
  }

  #waiting() {
    clearTimeout(this.#timer);
    this.#timer = setTimeout(() => {
      this.slow = true;
    }, SLOW_MS);
  }

  #arrived() {
    clearTimeout(this.#timer);
    this.slow = false;
  }

  #failed() {
    this.#arrived();
    this.picture = undefined;
    this.broken = true;
  }

  get #video(): HTMLVideoElement | null {
    return this.renderRoot.querySelector("video");
  }

  #emit(name: string, detail?: unknown) {
    this.dispatchEvent(new CustomEvent(name, { detail }));
  }

  /** Whether the info panel is open: only then is there anything to read about the file. */
  get infoOpen(): boolean {
    return this.showInfo;
  }

  toggleInfo(open = !this.showInfo) {
    this.showInfo = open;
    this.#emit("bloom-info");
  }

  get #zoom(): Zoom | undefined {
    return this.picture && (this.view ?? fitted(this.picture, this.#box));
  }

  #zoomTo(scale: number, anchor = { x: 0, y: 0 }) {
    const zoom = this.#zoom;
    if (zoom && this.picture) this.view = zoomed(zoom, scale, anchor, this.picture, this.#box);
  }

  #zoomBy(factor: number, anchor?: { x: number; y: number }) {
    const zoom = this.#zoom;
    if (zoom) this.#zoomTo(zoom.scale * factor, anchor);
  }

  #pan(dx: number, dy: number) {
    const zoom = this.#zoom;
    if (zoom && this.picture) this.view = panned(zoom, dx, dy, this.picture, this.#box);
  }

  async #fullScreen() {
    try {
      if (document.fullscreenElement) await document.exitFullscreen();
      else await this.requestFullscreen();
    } catch {
      // The host's sandbox decides; plugin API v0 has no call of its own for this.
      this.notice = "Full screen isn't available here.";
    }
  }

  #keydown(event: KeyboardEvent) {
    const target = event.composedPath()[0] as Element;
    const command = event.metaKey || event.ctrlKey;
    if (!command && keptByControl(event.key, target.tagName)) return;
    const video = this.#video;
    if (command && event.key.toLowerCase() === "i") this.toggleInfo();
    else if (command && event.key === "Backspace") this.#emit("bloom-trash");
    else if (event.key === "ContextMenu" || (event.shiftKey && event.key === "F10")) {
      const box = this.getBoundingClientRect();
      this.#emit("bloom-menu", { x: box.left + box.width / 2, y: box.top + box.height / 2 });
    } else if (command && (event.key === "+" || event.key === "=")) this.#zoomBy(STEP);
    else if (command && event.key === "-") this.#zoomBy(1 / STEP);
    else if (command || event.altKey) return;
    else if (video && (event.key === " " || event.key === "Enter")) togglePlay(video);
    else if (event.key === "ArrowLeft") this.#emit("bloom-step", -1);
    else if (event.key === "ArrowRight") this.#emit("bloom-step", 1);
    else if (event.key === "Escape") this.#emit("bloom-close");
    else if (event.key === "0") this.view = undefined;
    else if (event.key === "1") this.#zoomTo(1);
    else if (event.key.toLowerCase() === "f") this.#fullScreen();
    else return;
    event.preventDefault();
  }

  /** A pinch arrives as a wheel with Ctrl; a plain scroll pans. */
  #wheel = {
    handleEvent: (event: WheelEvent) => {
      event.preventDefault();
      if (!event.ctrlKey && !event.metaKey) {
        this.#pan(-event.deltaX, -event.deltaY);
        return;
      }
      const box = (event.currentTarget as Element).getBoundingClientRect();
      this.#zoomBy(Math.exp(-event.deltaY / 100), {
        x: event.clientX - box.left - box.width / 2,
        y: event.clientY - box.top - box.height / 2,
      });
    },
    passive: false,
  };

  #down(event: PointerEvent) {
    if (event.button !== 0 || (event.target as Element).closest("button, video")) return;
    (event.currentTarget as Element).setPointerCapture(event.pointerId);
    this.#drag = { x: event.clientX, y: event.clientY };
  }

  #move(event: PointerEvent) {
    if (!this.#drag) return;
    this.#pan(event.clientX - this.#drag.x, event.clientY - this.#drag.y);
    this.#drag = { x: event.clientX, y: event.clientY };
  }

  /** The webview's own controls give play, pause, scrubbing and volume; loop and speed are ours. */
  #player(url: string, name: string) {
    return keyed(
      url,
      html`<video
        src=${url}
        aria-label=${name}
        controls
        playsinline
        preload="auto"
        .loop=${this.loop}
        .defaultPlaybackRate=${this.speed}
        .playbackRate=${this.speed}
        @loadedmetadata=${(event: Event) => {
          const video = event.target as HTMLVideoElement;
          if (cannotShow(video)) {
            this.#failed();
            return;
          }
          const { videoWidth: width, videoHeight: height, duration } = video;
          this.played = { url, width, height, durationMs: duration * 1000 };
        }}
        @loadeddata=${this.#arrived}
        @canplay=${this.#arrived}
        @playing=${this.#arrived}
        @waiting=${this.#waiting}
        @error=${this.#failed}
        @ratechange=${(event: Event) => {
          this.speed = (event.target as HTMLVideoElement).playbackRate;
        }}
      ></video>`,
    );
  }

  #picture() {
    const { picture, item, media, thumb } = this;
    const zoom = this.#zoom;
    const failed = this.broken || (media && "error" in media);
    // Stepping shows the next item at once, soft, and sharpens when its file is here.
    if (thumb && item?.kind === "image" && !failed && (!picture || picture.url !== this.#url)) {
      return html`<img class="soon" src=${thumb} alt=${item.name} draggable="false" />`;
    }
    if (picture && zoom) {
      return html`<img
        src=${picture.url}
        alt=${picture.name}
        draggable="false"
        style="width:${picture.width * zoom.scale}px;translate:calc(-50% + ${zoom.x}px) calc(-50% + ${zoom.y}px)"
      />`;
    }
    if (!item) return nothing;
    if (media && "error" in media) {
      return html`<div class="message">Couldn't show ${item.name}.<br />${media.error}</div>`;
    }
    if (this.broken) {
      const what = item.kind === "video" ? "play" : "show";
      return html`<div class="message">Couldn't ${what} ${item.name}.</div>`;
    }
    const url = this.#url;
    if (item.kind === "video") return url ? this.#player(url, item.name) : nothing;
    if (item.kind === "audio") {
      return html`<div class="message">Bloom can't play ${item.name} yet.</div>`;
    }
    return nothing;
  }

  #imageTools() {
    return html`<button @click=${() => {
      this.view = undefined;
    }}>Fit</button>
      <button @click=${() => this.#zoomTo(1)}>100%</button>`;
  }

  #videoTools() {
    return html`<label>
        <input
          type="checkbox"
          .checked=${this.loop}
          @change=${(event: Event) => {
            this.loop = (event.target as HTMLInputElement).checked;
          }}
        />
        Loop
      </label>
      <label>
        Speed
        <select
          @change=${(event: Event) => {
            this.speed = Number((event.target as HTMLSelectElement).value);
          }}
        >
          ${speeds(this.speed).map(
            (speed) =>
              html`<option value=${speed} .selected=${speed === this.speed}>${speed}×</option>`,
          )}
        </select>
      </label>`;
  }

  #panel() {
    const { info } = this;
    const played = this.played && this.played.url === this.#url ? this.played : undefined;
    let content = html`<p>Reading…</p>`;
    if (info && "error" in info) content = html`<p>Couldn't read this file's information.</p>`;
    else if (info) {
      content = html`<dl>
        ${infoRows(info, played).map(([label, value]) => html`<dt>${label}</dt><dd>${value}</dd>`)}
      </dl>`;
    }
    return html`<aside aria-label="Info"><h2>Info</h2>${content}</aside>`;
  }

  override render() {
    const name = this.item?.name ?? "";
    const place = `${this.position + 1} of ${this.total}`;
    return html`<header>
        <!-- The same toggle as the grid's; the gallery's view decides what it does (FR-6). -->
        <button
          class="tree"
          aria-label="Folders"
          aria-expanded=${String(this.treeOpen)}
          aria-keyshortcuts="Meta+B Control+B"
          title="Folders (⌘B or Ctrl+B)"
          @pointerenter=${() => this.#emit("bloom-tree-enter")}
          @pointerleave=${() => this.#emit("bloom-tree-leave")}
          @focus=${() => this.#emit("bloom-tree-enter")}
          @blur=${() => this.#emit("bloom-tree-leave")}
          @click=${() => this.#emit("bloom-tree-click")}
        >
          ${SIDEBAR}
        </button>
        <div class="views" role="group" aria-label="View">
          <button aria-pressed="false" @click=${() => this.#emit("bloom-close")}>Grid</button>
          <button aria-pressed="true">Carousel</button>
        </div>
        <span class="notice" role="status">${this.notice}</span>
        ${this.item?.kind === "video" ? this.#videoTools() : this.#imageTools()}
        <button aria-pressed=${this.showInfo} @click=${() => this.toggleInfo()}>Info</button>
        <button @click=${() => this.#fullScreen()}>Full screen</button>
      </header>
      <div class="body">
      <div
        class="stage"
        @contextmenu=${(event: MouseEvent) => {
          event.preventDefault();
          this.#emit("bloom-menu", { x: event.clientX, y: event.clientY });
        }}
        @wheel=${this.#wheel}
        @pointerdown=${this.#down}
        @pointermove=${this.#move}
        @pointerup=${() => {
          this.#drag = undefined;
        }}
        @pointercancel=${() => {
          this.#drag = undefined;
        }}
      >
        ${this.#picture()}
        ${this.slow ? html`<div class="spinner" role="progressbar" aria-label="Loading"></div>` : nothing}
        <div class="side previous">
        <button
          class="step"
          aria-label="Previous"
          ?disabled=${this.position <= 0}
          @click=${() => this.#emit("bloom-step", -1)}
        >‹</button>
        </div>
        <div class="side next">
        <button
          class="step"
          aria-label="Next"
          ?disabled=${this.position >= this.total - 1}
          @click=${() => this.#emit("bloom-step", 1)}
        >›</button>
        </div>
      </div>
      ${this.showInfo ? this.#panel() : nothing}
      </div>
      <div
        class="strip"
        @scroll=${this.#see}
        @wheel=${(event: WheelEvent) => {
          // A mouse wheel only turns one way: let it slide the strip.
          if (Math.abs(event.deltaY) <= Math.abs(event.deltaX)) return;
          (event.currentTarget as Element).scrollLeft += event.deltaY;
          event.preventDefault();
        }}
      >
        <div class="track" style="width:${this.total * CELL}px">
          ${repeat(
            this.strip,
            (entry) => entry.position,
            (entry) => html`<button
              tabindex="-1"
              style="left:${entry.position * CELL}px"
              aria-label=${entry.item?.name ?? "Loading"}
              aria-current=${entry.position === this.position ? "true" : "false"}
              @click=${() => this.#emit("bloom-goto", entry.position)}
            >
              ${
                entry.thumb
                  ? html`<img src=${entry.thumb} alt="" decoding="sync" />`
                  : { video: "▶", audio: "♪", image: nothing }[entry.item?.kind ?? "image"]
              }
            </button>`,
          )}
        </div>
      </div>
      <bloom-pathbar .root=${this.root} .section=${this.item?.section ?? ""} .file=${this.item?.name}></bloom-pathbar>
      <div class="announce" aria-live="polite">${this.total ? `${place}, ${name}` : ""}</div>`;
  }
}

customElements.define("bloom-viewer", BloomViewer);

declare global {
  interface HTMLElementTagNameMap {
    "bloom-viewer": BloomViewer;
  }
}
