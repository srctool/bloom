// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Bloom contributors

/**
 * The grid and the carousel are two workbench layouts, each a view of its own (ADR-68, #64). A
 * view can't see the other's state, so the shown item, the filter and the folder travel in the
 * `params` of `workbench.setLayout` and arrive with `workbench.layoutChanged`.
 */
import type { FilterEvent } from "@srctool/bloom-protocol";

import { EVERYTHING } from "./filter.js";
import type { Host } from "./sidecar.js";

export const GRID = "grid";
export const CAROUSEL = "carousel";

/** What one layout tells the other when it takes over. */
export interface Handoff {
  /** The item shown or selected, which the other layout opens or reveals. */
  id?: string | undefined;
  /** The filter (FR-7): the layouts show the same files. */
  query?: FilterEvent | undefined;
  /** The folder chosen in the folders list; `undefined` is every folder. */
  scope?: string | undefined;
}

const FILTERS: readonly string[] = ["all", "images", "videos", "audio"];

/** What came in the notification, with anything that isn't right left out. */
export function readHandoff(params: unknown): Handoff {
  if (typeof params !== "object" || params === null) return {};
  const { id, query, scope } = params as Record<string, unknown>;
  const read: Handoff = {};
  if (typeof id === "string" && id !== "") read.id = id;
  if (typeof scope === "string") read.scope = scope;
  if (typeof query === "object" && query !== null) {
    const { filter, nameFilter } = query as Record<string, unknown>;
    if (typeof filter === "string" && FILTERS.includes(filter)) {
      read.query = {
        filter: filter as FilterEvent["filter"],
        nameFilter: typeof nameFilter === "string" ? nameFilter : EVERYTHING.nameFilter,
      };
    }
  }
  return read;
}

/** The layout and notification both carry the layout's id; `undefined` for anything else. */
export function readLayout(params: unknown): { layoutId: string; handoff: Handoff } | undefined {
  if (typeof params !== "object" || params === null) return undefined;
  const { layoutId, params: inner } = params as { layoutId?: unknown; params?: unknown };
  return typeof layoutId === "string" ? { layoutId, handoff: readHandoff(inner) } : undefined;
}

/** Whether two filters are the same, so a layout re-opens its index only when it must. */
export function sameQuery(a: FilterEvent, b: FilterEvent): boolean {
  return a.filter === b.filter && a.nameFilter === b.nameFilter;
}

/** Shows `layoutId`, handing it what it needs to carry on from where the other one was. */
export async function switchTo(host: Host, layoutId: string, handoff: Handoff): Promise<void> {
  const params: Record<string, unknown> = {};
  if (handoff.id !== undefined) params.id = handoff.id;
  if (handoff.query !== undefined) params.query = handoff.query;
  if (handoff.scope !== undefined) params.scope = handoff.scope;
  await host.request("workbench.setLayout", { layoutId, params });
}
