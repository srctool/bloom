// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Bloom contributors

/**
 * Jumping from the folders list to a section of the grid (FR-6). The two are separate views, so
 * the click travels as the protocol's `bloom.jump` event.
 */
import type { JumpEvent } from "@srctool/bloom-protocol";

import { type EventHost, subscribe } from "./events.js";
import { layout } from "./layout.js";
import type { Host } from "./sidecar.js";

/** The host only delivers topics under the sprout's id. */
export const JUMP_TOPIC = "srctool.bloom.jump";

/** What a section is called on screen; the project's own folder has an empty path. */
export function folderName(path: string): string {
  return path || "Top folder";
}

/** `undefined` chooses everything. */
export async function sendJump(host: Host, section: string | undefined): Promise<void> {
  const payload: JumpEvent | { section: null } = { section: section ?? null } as JumpEvent;
  await host.request("events.publish", { topic: JUMP_TOPIC, payload });
}

export function onJump(
  host: EventHost,
  handler: (section: string | undefined) => void,
): Promise<void> {
  return subscribe(host, JUMP_TOPIC, (payload) => {
    const section = (payload as { section?: unknown } | null)?.section;
    if (typeof section === "string") handler(section);
    else if (section === null) handler(undefined);
  });
}

/** Where the grid scrolls for a jump, with the section expanded if it was collapsed. */
export function jumpTarget(
  sections: readonly { path: string; count: number }[],
  columns: number,
  collapsed: ReadonlySet<string>,
  section: string,
): { row: number; collapsed: Set<string> } | undefined {
  const open = new Set(collapsed);
  open.delete(section);
  const row = layout(sections, columns, open).findIndex(
    (each) => each.kind === "header" && each.path === section,
  );
  return row < 0 ? undefined : { row, collapsed: open };
}
