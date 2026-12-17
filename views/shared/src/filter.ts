// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Bloom contributors

/**
 * The filter the views agree on (FR-7). The grid has the controls; the folders list is a separate
 * view, so the filter travels to it as the protocol's `bloom.filter` event.
 */
import type { FilterEvent } from "@srctool/bloom-protocol";

import { type EventHost, subscribe } from "./events.js";
import type { Host } from "./sidecar.js";

/** The host only delivers topics under the sprout's id. */
export const FILTER_TOPIC = "srctool.bloom.filter";

export const EVERYTHING: FilterEvent = { filter: "all", nameFilter: "" };

const FILTERS: readonly string[] = ["all", "images", "videos", "audio"];

export function isFilter(value: unknown): value is FilterEvent {
  const { filter, nameFilter } = (value ?? {}) as Partial<FilterEvent>;
  return filter !== undefined && FILTERS.includes(filter) && typeof nameFilter === "string";
}

export function emptyMessage({ filter, nameFilter }: FilterEvent): string {
  return filter === "all" && nameFilter === ""
    ? "No images or videos in this folder."
    : "Nothing matches the filter.";
}

export async function sendFilter(host: Host, query: FilterEvent): Promise<void> {
  await host.request("events.publish", { topic: FILTER_TOPIC, payload: query });
}

export function onFilter(host: EventHost, handler: (query: FilterEvent) => void): Promise<void> {
  return subscribe(host, FILTER_TOPIC, (payload) => {
    if (isFilter(payload)) handler({ filter: payload.filter, nameFilter: payload.nameFilter });
  });
}
