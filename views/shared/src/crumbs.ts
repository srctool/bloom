// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Bloom contributors

/** Where a file is, as the steps of Finder's path bar. */

export interface Crumb {
  name: string;
  folder: boolean;
}

/** `section` is the folder below the project (`a/b`); `file` is left out with nothing selected. */
export function crumbs(root: string, section = "", file?: string): Crumb[] {
  const folders = [root, ...section.split("/")]
    .filter((name) => name !== "")
    .map((name) => ({ name, folder: true }));
  return file === undefined ? folders : [...folders, { name: file, folder: false }];
}
