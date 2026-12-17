// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Bloom contributors

/** The context menu (FR-12): a small list at the pointer, usable with the keys. */
import type { Item } from "@srctool/bloom-protocol";
import type { ViewClient } from "@srctool/sprout";
import { css, html, LitElement } from "lit";

import { writeClipboard } from "./clipboard.js";
import { copyPath, rename, trash } from "./files.js";

export interface MenuEntry {
  id: string;
  label: string;
}

export class BloomMenu extends LitElement {
  static override properties = {
    entries: { attribute: false },
  };

  static override styles = css`
    :host {
      position: fixed;
      z-index: 2;
      display: flex;
      flex-direction: column;
      min-width: 160px;
      padding: 4px;
      border: 1px solid color-mix(in srgb, CanvasText 20%, transparent);
      border-radius: 6px;
      background: Canvas;
      color: CanvasText;
      box-shadow: 0 4px 16px rgb(0 0 0 / 25%);
      font: 13px system-ui, sans-serif;
    }
    :host([hidden]) {
      display: none;
    }
    button {
      padding: 6px 12px;
      border: 0;
      border-radius: 4px;
      background: none;
      color: inherit;
      font: inherit;
      text-align: left;
    }
    button:hover,
    button:focus-visible {
      background: Highlight;
      color: HighlightText;
      outline: none;
    }
  `;

  declare entries: MenuEntry[];
  /** Where the keys go back to when the menu closes. */
  #before: HTMLElement | undefined;

  constructor() {
    super();
    this.entries = [];
    this.addEventListener("keydown", (event) => this.#keydown(event));
    this.addEventListener("focusout", (event) => {
      const next = event.relatedTarget as Node | null;
      if (!next || !this.shadowRoot?.contains(next)) this.close(false);
    });
  }

  override connectedCallback() {
    super.connectedCallback();
    this.setAttribute("role", "menu");
  }

  /** Shows the menu at the point, kept inside the window. */
  async open(x: number, y: number, entries: MenuEntry[]) {
    // The focus is inside the grid's or the carousel's shadow tree; focusing their host would
    // not give the keys back.
    let focused = document.activeElement;
    while (focused?.shadowRoot?.activeElement) focused = focused.shadowRoot.activeElement;
    this.#before = (focused as HTMLElement | null) ?? undefined;
    this.entries = entries;
    this.hidden = false;
    await this.updateComplete;
    const { width, height } = this.getBoundingClientRect();
    this.style.left = `${Math.max(0, Math.min(x, innerWidth - width))}px`;
    this.style.top = `${Math.max(0, Math.min(y, innerHeight - height))}px`;
    this.renderRoot.querySelector("button")?.focus();
  }

  close(restore = true) {
    if (this.hidden) return;
    this.hidden = true;
    if (restore) this.#before?.focus();
  }

  #choose(id: string) {
    this.close();
    this.dispatchEvent(new CustomEvent("bloom-choose", { detail: id }));
  }

  #keydown(event: KeyboardEvent) {
    // Nothing typed here is meant for the grid or the carousel underneath.
    event.stopPropagation();
    const buttons = [...this.renderRoot.querySelectorAll("button")];
    const at = buttons.indexOf(this.shadowRoot?.activeElement as HTMLButtonElement);
    const to = (index: number) => buttons[(index + buttons.length) % buttons.length]?.focus();
    if (event.key === "ArrowDown") to(at + 1);
    else if (event.key === "ArrowUp") to(at - 1);
    else if (event.key === "Escape") this.close();
    else return;
    event.preventDefault();
  }

  override render() {
    return html`${this.entries.map(
      (entry) =>
        html`<button role="menuitem" @click=${() => this.#choose(entry.id)}>${entry.label}</button>`,
    )}`;
  }
}

customElements.define("bloom-menu", BloomMenu);

declare global {
  interface HTMLElementTagNameMap {
    "bloom-menu": BloomMenu;
  }
}

/** The actions on a file, from the menu or the keys, in the grid and in the carousel (FR-12). */
export function itemMenu(host: ViewClient, menu: BloomMenu) {
  const report = (error: unknown) => console.error(error);
  let target: Item | undefined;
  const toTrash = (item: Item | undefined) => {
    if (item) trash(host, item).catch(report);
  };
  menu.addEventListener("bloom-choose", (event) => {
    if (!target) return;
    const chosen = (event as CustomEvent<string>).detail;
    if (chosen === "copy") copyPath(host, target, writeClipboard).catch(report);
    else if (chosen === "rename") rename(host, target).catch(report);
    else if (chosen === "trash") toTrash(target);
  });
  return {
    trash: toTrash,
    // Reveal and Open With wait for host methods.
    offer(item: Item | undefined, x: number, y: number) {
      if (!item) return;
      target = item;
      const entries = [
        { id: "copy", label: "Copy Path" },
        { id: "rename", label: "Rename…" },
        { id: "trash", label: "Move to Trash…" },
      ];
      menu.open(x, y, entries).catch(report);
    },
  };
}
