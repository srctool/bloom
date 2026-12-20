// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Bloom contributors

/**
 * Croft's theme in a view (ADR-37, ADR-38): the host sends its `--camo-*` custom properties in
 * `initialize` and again in `theme.changed`, and the view puts them on its own root. Styles read
 * them with a system colour as the fallback, so no colour is Bloom's own.
 */
import { type EventHost, subscribe } from "./events.js";

export interface RootStyle {
  colorScheme: string;
  setProperty(name: string, value: string): void;
}

/** Whether a surface colour (`#rgb`, `#rrggbb` or `rgb()`) is a light or a dark one. */
export function schemeOf(color: string): "light" | "dark" | undefined {
  const hex = /^#([0-9a-f]{3}|[0-9a-f]{6})$/i.exec(color)?.[1];
  const channels = hex
    ? [0, 1, 2].map((at) => {
        const size = hex.length / 3;
        return Number.parseInt(hex.slice(at * size, (at + 1) * size).repeat(3 - size), 16);
      })
    : /^rgba?\(/.test(color)
      ? (color.match(/[\d.]+/g) ?? []).slice(0, 3).map(Number)
      : [];
  const [red, green, blue] = channels;
  if (red === undefined || green === undefined || blue === undefined) return undefined;
  return 0.299 * red + 0.587 * green + 0.114 * blue > 128 ? "light" : "dark";
}

export function applyTheme(style: RootStyle, tokens: unknown): void {
  for (const [name, value] of Object.entries((tokens ?? {}) as Record<string, unknown>)) {
    if (name.startsWith("--camo-") && typeof value === "string") style.setProperty(name, value);
  }
  const surface = (tokens as Record<string, string> | undefined)?.["--camo-color-surface"];
  const scheme = surface && schemeOf(surface);
  if (scheme) style.colorScheme = scheme;
}

/** `first` is what `initialize` said. */
export async function followTheme(
  host: EventHost,
  style: RootStyle,
  first: unknown,
): Promise<void> {
  applyTheme(style, first);
  await subscribe(host, "theme.changed", (payload) => {
    applyTheme(style, (payload as { tokens?: unknown } | null)?.tokens);
  });
}
