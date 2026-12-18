// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Bloom contributors

/** The folders list as a tree (B2, FR-6), built from the grid's flat sections. */
import { folderName } from "./jump.js";

export interface FolderNode {
  name: string;
  path: string;
  /** Items in this folder and below it. */
  count: number;
  /** The grid section choosing it goes to: its own, or the first below it. */
  section: string;
  children: FolderNode[];
}

/** `sections` in the grid's order, which the tree keeps. */
export function folderTree(sections: readonly { path: string; count: number }[]): FolderNode[] {
  const roots: FolderNode[] = [];
  const known = new Map<string, FolderNode>();
  for (const { path, count } of sections) {
    // The project's own folder is a row of its own, not the parent of all the others.
    const names = path === "" ? [""] : path.split("/");
    let siblings = roots;
    let at = "";
    for (const [depth, name] of names.entries()) {
      at = depth === 0 ? name : `${at}/${name}`;
      let node = known.get(at);
      if (!node) {
        node = { name: folderName(name), path: at, count: 0, section: path, children: [] };
        known.set(at, node);
        siblings.push(node);
      }
      node.count += count;
      // A folder with files of its own is where choosing it goes.
      if (at === path) node.section = path;
      siblings = node.children;
    }
  }
  return roots;
}
