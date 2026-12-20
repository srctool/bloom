// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Bloom contributors

/**
 * The side drawers the grid view and the carousel view share: the folder tree (FR-6) and the info
 * panel (FR-10), docked beside the main view or peeking over it (#69 A7).
 */
import { clampWidth, NARROW_PX, TREE_WIDTH, TreeDock } from "@srctool/bloom-shared";

/** What a drawer needs from the view it sits in. */
export interface Surroundings {
  /** The box holding the drawers and the main view. */
  frame: HTMLElement;
  /** The toolbar showing now, which a peeking drawer lines up under. */
  bar: () => HTMLElement;
}

/** The look of the frame, the drawers and their dividers; one `<style>` for each view. */
export function chromeStyle(): HTMLStyleElement {
  const style = document.createElement("style");
  style.textContent = `
  .frame { position: relative; display: flex; height: 100vh; overflow: hidden; }
  .main { position: relative; flex: 1; min-width: 0; }
  .side { flex: none; width: var(--width); min-width: 0; background: var(--camo-color-surface-container-low, Canvas); }
  .side[hidden], .divider[hidden] { display: none; }
  .side.peek { position: absolute; z-index: 3; top: var(--peek-top, 38px); bottom: 8px;
    border: 1px solid var(--camo-color-outline-variant, ButtonBorder); border-top: 0;
    box-shadow: 0 6px 24px rgb(0 0 0 / 0.28); overflow: hidden; }
  .side.left.peek { left: var(--peek-x, 0px); border-radius: 0 0 10px 10px; }
  .side.right.peek { right: var(--peek-x, 0px); border-radius: 0 0 10px 10px; }
  .side.right { border-left: 1px solid var(--camo-color-outline-variant, ButtonBorder); }
  .side.right.peek { border-left: 1px solid var(--camo-color-outline-variant, ButtonBorder); }
  .divider { flex: none; width: 5px; z-index: 2; touch-action: none; cursor: col-resize; }
  .divider.left { margin: 0 -2px 0 -2px; }
  .divider.right { margin: 0 -2px 0 -2px; }
  .divider:hover, .divider.dragging, .divider:focus-visible { background: var(--camo-color-primary, Highlight); opacity: 0.5; outline: none; }
`;
  return style;
}

export interface Drawer {
  side: HTMLElement;
  divider: HTMLElement;
  dock: TreeDock;
  width: number;
  setWidth(width: number): void;
  /** Follows the window's width: below `NARROW_PX` the drawer only peeks. */
  watchNarrow(): void;
}

/** A drawer beside the main view: the same rules for the tree and for the info panel (#69 A7). */
export function drawer(
  env: Surroundings,
  edge: "left" | "right",
  label: string,
  content: HTMLElement,
  toggle: "tree" | "info",
  start: number,
  changed: () => void,
): Drawer {
  const side = document.createElement("aside");
  side.className = `side ${edge}`;
  side.hidden = true;
  side.append(content);
  const divider = document.createElement("div");
  divider.className = `divider ${edge}`;
  divider.hidden = true;
  divider.tabIndex = 0;
  divider.setAttribute("role", "separator");
  divider.setAttribute("aria-orientation", "vertical");
  divider.setAttribute("aria-label", `${label} width`);
  divider.setAttribute("aria-valuemin", String(TREE_WIDTH.min));
  divider.setAttribute("aria-valuemax", String(TREE_WIDTH.max));
  const self: Drawer = {
    side,
    divider,
    width: start,
    setWidth(width) {
      self.width = clampWidth(width);
      side.style.setProperty("--width", `${self.width}px`);
      divider.setAttribute("aria-valuenow", String(self.width));
    },
    watchNarrow() {
      // The window's own width stands in for the host's side panel, which a view can't measure yet.
      const narrow = matchMedia(`(max-width: ${NARROW_PX - 1}px)`);
      self.dock.setNarrow(narrow.matches);
      narrow.addEventListener("change", () => self.dock.setNarrow(narrow.matches));
    },
    dock: new TreeDock(
      { set: (run, ms) => setTimeout(run, ms), clear: (handle) => clearTimeout(handle as number) },
      () => {
        side.hidden = !self.dock.visible;
        side.classList.toggle("peek", !self.dock.takesSpace);
        divider.hidden = !self.dock.takesSpace;
        if (self.dock.peeking) {
          // Flush under the toolbar and lined up with its toggle, which turns into a tab, so the
          // two read as one piece (#69 A8).
          const box = env.frame.getBoundingClientRect();
          const header = env.bar().shadowRoot?.querySelector(".bar")?.getBoundingClientRect();
          const button = env
            .bar()
            .shadowRoot?.querySelector(`[data-toggle="${toggle}"]`)
            ?.getBoundingClientRect();
          if (header)
            side.style.setProperty("--peek-top", `${Math.round(header.bottom - box.top)}px`);
          if (button) {
            const x = edge === "left" ? button.left - box.left : box.right - button.right;
            side.style.setProperty("--peek-x", `${Math.max(0, Math.round(x))}px`);
          }
        }
        changed();
      },
    ),
  };
  self.setWidth(start);
  side.addEventListener("pointerenter", () => self.dock.enter());
  side.addEventListener("pointerleave", () => self.dock.leave());
  side.addEventListener("focusin", () => self.dock.enter());
  side.addEventListener("focusout", () => self.dock.leave());
  divider.addEventListener("pointerdown", (event) => {
    divider.setPointerCapture(event.pointerId);
    divider.classList.add("dragging");
  });
  divider.addEventListener("pointermove", (event) => {
    if (!divider.hasPointerCapture(event.pointerId)) return;
    const box = env.frame.getBoundingClientRect();
    self.setWidth(edge === "left" ? event.clientX - box.left : box.right - event.clientX);
  });
  for (const done of ["pointerup", "pointercancel"]) {
    divider.addEventListener(done, () => divider.classList.remove("dragging"));
  }
  divider.addEventListener("keydown", (event) => {
    if (event.key !== "ArrowLeft" && event.key !== "ArrowRight") return;
    event.preventDefault();
    // Arrows move the edge the way they point; a right drawer grows as its edge goes left.
    const sign = (event.key === "ArrowRight" ? 1 : -1) * (edge === "left" ? 1 : -1);
    self.setWidth(self.width + sign * TREE_WIDTH.step);
  });
  return self;
}
