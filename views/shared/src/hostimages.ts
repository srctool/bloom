// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Bloom contributors

/**
 * Pictures at the right size from Croft's image cache (`fs.imageUrl`, Croft 0.4.0, #76): a
 * grid version (320 px) and a carousel version (1600 px) of a project image, made by the host in
 * the background. It answers `ready` with an address for an `<img>`, `pending` while it makes the
 * picture (`fs.imageReady` follows), or `failed` for a file it can't make one of. Anything but
 * `ready` falls back to Bloom's own path (the sidecar's thumbnails and `bloom.media`).
 */
import { type FileRef, fileUri } from "./files.js";

export type ImageSize = "grid" | "carousel";

export type Made = { state: "ready"; url: string } | { state: "pending" } | { state: "failed" };

/** How long a pending picture is waited for before the fallback takes over. */
export const PENDING_MS = 6000;

export interface HostImages {
  ask(file: FileRef, size: ImageSize): Promise<Made>;
  /** Calls `handler` once when the host has made that picture; returns what stops waiting. */
  ready(file: FileRef, size: ImageSize, handler: (url: string) => void): () => void;
}

/** What the host's client offers: requests, and one listener for each notification. */
export interface ImageHost {
  request(method: string, params?: unknown): Promise<unknown>;
  onNotification(method: string, handler: (params: unknown) => void): unknown;
}

export function hostImages(host: ImageHost): HostImages {
  const waiting = new Map<string, Set<(url: string) => void>>();
  const key = (uri: string, size: string) => `${size} ${uri}`;
  host.onNotification("fs.imageReady", (params) => {
    const { uri, size, url } = params as { uri: string; size: string; url: string };
    const handlers = waiting.get(key(uri, size));
    waiting.delete(key(uri, size));
    for (const handler of handlers ?? []) handler(url);
  });
  let project: Promise<string | undefined> | undefined;
  const projectId = () => {
    project ??= host.request("projects.active").then(
      (active) => (active as { project?: { id?: string } } | null)?.project?.id,
      () => undefined,
    );
    return project;
  };
  const uriOf = async (file: FileRef) => {
    const id = await projectId();
    return id === undefined ? undefined : fileUri(id, file.section, file.name);
  };
  return {
    async ask(file, size) {
      try {
        const uri = await uriOf(file);
        if (uri === undefined) return { state: "failed" };
        const made = (await host.request("fs.imageUrl", { uri, size })) as {
          state?: string;
          url?: string;
        } | null;
        if (made?.state === "ready" && made.url) return { state: "ready", url: made.url };
        return { state: made?.state === "pending" ? "pending" : "failed" };
      } catch {
        // An older host or a refusal: the fallback path shows the picture.
        return { state: "failed" };
      }
    },
    ready(file, size, handler) {
      let off = false;
      let at: string | undefined;
      uriOf(file).then((uri) => {
        if (off || uri === undefined) return;
        at = key(uri, size);
        const set = waiting.get(at) ?? new Set();
        set.add(handler);
        waiting.set(at, set);
      });
      return () => {
        off = true;
        if (at !== undefined) waiting.get(at)?.delete(handler);
      };
    },
  };
}
