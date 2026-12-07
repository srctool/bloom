// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Bloom contributors

/**
 * Zoom and pan of one image in the carousel (FR-8). A scale of 1 shows one image pixel per CSS
 * pixel (100%); `x` and `y` move the image's centre from the box's centre. Pure, so it's tested
 * without a browser.
 */
export interface Size {
  width: number;
  height: number;
}

export interface Zoom {
  scale: number;
  x: number;
  y: number;
}

export const MAX_SCALE = 8;

/** The whole image in the box. A small image keeps its own size. */
export function fitted(image: Size, box: Size): Zoom {
  const scale = Math.min(1, box.width / image.width, box.height / image.height);
  return { scale, x: 0, y: 0 };
}

const limit = (value: number, size: number, box: number) => {
  const most = Math.max(0, (size - box) / 2);
  // `+ 0` turns a negative zero into zero.
  return Math.min(most, Math.max(-most, value)) + 0;
};

export function panned(view: Zoom, dx: number, dy: number, image: Size, box: Size): Zoom {
  return {
    scale: view.scale,
    x: limit(view.x + dx, image.width * view.scale, box.width),
    y: limit(view.y + dy, image.height * view.scale, box.height),
  };
}

/** Zooms to `scale`, keeping what's under `anchor` (from the box's centre) where it is. */
export function zoomed(
  view: Zoom,
  scale: number,
  anchor: { x: number; y: number },
  image: Size,
  box: Size,
): Zoom {
  const next = Math.min(MAX_SCALE, Math.max(fitted(image, box).scale, scale));
  const grown = next / view.scale;
  const x = anchor.x - (anchor.x - view.x) * grown;
  const y = anchor.y - (anchor.y - view.y) * grown;
  return panned({ scale: next, x, y }, 0, 0, image, box);
}
