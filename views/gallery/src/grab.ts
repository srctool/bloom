// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Bloom contributors

/** Reads a video's length and draws its first frame with the webview itself (Q6, FR-4). */
import type { Frame } from "@srctool/bloom-shared";

/** The picture's longer side in pixels: a tile is at most this big. */
const EDGE = 256;

export function grabFrame(url: string, signal: AbortSignal): Promise<Frame> {
  return new Promise((resolve) => {
    const video = document.createElement("video");
    video.muted = true;
    video.preload = "metadata";
    video.crossOrigin = "anonymous";
    let durationMs: number | undefined;
    const end = (frame: Frame) => {
      signal.removeEventListener("abort", stop);
      // Dropping the source lets the webview close the file and its decoder at once.
      video.removeAttribute("src");
      video.load();
      resolve(frame);
    };
    const stop = () => end({});
    signal.addEventListener("abort", stop);
    video.onloadedmetadata = () => {
      durationMs = Number.isFinite(video.duration) ? video.duration * 1000 : undefined;
      // The very first frame is often black; a moment in is the one a player shows.
      video.currentTime = Math.min(0.1, video.duration / 2 || 0);
    };
    video.onseeked = () => {
      const { videoWidth: width, videoHeight: height } = video;
      if (!width || !height) return end({ durationMs });
      const scale = EDGE / Math.min(width, height);
      const canvas = document.createElement("canvas");
      canvas.width = Math.round(width * scale);
      canvas.height = Math.round(height * scale);
      try {
        canvas.getContext("2d")?.drawImage(video, 0, 0, canvas.width, canvas.height);
        end({ url: canvas.toDataURL("image/jpeg", 0.8), durationMs });
      } catch {
        // A canvas the host's stream has tainted can't be read: the length alone is still shown.
        end({ durationMs });
      }
    };
    video.onerror = () => end({ durationMs });
    video.src = url;
  });
}
