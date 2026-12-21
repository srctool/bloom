// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Bloom contributors

/**
 * What the viewer needs of the host to play a converted video (FR-16): the stream (`streams.read`),
 * a seek (`bloom.play.seek`) and the play's state (`bloom.play.state`, whose quality the control
 * bar shows and whose step down makes the player ask for a new stream).
 */
import type { PlayState, SeekResult } from "@srctool/bloom-protocol";
import { type EventHost, subscribe } from "./events.js";
import type { PlayerHost } from "./mseplayer.js";
import type { Sidecar } from "./sidecar.js";
import type { ReadResult } from "./streampull.js";

export const PLAY_STATE_TOPIC = "srctool.bloom.play.state";

export interface StreamHost extends PlayerHost {
  /** Listens to the state of plays; returns how to stop. Nothing is subscribed until the first. */
  states(listener: (state: PlayState) => void): () => void;
}

export function hostStreams(host: EventHost, sidecar: Sidecar): StreamHost {
  const listeners = new Set<(state: PlayState) => void>();
  let subscribed = false;
  return {
    read: async (streamId, maxBytes) =>
      (await host.request("streams.read", { streamId, maxBytes })) as ReadResult,
    seek: async (playId, at) =>
      ((await sidecar.call("bloom.play.seek", { playId, at })) as SeekResult).streamId,
    states: (listener) => {
      listeners.add(listener);
      if (!subscribed) {
        subscribed = true;
        subscribe(host, PLAY_STATE_TOPIC, (payload) => {
          for (const each of listeners) each(payload as PlayState);
        }).catch(() => {
          // Without states the picture still plays; only the chip and the step down are missing.
        });
      }
      return () => {
        listeners.delete(listener);
      };
    },
  };
}
