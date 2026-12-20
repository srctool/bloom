// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Bloom contributors

/** The info panel's facts (B5, FR-10): asked from the sidecar and put into words. */
import type { InfoResult } from "@srctool/bloom-protocol";

import { folderName } from "./jump.js";
import type { Sidecar } from "./sidecar.js";

export type Info = InfoResult | { error: string };

/** What only the player knows about a video. */
export interface Played {
  width: number;
  height: number;
  durationMs: number;
}

const UNKNOWN = "—";
const UNITS = ["KB", "MB", "GB", "TB"];

export function bytes(size: number, locale?: string): string {
  if (size < 1024) return size === 1 ? "1 byte" : `${size} bytes`;
  let value = size;
  let unit = -1;
  while (value >= 1024 && unit < UNITS.length - 1) {
    value /= 1024;
    unit++;
  }
  return `${value.toLocaleString(locale, { maximumFractionDigits: 1 })} ${UNITS[unit]}`;
}

/** `undefined` when the player can't say, as for a stream without an end. */
export function duration(ms: number): string | undefined {
  if (!Number.isFinite(ms)) return undefined;
  const total = Math.floor(ms / 1000);
  const two = (part: number) => String(part).padStart(2, "0");
  const hours = Math.floor(total / 3600);
  const minutes = Math.floor(total / 60) % 60;
  const seconds = two(total % 60);
  return hours ? `${hours}:${two(minutes)}:${seconds}` : `${minutes}:${seconds}`;
}

export function infoRows(
  info: InfoResult,
  played?: Played,
  locale?: string,
): [label: string, value: string][] {
  const width = info.width ?? played?.width;
  const height = info.height ?? played?.height;
  const length = info.durationMs ?? played?.durationMs;
  const date = (ms: number | undefined) =>
    ms === undefined
      ? UNKNOWN
      : new Date(ms).toLocaleString(locale, { dateStyle: "medium", timeStyle: "short" });
  return [
    ["Name", info.name],
    ["Folder", folderName(info.folder)],
    ["Size", bytes(info.size, locale)],
    ["Dimensions", width && height ? `${width} × ${height}` : UNKNOWN],
    ["Created", date(info.created)],
    ["Modified", date(info.modified)],
    ["Duration", (length === undefined ? undefined : duration(length)) ?? UNKNOWN],
    ["Codec", info.codec ?? UNKNOWN],
  ];
}

export class ItemInfo {
  #sidecar: Sidecar;
  #changed: () => void;
  #id: string | undefined;
  #value: Info | undefined;

  constructor(sidecar: Sidecar, changed: () => void) {
    this.#sidecar = sidecar;
    this.#changed = changed;
  }

  get value(): Info | undefined {
    return this.#value;
  }

  /** The file changed: read it again. */
  refresh(): Promise<void> {
    const id = this.#id;
    this.#id = undefined;
    return this.show(id);
  }

  /** `undefined` when there's nothing to tell about: no item, or the panel is closed. */
  async show(id: string | undefined): Promise<void> {
    if (id === this.#id) return;
    this.#id = id;
    this.#value = undefined;
    this.#changed();
    if (id === undefined) return;
    let value: Info;
    try {
      value = (await this.#sidecar.call("bloom.info", { id })) as InfoResult;
    } catch (error) {
      value = { error: error instanceof Error ? error.message : String(error) };
    }
    if (this.#id !== id) return;
    this.#value = value;
    this.#changed();
  }
}
