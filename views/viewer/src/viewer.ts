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
  keptByControl,
  type Media,
  type Played,
  panned,
  type StripEntry,
  speeds,
  togglePlay,
  type Zoom,
  zoomed,
} from "@srctool/bloom-shared";
import { css, html, LitElement, nothing, type PropertyValues } from "lit";
import { keyed } from "lit/directives/keyed.js";

/** Loading longer than this shows a spinner over the last image. */
const SLOW_MS = 300;
const STEP = 1.25;

export interface ViewerItem {
  name: string;
  kind: "image" | "video" | "audio";
}

interface Picture {
  url: string;
  name: string;
  width: number;
  height: number;
}

export class BloomViewer extends LitElement {
  static override properties = {
    item: { attribute: false },
    media: { attribute: false },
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
      position: fixed;
      inset: 0;
      z-index: 1;
      display: flex;
      flex-direction: column;
      background: Canvas;
      color: CanvasText;
      font-family: system-ui, sans-serif;
      font-size: 13px;
      outline: none;
    }
    :host([hidden]) {
      display: none;
    }
    header {
      display: flex;
      align-items: center;
      gap: 8px;
      padding: 8px 12px;
    }
    .name {
      flex: 1;
      overflow: hidden;
      white-space: nowrap;
      text-overflow: ellipsis;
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
      border-left: 1px solid color-mix(in srgb, currentColor 15%, transparent);
    }
    aside h2 {
      margin: 0 0 8px;
      font-size: 13px;
    }
    aside dt {
      color: GrayText;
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
      border: 2px solid color-mix(in srgb, currentColor 25%, transparent);
      border-top-color: currentColor;
      border-radius: 50%;
      animation: turn 0.8s linear infinite;
    }
    @keyframes turn {
      to {
        rotate: 1turn;
      }
    }
    .step {
      position: absolute;
      top: 50%;
      translate: 0 -50%;
      padding: 12px 8px;
    }
    .previous {
      left: 8px;
    }
    .next {
      right: 8px;
    }
    .strip {
      display: flex;
      justify-content: center;
      gap: 4px;
      padding: 8px;
      overflow: hidden;
    }
    .strip button {
      flex: none;
      width: 56px;
      height: 56px;
      padding: 0;
      border: 2px solid transparent;
      border-radius: 6px;
      background: color-mix(in srgb, currentColor 8%, transparent);
      color: inherit;
      overflow: hidden;
      cursor: pointer;
    }
    .strip button[aria-current="true"] {
      border-color: Highlight;
    }
    .strip img {
      width: 100%;
      height: 100%;
      object-fit: contain;
    }
    .announce {
      position: absolute;
      width: 1px;
      height: 1px;
      overflow: hidden;
      clip-path: inset(50%);
    }
  `;

  declare item: ViewerItem | undefined;
  declare media: Media | undefined;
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
  #resize = new ResizeObserver(([entry]) => {
    if (!entry) return;
    this.#box = entry.contentRect;
    this.requestUpdate();
  });

  constructor() {
    super();
    this.item = undefined;
    this.media = undefined;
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
    const stage = this.renderRoot.querySelector(".stage");
    if (stage) this.#resize.observe(stage);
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
    const { picture, item, media } = this;
    const zoom = this.#zoom;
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
      return html`<div class="message">Couldn't show ${item.name}.</div>`;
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
        <button @click=${() => this.#emit("bloom-close")}>Grid</button>
        <span>${place}</span>
        <span class="name">${name}</span>
        <span role="status">${this.notice}</span>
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
        <button
          class="step previous"
          aria-label="Previous"
          ?disabled=${this.position <= 0}
          @click=${() => this.#emit("bloom-step", -1)}
        >‹</button>
        <button
          class="step next"
          aria-label="Next"
          ?disabled=${this.position >= this.total - 1}
          @click=${() => this.#emit("bloom-step", 1)}
        >›</button>
      </div>
      ${this.showInfo ? this.#panel() : nothing}
      </div>
      <div class="strip">
        ${this.strip.map(
          (entry) => html`<button
            aria-label=${entry.item?.name ?? "Loading"}
            aria-current=${entry.position === this.position ? "true" : "false"}
            @click=${() => this.#emit("bloom-goto", entry.position)}
          >
            ${entry.thumb ? html`<img src=${entry.thumb} alt="" />` : nothing}
          </button>`,
        )}
      </div>
      <div class="announce" aria-live="polite">${this.total ? `${place}, ${name}` : ""}</div>`;
  }
}

customElements.define("bloom-viewer", BloomViewer);

declare global {
  interface HTMLElementTagNameMap {
    "bloom-viewer": BloomViewer;
  }
}
