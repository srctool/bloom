// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Bloom contributors

/**
 * The carousel (B3, B4, FR-8, FR-9): one item fitted to the window and a filmstrip, with zoom and
 * pan for images and the webview's player for videos. It shows what it's given and reports what the
 * user asks for; `Carousel` decides which item that is.
 */
import {
  advanceAfterEnd,
  audioOf,
  type Change,
  type Cue,
  cannotShow,
  centreFor,
  cuesAt,
  EVERYTHING,
  type FfmpegGet,
  type FilterEvent,
  fitted,
  Glider,
  inView,
  keptByControl,
  loadingLabel,
  type Media,
  MsePlayer,
  nextId,
  nextSubtitle,
  type Played,
  type PlayState,
  panned,
  parseVtt,
  plays,
  type Range,
  runs,
  SHOWS,
  type StreamHost,
  type StripEntry,
  startsPan,
  steppedDown,
  subtitleOf,
  type TrackChoice,
  type Tracks,
  togglePlay,
  waitingForImage,
  webviewPlatform,
  type Zoom,
  zoomed,
} from "@srctool/bloom-shared";
import { css, html, LitElement, nothing, type PropertyValues } from "lit";
import { ifDefined } from "lit/directives/if-defined.js";
import { repeat } from "lit/directives/repeat.js";
import "./controls.js";
import "./info.js";
import "./pathbar.js";
import {
  CAROUSEL_ICON,
  GRID_ICON,
  INFO_ICON,
  SIDEBAR,
  toolbarStyles,
} from "@srctool/bloom-shared/toolbar";

/** What the viewer asks of the carousel for tracks and subtitles. */
export interface TracksHost {
  choose(choice: TrackChoice): Promise<Change>;
  subtitles(track: number): Promise<string>;
}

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
  /** Known from the index; gives the loading state the picture's shape. */
  width?: number;
  height?: number;
}

interface Picture {
  url: string;
  name: string;
  width: number;
  height: number;
}

export class BloomViewer extends LitElement {
  static override properties = {
    treeOpen: { type: Boolean },
    noTree: { type: Boolean },
    treePeeking: { type: Boolean },
    infoVisible: { type: Boolean },
    infoPeeking: { type: Boolean },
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
    query: { attribute: false },
    played: { state: true },
    streams: { attribute: false },
    ffmpeg: { attribute: false },
    quality: { state: true },
    tracksHost: { attribute: false },
    cues: { state: true },
    caption: { state: true },
    player: { state: true },
    fullscreen: { type: Boolean },
  };

  static override styles = [
    toolbarStyles,
    css`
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
    .notice {
      flex: 1;
    }
    .body {
      display: flex;
      flex: 1;
      min-height: 0;
    }
    .stage {
      position: relative;
      flex: 1;
      overflow: hidden;
      touch-action: none;
    }
    .stage img {
      border-radius: var(--camo-shape-medium, 8px);
    }
    /* The ring in the middle while the big picture isn't here yet (#91); the corner one is for
       a file that is slow to start. */
    .loading {
      position: absolute;
      top: 50%;
      left: 50%;
      width: 36px;
      height: 36px;
      box-sizing: border-box;
      translate: -50% -50%;
      border: 3px solid var(--camo-color-outline-variant, ButtonBorder);
      border-top-color: var(--camo-color-primary, Highlight);
      border-radius: 50%;
      animation: turn 0.8s linear infinite;
    }
    @media (prefers-reduced-motion: reduce) {
      .loading,
      .spinner {
        animation-duration: 3s;
      }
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
    .art {
      position: absolute;
      inset: 0 0 72px;
      display: grid;
      place-content: center;
      justify-items: center;
      gap: 16px;
    }
    .art img {
      position: static;
      max-width: min(70%, 420px);
      max-height: 55vh;
      min-width: 240px;
      border-radius: 8px;
      object-fit: contain;
      image-rendering: auto;
    }
    .art .note {
      font-size: 96px;
      opacity: 0.5;
    }
    .art .title {
      max-width: 80%;
      overflow: hidden;
      text-overflow: ellipsis;
      white-space: nowrap;
      opacity: 0.8;
    }
    .stage .art + video {
      position: absolute;
      width: 1px;
      height: 1px;
      opacity: 0;
    }
    .captions {
      position: absolute;
      left: 50%;
      bottom: 64px;
      z-index: 2;
      width: min(80%, 900px);
      translate: -50% 0;
      text-align: center;
      pointer-events: none;
    }
    .captions p {
      display: block;
      margin: 2px 0;
      white-space: pre-line;
    }
    .captions span {
      padding: 1px 8px;
      border-radius: 4px;
      background: rgb(0 0 0 / 0.72);
      color: #fff;
      font-size: clamp(14px, 2.2vw, 26px);
      line-height: 1.5;
      -webkit-box-decoration-break: clone;
      box-decoration-break: clone;
    }
    bloom-controls {
      position: absolute;
      left: 50%;
      bottom: 12px;
      z-index: 3;
      width: min(720px, calc(100% - 200px));
      translate: -50% 0;
    }
    .message {
      position: absolute;
      inset: 0;
      display: grid;
      place-content: center;
      padding: 24px;
      text-align: center;
    }
    .card {
      display: grid;
      gap: 12px;
      justify-items: center;
      max-width: 36em;
    }
    .card progress {
      width: 16em;
      accent-color: var(--camo-color-primary, AccentColor);
    }
    .card button {
      padding: 6px 16px;
      border: 1px solid var(--camo-color-outline-variant, ButtonBorder);
      border-radius: var(--camo-shape-full, 999px);
      background: var(--camo-color-primary-container, ButtonFace);
      color: var(--camo-color-on-primary-container, ButtonText);
      font: inherit;
      cursor: pointer;
    }
    .card .why {
      color: var(--camo-color-on-surface-variant, GrayText);
      font-size: var(--camo-type-label-medium-size, 12px);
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
  `,
  ];

  /** Whether the folder tree is showing, docked or peeking. */
  declare treeOpen: boolean;
  /** The carousel view has no folder tree to toggle (#64). */
  declare noTree: boolean;
  /** The tree is open as a peek only: its toggle then reads as a tab joined to it. */
  declare treePeeking: boolean;
  /** The info panel is showing, docked or peeking. */
  declare infoVisible: boolean;
  declare infoPeeking: boolean;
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
  declare notice: string;
  /** Loop and speed stay as chosen from one video to the next. */
  declare private loop: boolean;
  declare private speed: number;
  /** The filter shared with the grid, shown here as the same "Show" choice (#13). */
  declare query: FilterEvent;
  /** The `<video>` on screen, which the control bar drives. */
  declare private player: HTMLVideoElement | undefined;
  declare fullscreen: boolean;
  /** The host's streams, to play a converted video (FR-16); without it one can't be played. */
  declare streams: StreamHost | undefined;
  /** Gets FFmpeg for a video that needs it (B9); without it the file's own message shows. */
  declare ffmpeg: FfmpegGet | undefined;
  /** Applies a track choice and gets subtitles as text (FR-19); without it there is no menu. */
  declare tracksHost: TracksHost | undefined;
  /** The cues of the chosen text subtitle, and what is on screen now. */
  declare private cues: Cue[];
  declare private caption: string[];
  /** The quality the converted video is at, for the control bar's chip. */
  declare private quality: string | undefined;
  /** The video on screen, once the player knows its size and length. */
  declare private played: (Played & { url: string }) | undefined;

  #wanted: string | undefined;
  #timer: ReturnType<typeof setTimeout> | undefined;
  #box = { width: 0, height: 0 };
  #drag: { x: number; y: number } | undefined;
  #resize = new ResizeObserver((entries) => {
    for (const entry of entries) {
      if (entry.target.classList.contains("strip")) this.#follow(true);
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
    this.noTree = false;
    this.treePeeking = false;
    this.infoVisible = false;
    this.infoPeeking = false;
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
    this.player = undefined;
    this.query = EVERYTHING;
    this.fullscreen = false;
    this.played = undefined;
    this.streams = undefined;
    this.ffmpeg = undefined;
    this.quality = undefined;
    this.tracksHost = undefined;
    this.cues = [];
    this.caption = [];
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
    if (!plays(this.item?.kind)) this.#continue = false;
    const player = this.#video ?? undefined;
    if (player !== this.player) this.player = player;
    this.#attach(player);
    if (changed.has("media") || changed.has("tracksHost")) this.#loadCaptions();
    if (changed.has("media") && this.media && "needsFfmpeg" in this.media) {
      this.ffmpeg?.need().catch(() => {});
    }
    // A step glides; a changed total (a filter, files found) jumps, so it never chases a moving end.
    if (changed.has("position") || changed.has("total")) this.#follow(!changed.has("position"));
    if (changed.has("played") || changed.has("item") || changed.has("media")) {
      // The panel lives outside this view: tell it what the player measured for this file.
      const played = this.played && this.played.url === this.#url ? this.played : undefined;
      this.#emit("bloom-played", played);
    }
  }

  /** The tracks and choice of the video on screen (FR-19). */
  get #tracks(): { tracks: Tracks; choice: TrackChoice } | undefined {
    const { media } = this;
    if (!media || "error" in media) return undefined;
    const tracks = "stream" in media ? media.stream.tracks : media.tracks;
    return tracks ? { tracks, choice: media.choice ?? {} } : undefined;
  }

  /** The text track last fetched for the shown video: `item:track`. */
  #captionsFor: string | undefined;

  /** Fetches the chosen text subtitle; a picture one is already in the video, none is no captions. */
  #loadCaptions() {
    const shown = this.#tracks;
    const track = shown && subtitleOf(shown.tracks, shown.choice);
    const key =
      track && !track.image && this.item
        ? `${this.item.section ?? ""}/${this.item.name}:${track.id}`
        : undefined;
    if (key === this.#captionsFor) return;
    this.#captionsFor = key;
    this.cues = [];
    this.caption = [];
    if (!key || !track || !this.tracksHost) return;
    this.tracksHost
      .subtitles(track.id)
      .then((vtt) => {
        if (key !== this.#captionsFor) return;
        this.cues = parseVtt(vtt);
        this.#tick();
      })
      .catch((error) => {
        if (key !== this.#captionsFor) return;
        this.notice = "The subtitles can't be read.";
        console.error(error);
      });
  }

  /** What is on screen at the video's time. */
  #tick = () => {
    const at = this.player?.currentTime ?? 0;
    const now = cuesAt(this.cues, at);
    if (now.join("\n") !== this.caption.join("\n")) this.caption = now;
  };

  /** Where the video was when its play was asked for again, to go back to once it has loaded. */
  #restoreAt: number | undefined;

  /** The menu or the A and S keys chose tracks (B8). */
  async #choose(choice: TrackChoice) {
    const host = this.tracksHost;
    if (!host) return;
    const at = this.player?.currentTime ?? 0;
    try {
      const change = await host.choose(choice);
      if (change === "restream") this.#mse?.player?.resume();
      else if (change === "replay") this.#restoreAt = at;
    } catch (error) {
      console.error(error);
      this.notice = "That track can't be played.";
    }
  }

  /** `A`: the next audio track; `S`: the next subtitles, then off. */
  #cycle(kind: "audio" | "subtitle") {
    const shown = this.#tracks;
    if (!shown) return false;
    const { tracks, choice } = shown;
    if (kind === "audio") {
      const next = nextId(
        tracks.audio.map((track) => track.id),
        audioOf(tracks, choice),
      );
      if (tracks.audio.length < 2 || next === undefined) return false;
      this.#choose({ audio: next }).catch(() => {});
    } else {
      if (tracks.subtitles.length === 0) return false;
      this.#choose({ subtitle: nextSubtitle(tracks, choice.subtitle) }).catch(() => {});
    }
    return true;
  }

  /** The strip's glide: it keeps the shown item in the middle, as Finder's does (#92). */
  #glider = new Glider(
    () => this.renderRoot.querySelector<HTMLElement>(".strip")?.scrollLeft ?? 0,
    (x) => {
      const strip = this.renderRoot.querySelector<HTMLElement>(".strip");
      if (strip) strip.scrollLeft = x;
    },
    {
      frame: (run) => requestAnimationFrame(run),
      cancel: (handle) => cancelAnimationFrame(handle),
    },
    () => matchMedia("(prefers-reduced-motion: reduce)").matches,
  );

  /** Glides the strip to the shown item; a new size or item count only jumps, never glides. */
  #follow(jump = false) {
    const strip = this.renderRoot.querySelector<HTMLElement>(".strip");
    if (!strip?.clientWidth) return;
    this.#glider.to(centreFor(this.position, strip.clientWidth, CELL, this.total), jump);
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
    this.#glider.stop();
    this.#mse?.player?.stop();
    this.#mse?.off();
    this.#mse = undefined;
    super.disconnectedCallback();
  }

  override willUpdate(changed: PropertyValues) {
    if (changed.has("item") || changed.has("media")) this.#load();
  }

  /** Names what is shown: an address, or for a converted video its stream. */
  get #url(): string | undefined {
    const { item, media } = this;
    if (!item || !media) return undefined;
    if ("stream" in media) return `stream:${media.stream.playId}:${media.stream.streamId}`;
    return "url" in media ? media.url : undefined;
  }

  /** What feeds the `<video>` of a converted video, and what listens to its play's state. */
  #mse: { key: string; player: MsePlayer | undefined; off: () => void } | undefined;

  /**
   * Gives a converted video's `<video>` its Media Source player, and takes it away again when
   * another file is shown. A webview that can't play it ends in the error state (FR-16).
   */
  #attach(video: HTMLVideoElement | undefined) {
    const { media } = this;
    const key = media && "stream" in media ? this.#url : undefined;
    if (this.#mse?.key === key) return;
    this.#mse?.player?.stop();
    this.#mse?.off();
    this.#mse = undefined;
    this.quality = undefined;
    if (key === undefined || !media || !("stream" in media)) return;
    const { stream } = media;
    const { streams } = this;
    if (!video || !streams) {
      // The `<video>` is only there once it has rendered: try again with the next update.
      if (!video) return;
      this.#failed();
      return;
    }
    const player = new MsePlayer(video, stream, streams, webviewPlatform(), (reason) => {
      console.error(reason);
      this.#failed();
    });
    let last: PlayState | undefined;
    const off = streams.states((state) => {
      if (state.playId !== stream.playId) return;
      if (state.state === "failed") {
        this.#failed();
        return;
      }
      // A transcode that stepped down ended its stream on purpose: ask again from where it is.
      if (steppedDown(last, state)) player.resume();
      last = state;
      this.quality = state.quality;
    });
    this.#mse = { key, player, off };
    player.start();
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
    if (plays(item?.kind)) {
      this.picture = undefined;
      return;
    }
    const name = item?.name ?? "";
    const loading = new Image();
    loading.onload = () => {
      if (url !== this.#wanted) return;
      this.#arrived();
      const before = this.picture;
      const view = this.view;
      // The original replacing Croft's reduced copy of the same picture: keep what the person
      // sees where it is, as the original has more pixels to the same picture (#76).
      if (before && view && before.name === name && this.#reduced === false) {
        const ratio = before.width / loading.naturalWidth;
        this.view = { ...view, scale: view.scale * ratio };
        this.picture = { url, name, width: loading.naturalWidth, height: loading.naturalHeight };
        if (this.#wantScale !== undefined) this.#zoomTo(this.#wantScale);
        this.#wantScale = undefined;
        return;
      }
      this.view = undefined;
      this.#wantScale = undefined;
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

  get #zoom(): Zoom | undefined {
    return this.picture && (this.view ?? fitted(this.picture, this.#box));
  }

  /** The pages of a multi-page picture (a TIFF), and the one shown. */
  get #pages(): { pages: number; page: number } | undefined {
    const { media } = this;
    if (!media || !("url" in media) || media.pages === undefined) return undefined;
    return { pages: media.pages, page: media.page ?? 0 };
  }

  #pageChooser() {
    const at = this.#pages;
    if (!at) return nothing;
    const go = (page: number) => this.#emit("bloom-page", page);
    return html`<div class="group" role="group" aria-label="Page">
      <button
        aria-label="Previous page"
        ?disabled=${at.page <= 0}
        @click=${() => go(at.page - 1)}
      >
        ‹
      </button>
      <span class="pages" role="status">Page ${at.page + 1} of ${at.pages}</span>
      <button
        aria-label="Next page"
        ?disabled=${at.page >= at.pages - 1}
        @click=${() => go(at.page + 1)}
      >
        ›
      </button>
    </div>`;
  }

  /** Croft's picture is the reduced one, so looking closer needs the original (#76). */
  get #reduced(): boolean {
    const { media } = this;
    return media !== undefined && "url" in media && media.reduced === true;
  }

  /** The scale asked for while the original is still on its way. */
  #wantScale: number | undefined;

  #zoomTo(scale: number, anchor = { x: 0, y: 0 }) {
    if (this.#reduced) {
      this.#wantScale = scale;
      this.#emit("bloom-original", undefined);
    }
    const zoom = this.#zoom;
    if (zoom && this.picture) this.view = zoomed(zoom, scale, anchor, this.picture, this.#box);
  }

  #zoomBy(factor: number, anchor?: { x: number; y: number }) {
    const zoom = this.#zoom;
    if (zoom) this.#zoomTo(zoom.scale * factor, anchor);
  }

  /** A double click fits the picture to the window, as 0 does; the buttons for it are gone (#69 A6). */
  #fit = (event: MouseEvent) => {
    if ((event.target as Element).closest("button, video, bloom-controls")) return;
    this.view = undefined;
  };

  #pan(dx: number, dy: number) {
    const zoom = this.#zoom;
    if (zoom && this.picture) this.view = panned(zoom, dx, dy, this.picture, this.#box);
  }

  /**
   * The frame has no `allow="fullscreen"`, so the element's own request would be refused. The host
   * does it (`ui.setFullScreen`); the page that owns the call listens for this event and sets
   * `fullscreen` back when the host says the state changed.
   */
  #fullScreen() {
    this.#emit("bloom-fullscreen-set", { on: !this.fullscreen });
  }

  #keydown(event: KeyboardEvent) {
    const target = event.composedPath()[0] as Element;
    const command = event.metaKey || event.ctrlKey;
    if (!command && keptByControl(event.key, target.tagName)) return;
    const video = this.#video;
    if (command && event.key.toLowerCase() === "i") this.#emit("bloom-info-click");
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
    else if (video && event.key.toLowerCase() === "a" && this.#cycle("audio")) {
      // handled
    } else if (video && event.key.toLowerCase() === "s" && this.#cycle("subtitle")) {
      // handled
    } else return;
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
    // `target` is the bar's host for a press inside it (shadow DOM); the path names what was hit.
    const path = event.composedPath().map((each) => (each as Element).tagName ?? "");
    if (!startsPan(event.button, path)) return;
    (event.currentTarget as Element).setPointerCapture(event.pointerId);
    this.#drag = { x: event.clientX, y: event.clientY };
  }

  #move(event: PointerEvent) {
    if (!this.#drag) return;
    this.#pan(event.clientX - this.#drag.x, event.clientY - this.#drag.y);
    this.#drag = { x: event.clientX, y: event.clientY };
  }

  /** The webview's own controls are off: `bloom-controls` is the one bar for all of them (FR-9). */
  /** Set when a video ended and the carousel moved on: the next one starts by itself. */
  #continue = false;

  #ended() {
    const next = advanceAfterEnd(this.query.filter, this.loop, this.position, this.total);
    if (next === undefined) return;
    this.#continue = true;
    this.#emit("bloom-step", next);
  }

  #resume(video: HTMLVideoElement) {
    if (!this.#continue) return;
    this.#continue = false;
    togglePlay(video);
  }

  #player(url: string, name: string, direct: boolean) {
    // Not keyed by the address: the same element takes the next video, so a picture-in-picture
    // window keeps playing across the step (#96).
    return html`<video
        src=${ifDefined(direct ? url : undefined)}
        aria-label=${name}
        playsinline
        preload="auto"
        .loop=${this.loop}
        .defaultPlaybackRate=${this.speed}
        .playbackRate=${this.speed}
        @loadedmetadata=${(event: Event) => {
          const video = event.target as HTMLVideoElement;
          // A sound has no picture to show, so a missing size is only a fault for a video.
          if (this.item?.kind === "video" && cannotShow(video)) {
            this.#failed();
            return;
          }
          const { videoWidth: width, videoHeight: height, duration } = video;
          this.played = { url, width, height, durationMs: duration * 1000 };
          // A new play for another track starts again where the old one was (FR-19).
          if (this.#restoreAt !== undefined) {
            video.currentTime = this.#restoreAt;
            this.#restoreAt = undefined;
          }
        }}
        @click=${(event: Event) => togglePlay(event.target as HTMLVideoElement)}
        @loadeddata=${(event: Event) => {
          this.#arrived();
          this.#resume(event.target as HTMLVideoElement);
        }}
        @timeupdate=${this.#tick}
        @seeked=${this.#tick}
        @ended=${() => this.#ended()}
        @canplay=${this.#arrived}
        @playing=${this.#arrived}
        @waiting=${this.#waiting}
        @error=${this.#failed}
        @ratechange=${(event: Event) => {
          this.speed = (event.target as HTMLVideoElement).playbackRate;
        }}
      ></video>`;
  }

  #picture() {
    const { picture, item, media } = this;
    const zoom = this.#zoom;
    const failed = this.broken || (media && "error" in media);
    // Until the file is here a ring turns in the middle, and the sharp picture replaces it in one
    // step: no skeleton in the picture's shape and no soft thumbnail (#76, #91).
    if (waitingForImage(item?.kind, !!failed, picture?.url, this.#url)) {
      return html`<div
        class="loading"
        role="progressbar"
        aria-label=${loadingLabel(item?.name ?? "")}
      ></div>`;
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
    if (media && "error" in media && media.needsFfmpeg && this.ffmpeg) {
      const card = this.#ffmpegCard(item.name, media.error);
      if (card) return card;
    }
    if (media && "error" in media) {
      return html`<div class="message">Couldn't show ${item.name}.<br />${media.error}</div>`;
    }
    if (this.broken) {
      const what = plays(item.kind) ? "play" : "show";
      return html`<div class="message">Couldn't ${what} ${item.name}.</div>`;
    }
    const url = this.#url;
    if (item.kind === "video") {
      return url ? this.#player(url, item.name, !(media && "stream" in media)) : nothing;
    }
    if (item.kind === "audio") {
      // The cover or waveform stands where the picture would, the `<video>` that plays the
      // sound has none to show, and the same control bar drives it (FR-18, UI B7).
      return url
        ? html`<div class="art" @click=${() => this.#video && togglePlay(this.#video)}>
            ${
              this.thumb
                ? html`<img src=${this.thumb} alt="" draggable="false" />`
                : html`<div class="note" aria-hidden="true">♪</div>`
            }
            <div class="title">${item.name}</div>
          </div>${this.#player(url, item.name, !(media && "stream" in media))}`
        : nothing;
    }
    return nothing;
  }

  /**
   * The Get FFmpeg card for a file that needs FFmpeg (UI B4, B9): the offer, the download's
   * progress, or what went wrong with a Retry. Nothing once FFmpeg is there (the file is tried
   * again) or when there is no card to show.
   */
  #ffmpegCard(name: string, why: string) {
    const ffmpeg = this.ffmpeg;
    const card = ffmpeg?.card;
    if (!ffmpeg || !card) return undefined;
    const get = () => {
      ffmpeg.get().catch(() => {});
    };
    switch (card.kind) {
      case "offer":
        return html`<div class="message"><div class="card">
          <div>This format needs FFmpeg.</div>
          <div class="why">${name}</div>
          <button @click=${get}>Get FFmpeg</button>
        </div></div>`;
      case "unavailable":
        return html`<div class="message"><div class="card">
          <div>This format needs FFmpeg.</div>
          <div class="why">Bloom has no FFmpeg to download for this computer. ${why}</div>
        </div></div>`;
      case "running":
        return html`<div class="message"><div class="card">
          <div>${card.text}</div>
          <progress
            aria-label="Getting FFmpeg"
            max="1"
            value=${card.fraction ?? nothing}
          ></progress>
        </div></div>`;
      case "failed":
        return html`<div class="message"><div class="card">
          <div>Couldn't get FFmpeg.</div>
          <div class="why">${card.message}</div>
          <button @click=${get}>Retry</button>
        </div></div>`;
      default:
        return undefined;
    }
  }

  /** The chosen text subtitle, drawn over the lower part of the picture (FR-19). */
  #captions() {
    if (this.caption.length === 0 || !plays(this.item?.kind)) return nothing;
    return html`<div class="captions" aria-live="off">
      ${this.caption.map(
        (text) =>
          html`<p>${runs(text).map(
            (run) =>
              html`<span
                style="${run.italic ? "font-style:italic;" : ""}${run.bold ? "font-weight:700;" : ""}${run.underline ? "text-decoration:underline;" : ""}"
                >${run.text}</span
              >`,
          )}</p>`,
      )}
    </div>`;
  }

  /** The single control bar over the video's lower edge (FR-9). */
  #controls() {
    if (!plays(this.item?.kind) || !this.#url) return nothing;
    return html`<bloom-controls
      .video=${this.player}
      .quality=${this.quality}
      .tracks=${this.#tracks?.tracks}
      .choice=${this.#tracks?.choice}
      @bloom-tracks=${(event: CustomEvent<TrackChoice>) => {
        this.#choose(event.detail).catch(() => {});
      }}
      .loop=${this.loop}
      .speed=${this.speed}
      .full=${this.fullscreen}
      @bloom-loop=${(event: CustomEvent<boolean>) => {
        this.loop = event.detail;
      }}
      @bloom-speed=${(event: CustomEvent<number>) => {
        this.speed = event.detail;
      }}
      @bloom-fullscreen=${() => this.#fullScreen()}
      @bloom-notice=${(event: CustomEvent<string>) => {
        this.notice = event.detail;
      }}
    ></bloom-controls>`;
  }

  override render() {
    const name = this.item?.name ?? "";
    const place = `${this.position + 1} of ${this.total}`;
    return html`<header class="bar">
        <!-- The same toggle as the grid's; the gallery's view decides what it does (FR-6). -->
        ${
          this.noTree
            ? nothing
            : html`<button
          class=${this.treePeeking ? "icon tab" : "icon"}
          data-toggle="tree"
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
        </button>`
        }
        <div class="group" role="group" aria-label="View">
          <button
            class="icon"
            aria-label="Grid"
            title="Grid"
            aria-pressed="false"
            @click=${() => this.#emit("bloom-close")}
          >
            ${GRID_ICON}
          </button>
          <button class="icon" aria-label="Carousel" title="Carousel" aria-pressed="true">
            ${CAROUSEL_ICON}
          </button>
        </div>
        <span class="notice" role="status">${this.notice}</span>
        ${this.#pageChooser()}
        <div class="group" role="group" aria-label="Show">
          ${SHOWS.map(
            ([value, label]) =>
              html`<button
                aria-pressed=${this.query.filter === value}
                @click=${() => this.#emit("bloom-show", value)}
              >
                ${label}
              </button>`,
          )}
        </div>
        <button
          class=${this.infoPeeking ? "icon tab" : "icon"}
          data-toggle="info"
          aria-label="Info"
          aria-expanded=${String(this.infoVisible)}
          aria-keyshortcuts="Meta+I Control+I"
          title="Info (⌘I or Ctrl+I)"
          @pointerenter=${() => this.#emit("bloom-info-enter")}
          @pointerleave=${() => this.#emit("bloom-info-leave")}
          @focus=${() => this.#emit("bloom-info-enter")}
          @blur=${() => this.#emit("bloom-info-leave")}
          @click=${() => this.#emit("bloom-info-click")}
        >
          ${INFO_ICON}
        </button>
      </header>
      <div class="body">
      <div
        class="stage"
        @contextmenu=${(event: MouseEvent) => {
          event.preventDefault();
          this.#emit("bloom-menu", { x: event.clientX, y: event.clientY });
        }}
        @wheel=${this.#wheel}
        @dblclick=${this.#fit}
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
        ${this.#captions()}
        ${this.#controls()}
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
      </div>
      <div
        class="strip"
        @scroll=${this.#see}
        @wheel=${(event: WheelEvent) => {
          // A mouse wheel only turns one way: let it slide the strip.
          this.#glider.stop();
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
