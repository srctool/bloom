// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Bloom contributors

/**
 * Thumbnails from the sidecar (`bloom.thumbs`, FR-4). Until the host serves `streams`, a
 * stream's thumbnails arrive as events with base64 WebP.
 */
import type { ThumbsEvent, ThumbsResult } from "@srctool/bloom-protocol";

import { type EventHost, subscribe } from "./events.js";
import type { Sidecar } from "./sidecar.js";

export const THUMBS_TOPIC = "srctool.bloom.thumbs";

/** How many events of streams not yet known are kept; more belong to other views. */
const KEEP = 64;

/** `url` is `undefined` for a file that has no thumbnail: show the placeholder. */
export type Show = (id: string, url: string | undefined) => void;

export interface ThumbStream {
  cancel(): Promise<void>;
}

export interface ThumbLoader {
  load(indexId: string, ids: string[], size: number, show: Show): Promise<ThumbStream>;
}

export async function thumbLoader(host: EventHost, sidecar: Sidecar): Promise<ThumbLoader> {
  const streams = new Map<string, Show>();
  // A thumbnail can overtake the answer that names its stream.
  let early: ThumbsEvent[] = [];
  const apply = (event: ThumbsEvent, show: Show) => {
    for (const thumb of event.thumbs) {
      show(thumb.id, thumb.webp === undefined ? undefined : `data:image/webp;base64,${thumb.webp}`);
    }
    if (event.done) streams.delete(event.streamId);
  };
  await subscribe(host, THUMBS_TOPIC, (payload) => {
    const event = payload as ThumbsEvent;
    const show = streams.get(event.streamId);
    if (show) apply(event, show);
    else early = [...early.slice(1 - KEEP), event];
  });

  return {
    async load(indexId, ids, size, show) {
      const params = { indexId, ids, size };
      const { streamId } = (await sidecar.call("bloom.thumbs", params)) as ThumbsResult;
      streams.set(streamId, show);
      const mine = early.filter((event) => event.streamId === streamId);
      early = early.filter((event) => event.streamId !== streamId);
      for (const event of mine) apply(event, show);
      return {
        async cancel() {
          if (streams.delete(streamId)) await sidecar.call("bloom.thumbs.cancel", { streamId });
        },
      };
    },
  };
}
