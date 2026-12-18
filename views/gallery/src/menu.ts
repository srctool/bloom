// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Bloom contributors

/** The context menu (FR-12): a small list at the pointer, usable with the keys. */
import { css, html, LitElement } from "lit";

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
      border: 1px solid var(--camo-color-outline-variant, ButtonBorder);
      border-radius: 6px;
      background: var(--camo-color-surface-container-high, Canvas);
      color: var(--camo-color-on-surface, CanvasText);
      box-shadow: 0 4px 16px color-mix(in srgb, var(--camo-color-scrim, CanvasText) 25%, transparent);
      font-family: var(--camo-type-body-medium-family, system-ui, sans-serif);
      font-size: var(--camo-type-body-medium-size, 13px);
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
      background: var(--camo-color-primary, Highlight);
      color: var(--camo-color-on-primary, HighlightText);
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
