// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Bloom contributors

/**
 * The video's one control bar (FR-9): play and pause, the scrub bar with the time, volume, loop,
 * speed, picture in picture and full screen, all together. The webview's own controls are off so
 * nothing is split between two places; this element drives the `<video>` it is given.
 */
import {
  audioOf,
  canFloat,
  chipFor,
  clock,
  scrubFraction,
  scrubTime,
  speeds,
  subtitleOf,
  type TrackChoice,
  type Tracks,
  togglePlay,
  trackLabel,
  volumeLevel,
} from "@srctool/bloom-shared";
import { css, html, LitElement, nothing, svg } from "lit";

const icon = (paths: ReturnType<typeof svg>) =>
  html`<svg viewBox="0 0 16 16" aria-hidden="true" fill="none" stroke="currentColor" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round">${paths}</svg>`;

const PLAY = icon(svg`<path d="M5 3.5v9l7-4.5z" fill="currentColor" />`);
const PAUSE = icon(svg`<path d="M5.5 3.5v9M10.5 3.5v9" />`);
const LOUD = icon(
  svg`<path d="M2.5 6.5h2.5L8.5 3.5v9L5 9.5H2.5z" /><path d="M11 6a3 3 0 0 1 0 4M12.5 4.5a5.5 5.5 0 0 1 0 7" />`,
);
const SOFT = icon(
  svg`<path d="M2.5 6.5h2.5L8.5 3.5v9L5 9.5H2.5z" /><path d="M11 6a3 3 0 0 1 0 4" />`,
);
const MUTED = icon(
  svg`<path d="M2.5 6.5h2.5L8.5 3.5v9L5 9.5H2.5z" /><path d="M11 6l3.5 4M14.5 6L11 10" />`,
);
const LOOP = icon(svg`<path d="M3 7V6a2 2 0 0 1 2-2h7l-1.5-1.5M13 9v1a2 2 0 0 1-2 2H4l1.5 1.5" />`);
const FLOAT = icon(
  svg`<rect x="2" y="3" width="12" height="9" rx="1.5" /><rect x="8" y="7.5" width="5" height="3.5" rx="0.8" fill="currentColor" />`,
);
const TRACKS = icon(
  svg`<rect x="2" y="3.5" width="12" height="9" rx="1.5" /><path d="M4.5 8h2M8 8h3.5M4.5 10.5h4M10 10.5h1.5" />`,
);
const FULL = icon(svg`<path d="M2.5 6V2.5H6M10 2.5h3.5V6M13.5 10v3.5H10M6 13.5H2.5V10" />`);

export class BloomControls extends LitElement {
  static override properties = {
    video: { attribute: false },
    loop: { type: Boolean },
    speed: { type: Number },
    full: { type: Boolean },
    /** The quality of a transcode (B8); a remux or a direct play has none, so no chip. */
    quality: {},
    /** The audio tracks and subtitles of the file; the menu is there when there is a choice (B8). */
    tracks: { attribute: false },
    choice: { attribute: false },
    menu: { state: true },
  };

  static override styles = css`
    :host {
      display: flex;
      align-items: center;
      gap: 8px;
      box-sizing: border-box;
      padding: 6px 10px;
      border-radius: var(--camo-shape-medium, 8px);
      background: color-mix(in srgb, var(--camo-color-surface-container-high, Canvas) 90%, transparent);
      color: var(--camo-color-on-surface, CanvasText);
      font-family: var(--camo-type-body-medium-family, system-ui, sans-serif);
      font-size: var(--camo-type-body-small-size, 12px);
    }
    :host([hidden]) {
      display: none;
    }
    button,
    select {
      display: grid;
      place-items: center;
      min-width: 28px;
      height: 28px;
      padding: 0;
      border: 0;
      border-radius: var(--camo-shape-small, 6px);
      background: none;
      color: inherit;
      font: inherit;
      cursor: pointer;
    }
    select {
      padding: 0 4px;
      border: 1px solid var(--camo-color-outline-variant, ButtonBorder);
    }
    button:hover,
    button:focus-visible,
    button[aria-pressed="true"] {
      background: var(--camo-color-surface-container-highest, ButtonFace);
    }
    :focus-visible {
      outline: 2px solid var(--camo-color-primary, Highlight);
    }
    svg {
      width: 16px;
      height: 16px;
    }
    .chip {
      padding: 2px 8px;
      border-radius: var(--camo-shape-full, 999px);
      background: var(--camo-color-surface-container-highest, ButtonFace);
      font-size: var(--camo-type-label-small-size, 11px);
      white-space: nowrap;
    }
    .chip[data-lowered] {
      background: var(--camo-color-tertiary-container, ButtonFace);
      color: var(--camo-color-on-tertiary-container, ButtonText);
    }
    .time {
      min-width: 3.2em;
      font-variant-numeric: tabular-nums;
      color: var(--camo-color-on-surface-variant, GrayText);
    }
    input[type="range"] {
      accent-color: var(--camo-color-primary, AccentColor);
    }
    .menu {
      position: absolute;
      right: 8px;
      bottom: calc(100% + 6px);
      z-index: 4;
      min-width: 200px;
      max-width: 320px;
      max-height: 50vh;
      overflow: auto;
      padding: 6px;
      border-radius: var(--camo-shape-medium, 8px);
      background: var(--camo-color-surface-container-high, Canvas);
      color: var(--camo-color-on-surface, CanvasText);
      box-shadow: 0 2px 12px rgb(0 0 0 / 0.35);
    }
    .menu h2 {
      margin: 6px 8px 2px;
      font-size: var(--camo-type-label-small-size, 11px);
      font-weight: 600;
      color: var(--camo-color-on-surface-variant, GrayText);
    }
    .menu button {
      display: flex;
      justify-content: flex-start;
      gap: 8px;
      width: 100%;
      padding: 0 8px;
      text-align: left;
    }
    .menu button::before {
      content: "";
      width: 1em;
    }
    .menu button[aria-checked="true"]::before {
      content: "✓";
    }
    :host {
      position: relative;
    }
    .scrub {
      flex: 1;
      min-width: 60px;
    }
    .volume {
      width: 70px;
    }
  `;

  declare video: HTMLVideoElement | undefined;
  declare loop: boolean;
  declare speed: number;
  declare full: boolean;
  declare quality: string | undefined;
  declare tracks: Tracks | undefined;
  declare choice: TrackChoice | undefined;
  declare private menu: boolean;
  #bound: HTMLVideoElement | undefined;
  readonly #refresh = () => this.requestUpdate();

  constructor() {
    super();
    this.loop = false;
    this.speed = 1;
    this.full = false;
    this.menu = false;
  }

  override willUpdate() {
    // Follows whichever video it is given: the player's own events keep the bar true.
    if (this.video === this.#bound) return;
    for (const name of EVENTS) this.#bound?.removeEventListener(name, this.#refresh);
    this.#bound = this.video;
    for (const name of EVENTS) this.#bound?.addEventListener(name, this.#refresh);
  }

  override disconnectedCallback() {
    super.disconnectedCallback();
    for (const name of EVENTS) this.#bound?.removeEventListener(name, this.#refresh);
    this.#bound = undefined;
  }

  #emit(name: string, detail?: unknown) {
    this.dispatchEvent(new CustomEvent(name, { detail, bubbles: true, composed: true }));
  }

  #float() {
    const video = this.video;
    if (!video) return;
    const open = document.pictureInPictureElement;
    (open ? document.exitPictureInPicture() : video.requestPictureInPicture()).catch(() => {
      this.#emit("bloom-notice", "Picture in picture isn't available here.");
    });
  }

  /** Choosing closes the menu; the viewer applies it (FR-19). */
  #pick(choice: TrackChoice) {
    this.menu = false;
    this.#emit("bloom-tracks", choice);
  }

  /** The Tracks menu over the bar (B8): audio track and subtitles, only where there is a choice. */
  #tracks() {
    const tracks = this.tracks;
    if (!tracks || (tracks.audio.length < 2 && tracks.subtitles.length === 0)) return nothing;
    const choice = this.choice ?? {};
    const audio = audioOf(tracks, choice);
    const subtitle = subtitleOf(tracks, choice);
    const item = (label: string, checked: boolean, pick: () => void) =>
      html`<button role="menuitemradio" aria-checked=${String(checked)} @click=${pick}>${label}</button>`;
    return html`<button
        aria-label="Tracks"
        aria-haspopup="menu"
        aria-expanded=${String(this.menu)}
        aria-keyshortcuts="A S"
        title="Audio track and subtitles (A, S)"
        @click=${() => {
          this.menu = !this.menu;
        }}
      >
        ${TRACKS}
      </button>
      ${
        this.menu
          ? html`<div class="menu" role="menu" aria-label="Tracks" @keydown=${(
              event: KeyboardEvent,
            ) => {
              if (event.key === "Escape") {
                event.stopPropagation();
                this.menu = false;
              }
            }}>
              ${
                tracks.audio.length > 1
                  ? html`<h2>Audio</h2>${tracks.audio.map((track, at) =>
                      item(trackLabel(track, at), track.id === audio, () =>
                        this.#pick({ audio: track.id }),
                      ),
                    )}`
                  : nothing
              }
              ${
                tracks.subtitles.length > 0
                  ? html`<h2>Subtitles</h2>${item("Off", subtitle === undefined, () => this.#pick({ subtitle: null }))}${tracks.subtitles.map(
                      (track, at) =>
                        item(trackLabel(track, at), track.id === subtitle?.id, () =>
                          this.#pick({ subtitle: track.id }),
                        ),
                    )}`
                  : nothing
              }
            </div>`
          : nothing
      }`;
  }

  #chip() {
    const chip = chipFor(this.quality);
    if (!chip) return nothing;
    return html`<span class="chip" role="status" title=${chip.title} ?data-lowered=${chip.lowered}>${chip.label}</span>`;
  }

  override render() {
    const video = this.video;
    if (!video) return nothing;
    const playing = !video.paused && !video.ended;
    const level = volumeLevel(video.volume, video.muted);
    const volume = video.muted ? 0 : video.volume;
    return html`
      <button
        aria-label=${playing ? "Pause" : "Play"}
        title=${playing ? "Pause (Space)" : "Play (Space)"}
        @click=${() => togglePlay(video)}
      >
        ${playing ? PAUSE : PLAY}
      </button>
      <span class="time">${clock(video.currentTime)}</span>
      <input
        class="scrub"
        type="range"
        min="0"
        max="1"
        step="any"
        aria-label="Seek"
        .value=${String(scrubFraction(video.currentTime, video.duration))}
        @input=${(event: Event) => {
          const fraction = Number((event.target as HTMLInputElement).value);
          video.currentTime = scrubTime(fraction, video.duration);
        }}
      />
      <span class="time">${clock(video.duration)}</span>
      ${this.#chip()}
      ${this.#tracks()}
      <button
        aria-label=${level === "muted" ? "Unmute" : "Mute"}
        title=${level === "muted" ? "Unmute" : "Mute"}
        @click=${() => {
          video.muted = !video.muted;
        }}
      >
        ${{ muted: MUTED, low: SOFT, high: LOUD }[level]}
      </button>
      <input
        class="volume"
        type="range"
        min="0"
        max="1"
        step="any"
        aria-label="Volume"
        .value=${String(volume)}
        @input=${(event: Event) => {
          video.volume = Number((event.target as HTMLInputElement).value);
          video.muted = video.volume === 0;
        }}
      />
      <button
        aria-label="Loop"
        aria-pressed=${String(this.loop)}
        title="Loop"
        @click=${() => this.#emit("bloom-loop", !this.loop)}
      >
        ${LOOP}
      </button>
      <select
        aria-label="Speed"
        @change=${(event: Event) =>
          this.#emit("bloom-speed", Number((event.target as HTMLSelectElement).value))}
      >
        ${speeds(this.speed).map(
          (speed) =>
            html`<option value=${speed} .selected=${speed === this.speed}>${speed}×</option>`,
        )}
      </select>
      ${
        canFloat(document, video)
          ? html`<button aria-label="Picture in picture" title="Picture in picture" @click=${() => this.#float()}>${FLOAT}</button>`
          : nothing
      }
      <button
        aria-label=${this.full ? "Exit full screen" : "Full screen"}
        aria-pressed=${String(this.full)}
        title="Full screen (F)"
        @click=${() => this.#emit("bloom-fullscreen")}
      >
        ${FULL}
      </button>`;
  }
}

const EVENTS = [
  "play",
  "pause",
  "ended",
  "timeupdate",
  "durationchange",
  "loadedmetadata",
  "volumechange",
  "seeked",
];

customElements.define("bloom-controls", BloomControls);

declare global {
  interface HTMLElementTagNameMap {
    "bloom-controls": BloomControls;
  }
}
