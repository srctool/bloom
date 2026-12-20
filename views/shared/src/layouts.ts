// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Bloom contributors

/**
 * The grid and the carousel are two workbench layouts, each a view of its own (ADR-68, #64). A
 * view can't see the other's state, so the shown item, the filter and the folder travel in the
 * `params` of `workbench.setLayout` and arrive with `workbench.layoutChanged`.
 */
import type { FilterEvent } from "@srctool/bloom-protocol";

import { restoredTree, type TreeState } from "./dock.js";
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
  /** The folder tree's docking and width, so both layouts' trees stay in step (FR-6). */
  tree?: TreeState | undefined;
}

const FILTERS: readonly string[] = ["all", "images", "videos", "audio"];

/** What came in the notification, with anything that isn't right left out. */
export function readHandoff(params: unknown): Handoff {
  if (typeof params !== "object" || params === null) return {};
  const { id, query, scope, tree } = params as Record<string, unknown>;
  const read: Handoff = {};
  if (typeof id === "string" && id !== "") read.id = id;
  if (typeof scope === "string") read.scope = scope;
  if (typeof tree === "object" && tree !== null)
    read.tree = restoredTree(tree as Partial<TreeState>);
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
  if (handoff.tree !== undefined) params.tree = handoff.tree;
  await host.request("workbench.setLayout", { layoutId, params });
}

/** What a switch to a layout changes in the view that takes over. */
export interface Plan {
  scope: string | undefined;
  query: FilterEvent;
  /** The folder to show differs: positions mean something else, so what was shown is dropped. */
  scopeChanged: boolean;
  /** The filter differs: another index is opened. */
  queryChanged: boolean;
}

/**
 * Bloom's own switches always carry the filter, and the folder with it (`undefined` is every
 * folder); one the host's picker made carries nothing, so the view keeps what it had (#104).
 */
export function planHandoff(
  now: { scope: string | undefined; query: FilterEvent },
  handoff: Handoff,
): Plan {
  if (handoff.query === undefined) {
    return { ...now, scopeChanged: false, queryChanged: false };
  }
  return {
    scope: handoff.scope,
    query: handoff.query,
    scopeChanged: handoff.scope !== now.scope,
    queryChanged: !sameQuery(handoff.query, now.query),
  };
}

/**
 * `workbench.layoutChanged` can arrive before the view has finished starting, when the host loads
 * its frame for the first time because of that very switch: keeps the last one until the view is
 * ready for it, so the folder handed over isn't lost (#104).
 */
export class LayoutEvents {
  #pending: unknown;
  #handler: ((params: unknown) => void) | undefined;

  push(params: unknown): void {
    if (this.#handler) this.#handler(params);
    else this.#pending = params;
  }

  /** From now on events go straight to `handler`; the one that came first is delivered now. */
  ready(handler: (params: unknown) => void): boolean {
    this.#handler = handler;
    const pending = this.#pending;
    this.#pending = undefined;
    if (pending === undefined) return false;
    handler(pending);
    return true;
  }
}
