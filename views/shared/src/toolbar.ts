// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Bloom contributors

/**
 * What the grid's and the carousel's toolbars share (#69 A1–A5): one look, as Finder's, so the
 * two views don't each carry a copy. It is its own entry point (`@srctool/bloom-shared/toolbar`)
 * because it needs `lit`, and the rest of `shared` runs under plain Node in its tests.
 */
import { css, svg } from "lit";

/** Toolbar height and control height, in CSS pixels (Finder's). */
export const BAR_HEIGHT = 38;
export const CONTROL_HEIGHT = 28;

const icon = (path: ReturnType<typeof svg>) =>
  svg`<svg viewBox="0 0 16 16" aria-hidden="true" fill="none" stroke="currentColor" stroke-width="1.2" stroke-linecap="round" stroke-linejoin="round">${path}</svg>`;

/** The folder tree's toggle. */
export const SIDEBAR = icon(
  svg`<rect x="1.5" y="2.5" width="13" height="11" rx="2" /><path d="M6 2.5v11" />`,
);
/** Grid view. */
export const GRID_ICON = icon(
  svg`<rect x="2" y="2" width="5" height="5" rx="1" /><rect x="9" y="2" width="5" height="5" rx="1" /><rect x="2" y="9" width="5" height="5" rx="1" /><rect x="9" y="9" width="5" height="5" rx="1" />`,
);
/** Carousel view: a picture over a strip. */
export const CAROUSEL_ICON = icon(
  svg`<rect x="1.5" y="2" width="13" height="8" rx="1.5" /><path d="M2 13h2.5M6.75 13h2.5M11.5 13H14" />`,
);
/** Info: a circled i. */
export const INFO_ICON = icon(
  svg`<circle cx="8" cy="8" r="6" /><path d="M8 7.5v3.5" /><circle cx="8" cy="5" r="0.5" fill="currentColor" />`,
);
/** Search. */
export const SEARCH_ICON = icon(svg`<circle cx="7" cy="7" r="4.5" /><path d="M10.5 10.5 14 14" />`);

/**
 * The bar sits on the path bar's colour, and its controls are 28 px in a 38 px bar. Include it
 * in a view's `static styles`; the view puts `class="bar"` on its header.
 */
export const toolbarStyles = css`
  .bar {
    box-sizing: border-box;
    display: flex;
    align-items: center;
    gap: 8px;
    flex: none;
    height: ${BAR_HEIGHT}px;
    padding: 0 12px;
    border-bottom: 1px solid var(--camo-color-outline-variant, ButtonBorder);
    background: var(--camo-color-surface-container-low, Canvas);
  }
  .bar button,
  .bar select,
  .bar input[type="search"] {
    box-sizing: border-box;
    height: ${CONTROL_HEIGHT}px;
    border: 1px solid var(--camo-color-outline-variant, ButtonBorder);
    border-radius: var(--camo-shape-small, 6px);
    background: var(--camo-color-surface-container, ButtonFace);
    color: var(--camo-color-on-surface, ButtonText);
    font: inherit;
  }
  .bar button,
  .bar select {
    cursor: pointer;
  }
  .bar button:disabled {
    opacity: 0.4;
    cursor: default;
  }
  .bar .spacer {
    flex: 1;
    min-width: 0;
  }
  /* A single icon: square, centred. */
  .bar .icon {
    display: grid;
    place-items: center;
    width: ${CONTROL_HEIGHT}px;
    padding: 0;
  }
  .bar .icon svg {
    width: 16px;
    height: 16px;
  }
  .bar .icon[aria-expanded="true"],
  .bar .icon[aria-pressed="true"] {
    background: var(--camo-color-secondary-container, ButtonFace);
    color: var(--camo-color-on-secondary-container, ButtonText);
  }
  /*
   * While a drawer is only peeking, its toggle reads as a tab: it grows down over the bar's edge,
   * loses its bottom border and takes the drawer's colour, so button and drawer look like one
   * piece, like a folder tab (#69 A8).
   */
  .bar .icon.tab {
    align-self: flex-end;
    height: ${BAR_HEIGHT - 4}px;
    margin-bottom: -1px;
    border-bottom-color: transparent;
    border-radius: 6px 6px 0 0;
    background: var(--camo-color-surface-container-low, Canvas);
    position: relative;
    z-index: 4;
  }
  /* Buttons joined into one control, for the view switch and the "Show" choices. */
  .bar .group {
    display: flex;
  }
  .bar .group button {
    padding: 0 12px;
    border-radius: 0;
  }
  .bar .group button + button {
    margin-left: -1px;
  }
  .bar .group button:first-child {
    border-radius: 6px 0 0 6px;
  }
  .bar .group button:last-child {
    border-radius: 0 6px 6px 0;
  }
  .bar .group button.icon {
    padding: 0;
  }
  .bar .group button[aria-pressed="true"] {
    background: var(--camo-color-primary, Highlight);
    border-color: var(--camo-color-primary, Highlight);
    color: var(--camo-color-on-primary, HighlightText);
  }
  /* The search icon grows into its field in place. */
  .bar .search {
    display: flex;
    align-items: center;
    gap: 4px;
  }
  .bar .search input {
    width: 180px;
    padding: 0 8px;
  }
  .bar input {
    accent-color: var(--camo-color-primary, AccentColor);
  }
  .bar :focus-visible {
    outline: 2px solid var(--camo-color-primary, Highlight);
  }
`;
