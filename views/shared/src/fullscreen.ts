// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Bloom contributors

/**
 * Full screen goes through the host (FR-9): the view's frame has no `allow="fullscreen"`, so the
 * element's own request would be refused. The host knows the real state, so the viewer only shows
 * what the host last said and never guesses after asking.
 */

export interface FullScreenHost {
  request(method: "ui.setFullScreen", params: { on: boolean }): Promise<unknown>;
  onNotification(method: "ui.fullScreenChanged", handler: (params: { on: boolean }) => void): void;
}

export interface FullScreenTarget {
  fullscreen: boolean;
  addEventListener(type: "bloom-fullscreen-set", listener: (event: Event) => void): void;
}

/** Wires a viewer to the host's full-screen call; a refusal leaves the shown state as it was. */
export function followFullScreen(
  host: FullScreenHost,
  viewer: FullScreenTarget,
  refused: (reason: unknown) => void,
): void {
  viewer.addEventListener("bloom-fullscreen-set", (event) => {
    const { on } = (event as CustomEvent<{ on: boolean }>).detail;
    host.request("ui.setFullScreen", { on }).catch(refused);
  });
  host.onNotification("ui.fullScreenChanged", ({ on }) => {
    viewer.fullscreen = on;
  });
}
