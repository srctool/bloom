// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Bloom contributors

/**
 * What the context menu does with a file (FR-12). Rename and Move to Trash are the only things
 * Bloom changes in the user's folders, both done by the host after the user agrees in its own
 * dialogs (NFR-6); the grid follows through watching (FR-11). Copy Path only reads.
 */
import type { Host } from "./sidecar.js";

export interface FileRef {
  /** The folder below the project; empty for the project's own. */
  section: string;
  name: string;
}

/** Below the project, with `/` on every OS: a view isn't told where the project is on disk. */
export function relativePath({ section, name }: FileRef): string {
  return section ? `${section}/${name}` : name;
}

export async function copyPath(
  host: Host,
  file: FileRef,
  write: (text: string) => Promise<void>,
): Promise<void> {
  try {
    await write(relativePath(file));
  } catch (error) {
    await tell(host, `Couldn't copy the path of “${file.name}”: ${reason(error)}`);
  }
}

export function fileUri(project: string, section: string, name: string): string {
  // The views run on the project's device, which an address calls `local`.
  return `croft://local/${project}/${section ? `${section}/` : ""}${name}`;
}

/** Why `name` can't be a file's new name. */
export function nameProblem(name: string): string | undefined {
  if (!name.trim()) return "A name is needed.";
  if (name === "." || name === ".." || /[/\\]/.test(name)) {
    return "A name can't contain a folder.";
  }
  return undefined;
}

async function projectId(host: Host): Promise<string> {
  const active = (await host.request("projects.active")) as { project?: { id?: string } } | null;
  const id = active?.project?.id;
  if (!id) throw new Error("No project is open.");
  return id;
}

function tell(host: Host, message: string): Promise<unknown> {
  return host.request("ui.notify", { level: "error", message });
}

const reason = (error: unknown) => (error instanceof Error ? error.message : String(error));

export async function trash(host: Host, { section, name }: FileRef): Promise<void> {
  const answer = (await host.request("ui.confirm", {
    title: "Move to Trash",
    message: `Move “${name}” to the Trash?`,
    confirmLabel: "Move to Trash",
    destructive: true,
  })) as { confirmed?: boolean } | null;
  if (answer?.confirmed !== true) return;
  try {
    const uri = fileUri(await projectId(host), section, name);
    await host.request("fs.delete", { uri });
  } catch (error) {
    await tell(host, `Couldn't move “${name}” to the Trash: ${reason(error)}`);
  }
}

export async function rename(host: Host, { section, name }: FileRef): Promise<void> {
  const answer = (await host.request("ui.input", { prompt: "New name", value: name })) as {
    value?: string | null;
  } | null;
  const next = answer?.value;
  if (typeof next !== "string" || next === name) return;
  const problem = nameProblem(next);
  if (problem) {
    await tell(host, problem);
    return;
  }
  try {
    const project = await projectId(host);
    await host.request("fs.rename", {
      from: fileUri(project, section, name),
      to: fileUri(project, section, next),
      overwrite: false,
    });
  } catch (error) {
    await tell(host, `Couldn't rename “${name}”: ${reason(error)}`);
  }
}
