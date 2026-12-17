// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Bloom contributors

/**
 * The grid and the carousel are two workbench layouts the host switches (Croft ADR-68). The two
 * views are separate, so where to go travels as the layout's `params`.
 */
import type { FilterEvent } from "@srctool/bloom-protocol";

import { isFilter } from "./filter.js";
import type { Host } from "./sidecar.js";

/** As the manifest names them. */
export const GRID_LAYOUT = "grid";
export const CAROUSEL_LAYOUT = "carousel";

/** Where the view being shown should be: a file in the order of a filter. */
export interface Place {
  /** Used when `id` isn't given, or its file is gone. */
  position: number;
  id?: string;
  query: FilterEvent;
  /** Open the info panel too (⌘I in the grid). */
  info?: boolean;
}

export interface LayoutHost extends Host {
  onNotification(method: string, handler: (params: unknown) => void): unknown;
}

function asPlace(value: unknown): Place | undefined {
  const { position, id, query, info } = (value ?? {}) as Partial<Place>;
  if (!Number.isInteger(position) || (position as number) < 0 || !isFilter(query)) return undefined;
  return {
    position: position as number,
    query,
    ...(typeof id === "string" ? { id } : {}),
    ...(info === true ? { info } : {}),
  };
}

export async function showLayout(host: Host, layoutId: string, place: Place): Promise<void> {
  await host.request("workbench.setLayout", { layoutId, params: place });
}

/**
 * Calls `handler` each time the current layout changes. `place` is `undefined` when the host's own
 * switcher did it. A view may register only once.
 */
export function onLayout(
  host: LayoutHost,
  handler: (layoutId: string, place: Place | undefined) => void,
): void {
  host.onNotification("workbench.layoutChanged", (params) => {
    const { layoutId, params: where } = (params ?? {}) as { layoutId?: unknown; params?: unknown };
    if (typeof layoutId === "string") handler(layoutId, asPlace(where));
  });
}
