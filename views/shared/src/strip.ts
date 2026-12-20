// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Bloom contributors

/**
 * The filmstrip holds every item of the folder, tens of thousands of them, so only the cells in
 * view are drawn (NFR-2). Cells are one width, which makes where each is a multiplication.
 */

/** Positions `from` up to, not including, `to`. */
export interface Range {
  from: number;
  to: number;
}

export function inView(
  scroll: number,
  width: number,
  cell: number,
  total: number,
  overscan: number,
): Range {
  const from = Math.max(0, Math.floor(scroll / cell) - overscan);
  const to = Math.min(total, Math.ceil((scroll + width) / cell) + overscan);
  return { from: Math.min(from, to), to };
}

/** Where to scroll to so `position` is in view, centred; `undefined` if it already is. */
export function scrollFor(
  position: number,
  scroll: number,
  width: number,
  cell: number,
): number | undefined {
  const left = position * cell;
  if (left >= scroll && left + cell <= scroll + width) return undefined;
  return Math.max(0, left - (width - cell) / 2);
}
