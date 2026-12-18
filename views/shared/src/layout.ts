// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Bloom contributors

/**
 * The grid as rows (FR-4, FR-5): a header per section, then its tiles. Items are named by their
 * position in the whole index, as `bloom.items` pages them, so collapsing a section moves rows
 * but no positions. Pure, so it's tested without a browser.
 */

/** Tile edge in CSS pixels for each of the slider's five steps (`bloom.thumbs`' `size`). */
export const TILE_SIZES = [96, 128, 176, 240, 320] as const;

export type Row =
  | { kind: "header"; path: string; count: number; collapsed: boolean }
  | { kind: "tiles"; from: number; count: number };

/**
 * One flat grid with no sections (FR-4, as Apple Photos' All Photos): tile rows only, since the
 * folder tree already picks the folder. `total` is the count of items in the whole index.
 */
export function flatLayout(total: number, columns: number): Row[] {
  const rows: Row[] = [];
  for (let from = 0; from < total; from += columns) {
    rows.push({ kind: "tiles", from, count: Math.min(columns, total - from) });
  }
  return rows;
}

/** The tile edge that makes `columns` tiles and their gaps fill `width` exactly. */
export function tileEdge(width: number, columns: number, gap: number): number {
  const count = Math.max(1, columns);
  return Math.max(1, Math.floor((width - gap * (count - 1)) / count));
}

/** The size step after pinching or pressing ⌘+ or ⌘−: zooming in makes bigger tiles. */
export function stepSize(size: number, zoom: "in" | "out"): number {
  const next = size + (zoom === "in" ? 1 : -1);
  return Math.min(TILE_SIZES.length, Math.max(1, next));
}

export type Direction = "left" | "right" | "up" | "down";

export function columnsFor(width: number, tile: number, gap: number): number {
  return Math.max(1, Math.floor((width + gap) / (tile + gap)));
}

export function layout(
  sections: readonly { path: string; count: number }[],
  columns: number,
  collapsed: ReadonlySet<string>,
): Row[] {
  const rows: Row[] = [];
  let start = 0;
  for (const { path, count } of sections) {
    const closed = collapsed.has(path);
    rows.push({ kind: "header", path, count, collapsed: closed });
    for (let at = 0; !closed && at < count; at += columns) {
      rows.push({ kind: "tiles", from: start + at, count: Math.min(columns, count - at) });
    }
    start += count;
  }
  return rows;
}

/** The folder holding the item at `position`. */
export function sectionOf(
  sections: readonly { path: string; count: number }[],
  position: number,
): string | undefined {
  let end = 0;
  for (const { path, count } of sections) {
    end += count;
    if (position < end) return path;
  }
  return undefined;
}

/** The item positions shown by rows `first` to `last`. */
export function positionsIn(rows: readonly Row[], first: number, last: number): number[] {
  const positions: number[] = [];
  for (const row of rows.slice(Math.max(0, first), Math.max(0, last + 1))) {
    if (row.kind !== "tiles") continue;
    for (let i = 0; i < row.count; i++) positions.push(row.from + i);
  }
  return positions;
}

/** The row showing `position`, or `undefined` if it's hidden or past the end. */
export function rowOf(rows: readonly Row[], position: number): number | undefined {
  const index = rows.findIndex(
    (row) => row.kind === "tiles" && position >= row.from && position < row.from + row.count,
  );
  return index < 0 ? undefined : index;
}

/** The position selected after an arrow key. With nothing visible selected, the first tile. */
export function move(
  rows: readonly Row[],
  selected: number | undefined,
  direction: Direction,
): number | undefined {
  const tiles = rows.filter((row) => row.kind === "tiles");
  const at = selected === undefined ? undefined : rowOf(tiles, selected);
  const row = at === undefined ? undefined : tiles[at];
  if (selected === undefined || at === undefined || row === undefined) return tiles[0]?.from;

  const column = selected - row.from;
  const neighbour = tiles[direction === "up" || direction === "left" ? at - 1 : at + 1];
  if (direction === "left") {
    if (column > 0) return selected - 1;
    return neighbour ? neighbour.from + neighbour.count - 1 : selected;
  }
  if (direction === "right") {
    if (column < row.count - 1) return selected + 1;
    return neighbour ? neighbour.from : selected;
  }
  return neighbour ? neighbour.from + Math.min(column, neighbour.count - 1) : selected;
}
