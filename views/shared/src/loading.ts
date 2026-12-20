// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Bloom contributors

/** When the carousel shows its loading spinner instead of a picture (FR-8, #91). */

/**
 * Whether an image is still to come: it's the item on screen, nothing went wrong, and the picture
 * on screen isn't this item's own. Then a ring turns in the middle, and the sharp picture replaces
 * it in one step: no skeleton in the picture's shape and no soft thumbnail.
 */
export function waitingForImage(
  kind: string | undefined,
  failed: boolean,
  shown: string | undefined,
  wanted: string | undefined,
): boolean {
  return kind === "image" && !failed && (shown === undefined || shown !== wanted);
}

/** What a screen reader says while it turns. */
export function loadingLabel(name: string): string {
  return name ? `Loading ${name}` : "Loading";
}
