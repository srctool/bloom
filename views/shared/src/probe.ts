// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Bloom contributors

import { ErrorCode } from "@srctool/sprout";

import type { Sidecar } from "./sidecar.js";

/**
 * Whether the sidecar answers. Until `bloom.open` does its work (M1-1) it answers "not
 * available", which still proves the call got there.
 */
export async function probeSidecar(sidecar: Sidecar): Promise<boolean> {
  try {
    await sidecar.call("bloom.open");
    return true;
  } catch (error) {
    return (error as { code?: unknown }).code === ErrorCode.NotAvailable;
  }
}
