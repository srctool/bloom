// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Bloom contributors

/**
 * Reveal and Open With (FR-12) and the opener for media files from any sprout's file tree
 * (FR-13). The host does the reveal and the picker; the opener is told the files' addresses and
 * Bloom finds them in its own index, since `bloom.position` asks for an id and a view can't make
 * one (a Protocol change would be needed to ask by path).
 */
import type { Item, ItemsResult } from "@srctool/bloom-protocol";

import { type FileRef, fileUri } from "./files.js";
import type { Host, Sidecar } from "./sidecar.js";

const ADDRESS = /^croft:\/\/local\/([^/]+)\/(.+)$/;

/** Which project and file below it an address from the host names; `undefined` for any other. */
export function parseFileUri(uri: string): ({ project: string } & FileRef) | undefined {
  const match = ADDRESS.exec(uri);
  if (!match?.[1] || !match[2]) return undefined;
  let path = match[2];
  try {
    path = decodeURI(path);
  } catch {
    // Not percent-encoded after all: `fileUri` writes names as they are.
  }
  const cut = path.lastIndexOf("/");
  return {
    project: match[1],
    section: cut < 0 ? "" : path.slice(0, cut),
    name: path.slice(cut + 1),
  };
}

async function projectId(host: Host): Promise<string | undefined> {
  const active = (await host.request("projects.active")) as { project?: { id?: string } } | null;
  return active?.project?.id;
}

function fail(host: Host, what: string, error: unknown) {
  const why = error instanceof Error ? error.message : String(error);
  return host.request("ui.notify", { level: "error", message: `Couldn't ${what}: ${why}` });
}

/** Shows the file in the system's file manager, through the host. */
export async function reveal(host: Host, file: FileRef): Promise<void> {
  try {
    const project = await projectId(host);
    if (!project) throw new Error("No project is open.");
    await host.request("fs.reveal", { uri: fileUri(project, file.section, file.name) });
  } catch (error) {
    await fail(host, `reveal “${file.name}”`, error);
  }
}

/** Opens the host's Open With picker for the file. */
export async function openWith(host: Host, file: FileRef): Promise<void> {
  try {
    const project = await projectId(host);
    if (!project) throw new Error("No project is open.");
    const uri = fileUri(project, file.section, file.name);
    await host.request("openers.open", { uri, target: "ask" });
  } catch (error) {
    await fail(host, `open “${file.name}”`, error);
  }
}

/** A folder's run of positions in the index, as `Section` gives it. */
export interface Run {
  path: string;
  count: number;
}

const PAGE = 200;

/**
 * The position in the whole index of the named file, reading its folder's run in pages;
 * `undefined` when the index (under its filter) doesn't hold it.
 */
export async function locate(
  sidecar: Sidecar,
  indexId: string,
  sections: readonly Run[],
  file: FileRef,
): Promise<number | undefined> {
  let start = 0;
  for (const section of sections) {
    if (section.path !== file.section) {
      start += section.count;
      continue;
    }
    for (let at = 0; at < section.count; at += PAGE) {
      const count = Math.min(PAGE, section.count - at);
      const params = { indexId, from: start + at, count };
      const { items } = (await sidecar.call("bloom.items", params)) as ItemsResult;
      const found = items.findIndex((item: Item) => item.name === file.name);
      if (found >= 0) return start + at + found;
    }
    return undefined;
  }
  return undefined;
}
