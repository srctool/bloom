// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Bloom contributors

/** Opens the project in the sidecar and follows the walk (`bloom.open`, FR-1). */
import type { IndexProgress, OpenResult, Section } from "@srctool/bloom-protocol";

import { type EventHost, subscribe } from "./events.js";
import type { Sidecar } from "./sidecar.js";

/** The protocol's `bloom.index.progress`: the host only delivers topics under the sprout's id. */
export const PROGRESS_TOPIC = "srctool.bloom.index.progress";

export type FolderState =
  /** Sections appear as the walk finds them. */
  | { kind: "walking"; total: number; sections: Section[]; indexId: string }
  | { kind: "ready"; total: number; sections: Section[]; indexId: string }
  | { kind: "failed"; message: string };

export async function followFolder(
  host: EventHost,
  sidecar: Sidecar,
  show: (state: FolderState) => void,
): Promise<void> {
  const open = async () => (await sidecar.call("bloom.open", { root: "" })) as OpenResult;
  const failed = (error: unknown) =>
    show({ kind: "failed", message: error instanceof Error ? error.message : String(error) });
  const present = (kind: "walking" | "ready", { indexId, sections, total }: OpenResult) =>
    show({ kind, indexId, sections, total });

  let indexId: string | undefined;
  let done = false;
  // Progress can overtake the answer to `bloom.open`, so keep what came before the id.
  const early: IndexProgress[] = [];
  const apply = (progress: IndexProgress) => {
    if (progress.indexId !== indexId || done) return;
    done = progress.done;
    // `bloom.open` again is the same index, with the sections as they are now.
    open().then((result) => {
      // An answer to an earlier progress must not undo the final one.
      if (progress.done || !done) present(progress.done ? "ready" : "walking", result);
    }, failed);
  };
  try {
    await subscribe(host, PROGRESS_TOPIC, (payload) => {
      const progress = payload as IndexProgress;
      if (indexId === undefined) early.push(progress);
      else apply(progress);
    });
    const result = await open();
    indexId = result.indexId;
    present("walking", result);
    for (const progress of early.splice(0)) apply(progress);
  } catch (error) {
    failed(error);
  }
}
