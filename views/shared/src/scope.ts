// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Bloom contributors

/**
 * One folder of the index as if it were all of it. A folder's subtree is one unbroken run of
 * positions (`FolderKey`), so the views only have to move positions by where the run starts.
 */
import type { PositionResult } from "@srctool/bloom-protocol";

import type { Sidecar } from "./sidecar.js";

export interface Scoped<S> {
  /** Where the run starts in the whole index. */
  from: number;
  total: number;
  sections: S[];
}

/** `undefined` is everything, and `""` the top folder's own files. */
export function scoped<S extends { path: string; count: number }>(
  sections: readonly S[],
  folder: string | undefined,
): Scoped<S> {
  const inside: S[] = [];
  let from = 0;
  let total = 0;
  for (const section of sections) {
    const { path, count } = section;
    if (folder === undefined || path === folder || (folder && path.startsWith(`${folder}/`))) {
      inside.push(section);
      total += count;
    } else if (inside.length === 0) from += count;
  }
  return { from: inside.length ? from : 0, total, sections: inside };
}

export interface ScopedSidecar extends Sidecar {
  /** From now on position 0 is `from`, and there are `total`. */
  to(from: number, total: number): void;
}

export function scopedSidecar(sidecar: Sidecar): ScopedSidecar {
  let start = 0;
  let length = Number.POSITIVE_INFINITY;
  return {
    to(from, total) {
      start = from;
      length = total;
    },
    async call(method, params) {
      if (method === "bloom.items") {
        const { from, count, ...rest } = params as { from: number; count: number };
        const within = Math.max(0, Math.min(count, length - from));
        return sidecar.call(method, { ...rest, from: start + from, count: within });
      }
      if (method === "bloom.position") {
        const { index } = (await sidecar.call(method, params)) as PositionResult;
        if (index < start || index >= start + length) throw new Error("Not in this folder.");
        return { index: index - start };
      }
      return sidecar.call(method, params);
    },
  };
}
