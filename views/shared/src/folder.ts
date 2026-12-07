// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Bloom contributors

/** Opens the project in the sidecar and follows the walk (`bloom.open`, FR-1). */
import type { FilterEvent, IndexProgress, OpenResult, Section } from "@srctool/bloom-protocol";

import { type EventHost, subscribe } from "./events.js";
import { EVERYTHING } from "./filter.js";
import type { Sidecar } from "./sidecar.js";

/** The protocol's `bloom.index.progress`: the host only delivers topics under the sprout's id. */
export const PROGRESS_TOPIC = "srctool.bloom.index.progress";

export type FolderState =
  /** Sections appear as the walk finds them. */
  | { kind: "walking"; total: number; sections: Section[]; indexId: string }
  | { kind: "ready"; total: number; sections: Section[]; indexId: string }
  | { kind: "failed"; message: string };

export interface Following {
  /** Follows the same folder through another filter (FR-7). */
  query(query: FilterEvent): Promise<void>;
}

export async function followFolder(
  host: EventHost,
  sidecar: Sidecar,
  show: (state: FolderState) => void,
): Promise<Following> {
  let query = EVERYTHING;
  /** Raised with each filter, so answers for an earlier one are dropped. */
  let turn = 0;
  let indexId: string | undefined;
  let done = false;
  // Progress can overtake the answer to `bloom.open`, so keep what came before the id.
  let early: IndexProgress[] = [];

  const open = async () => (await sidecar.call("bloom.open", { root: "", ...query })) as OpenResult;
  const failed = (error: unknown) =>
    show({ kind: "failed", message: error instanceof Error ? error.message : String(error) });
  const present = (kind: "walking" | "ready", { indexId, sections, total }: OpenResult) =>
    show({ kind, indexId, sections, total });

  const apply = (progress: IndexProgress) => {
    if (progress.indexId !== indexId || done) return;
    done = progress.done;
    const mine = turn;
    // `bloom.open` again is the same index, with the sections as they are now.
    open().then(
      (result) => {
        // An answer to an earlier progress must not undo the final one.
        if (mine === turn && (progress.done || !done)) {
          present(progress.done ? "ready" : "walking", result);
        }
      },
      (error: unknown) => {
        if (mine === turn) failed(error);
      },
    );
  };

  const start = async () => {
    const mine = ++turn;
    indexId = undefined;
    done = false;
    early = [];
    try {
      const result = await open();
      if (mine !== turn) return;
      indexId = result.indexId;
      present("walking", result);
      for (const progress of early.splice(0)) apply(progress);
    } catch (error) {
      if (mine === turn) failed(error);
    }
  };

  const following: Following = {
    query: (next) => {
      query = next;
      return start();
    },
  };
  try {
    await subscribe(host, PROGRESS_TOPIC, (payload) => {
      const progress = payload as IndexProgress;
      if (indexId === undefined) early.push(progress);
      else apply(progress);
    });
  } catch (error) {
    failed(error);
    return following;
  }
  await start();
  return following;
}
