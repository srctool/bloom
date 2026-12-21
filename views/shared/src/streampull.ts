// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Bloom contributors

/**
 * The stream puller (FR-16): reads a converted video from the host's `streams.read` and hands it
 * to the buffer, reading again only when the buffer has room, so the host's own bounded stream
 * fills and the sidecar slows down instead of the webview's memory growing.
 */
export interface ReadResult {
  /** Base64; empty when the wait ran out with the stream still open, or when done. */
  data: string;
  done: boolean;
}

export type Read = (streamId: string, maxBytes: number) => Promise<ReadResult>;

/** What the puller feeds; the buffer controller. */
export interface Sink {
  append(data: Uint8Array): void;
  end(): void;
  ready(): Promise<void>;
}

/** Bytes asked for with each read: a fragment or two, well under the host's 1 MiB cap. */
export const READ_BYTES = 256 * 1024;

export function fromBase64(text: string): Uint8Array {
  const raw = atob(text);
  const bytes = new Uint8Array(raw.length);
  for (let i = 0; i < raw.length; i++) bytes[i] = raw.charCodeAt(i);
  return bytes;
}

/**
 * Pulls until the stream is done. `current` says whether this stream is still the one wanted: a
 * seek makes the old stream stale, and what it still delivers is dropped. Resolves `true` when
 * the stream ended and `false` when it went stale; a failed read rejects.
 */
export async function pull(
  read: Read,
  streamId: string,
  sink: Sink,
  current: () => boolean,
): Promise<boolean> {
  for (;;) {
    await sink.ready();
    if (!current()) return false;
    const result = await read(streamId, READ_BYTES);
    if (!current()) return false;
    if (result.data) sink.append(fromBase64(result.data));
    if (result.done) {
      sink.end();
      return true;
    }
  }
}
