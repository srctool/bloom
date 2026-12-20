// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Bloom contributors

/** The host's events by topic. The client takes one listener per notification, so share it. */
import type { Host } from "./sidecar.js";

export interface EventHost extends Host {
  onNotification(method: string, handler: (params: unknown) => void): unknown;
}

type Handler = (payload: unknown) => void;

const topics = new WeakMap<EventHost, Map<string, Handler[]>>();

export async function subscribe(host: EventHost, topic: string, handler: Handler): Promise<void> {
  let handlers = topics.get(host);
  if (!handlers) {
    const mine = new Map<string, Handler[]>();
    host.onNotification("events.event", (params) => {
      const event = params as { topic: string; payload: unknown };
      for (const each of mine.get(event.topic) ?? []) each(event.payload);
    });
    topics.set(host, mine);
    handlers = mine;
  }
  handlers.set(topic, [...(handlers.get(topic) ?? []), handler]);
  await host.request("events.subscribe", { topic });
}
