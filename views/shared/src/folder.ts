// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Bloom contributors

/** Opens the project in the sidecar and follows the walk (`bloom.open`, FR-1). */
import type { IndexProgress, OpenResult } from "@srctool/bloom-protocol";

import type { Host, Sidecar } from "./sidecar.js";

/** The protocol's `bloom.index.progress`: the host only delivers topics under the sprout's id. */
export const PROGRESS_TOPIC = "srctool.bloom.index.progress";

export type FolderState =
  | { kind: "walking"; found: number }
  | { kind: "ready"; total: number; folders: number }
  | { kind: "failed"; message: string };

export interface EventHost extends Host {
  onNotification(method: string, handler: (params: unknown) => void): unknown;
}

export async function followFolder(
  host: EventHost,
  sidecar: Sidecar,
  show: (state: FolderState) => void,
): Promise<void> {
  const open = async () => (await sidecar.call("bloom.open", { root: "" })) as OpenResult;
  const failed = (error: unknown) =>
    show({ kind: "failed", message: error instanceof Error ? error.message : String(error) });
  const finish = async () => {
    const result = await open();
    show({ kind: "ready", total: result.total, folders: result.sections.length });
  };

  let indexId: string | undefined;
  // Progress can overtake the answer to `bloom.open`, so keep what came before the id.
  const early: IndexProgress[] = [];
  const apply = (progress: IndexProgress) => {
    if (progress.indexId !== indexId) return;
    if (progress.done) finish().catch(failed);
    else show({ kind: "walking", found: progress.found });
  };
  host.onNotification("events.event", (params) => {
    const event = params as { topic: string; payload: IndexProgress };
    if (event.topic !== PROGRESS_TOPIC) return;
    if (indexId === undefined) early.push(event.payload);
    else apply(event.payload);
  });

  try {
    await host.request("events.subscribe", { topic: PROGRESS_TOPIC });
    const result = await open();
    indexId = result.indexId;
    show({ kind: "walking", found: result.total });
    for (const progress of early.splice(0)) apply(progress);
  } catch (error) {
    failed(error);
  }
}
