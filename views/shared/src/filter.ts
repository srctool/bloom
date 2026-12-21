// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Bloom contributors

/**
 * The filter the views agree on (FR-7). The grid has the controls; the folders list is a separate
 * view, so the filter travels to it as the protocol's `bloom.filter` event.
 */
import type { FilterEvent } from "@srctool/bloom-protocol";

export type { FilterEvent };

import { type EventHost, subscribe } from "./events.js";
import type { Host } from "./sidecar.js";

/** The host only delivers topics under the sprout's id. */
export const FILTER_TOPIC = "srctool.bloom.filter";

export const EVERYTHING: FilterEvent = { filter: "all", nameFilter: "" };

/** The "Show" choices in the grid's toolbar and the carousel's, one list for both (#13). */
export const SHOWS = [
  ["all", "All"],
  ["images", "Images"],
  ["videos", "Videos"],
  ["audio", "Audio"],
] as const;

const FILTERS: readonly string[] = ["all", "images", "videos", "audio"];

export function emptyMessage({ filter, nameFilter }: FilterEvent): string {
  return filter === "all" && nameFilter === ""
    ? "No images, videos or audio in this folder."
    : "Nothing matches the filter.";
}

export async function sendFilter(host: Host, query: FilterEvent): Promise<void> {
  await host.request("events.publish", { topic: FILTER_TOPIC, payload: query });
}

export function onFilter(host: EventHost, handler: (query: FilterEvent) => void): Promise<void> {
  return subscribe(host, FILTER_TOPIC, (payload) => {
    const { filter, nameFilter } = (payload ?? {}) as Partial<FilterEvent>;
    if (filter === undefined || !FILTERS.includes(filter)) return;
    if (typeof nameFilter === "string") handler({ filter, nameFilter });
  });
}
