// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Bloom contributors

/** Writing text to the clipboard, which the manifest asks for (`clipboard = ["write"]`). */
export async function writeClipboard(text: string): Promise<void> {
  try {
    await navigator.clipboard.writeText(text);
    return;
  } catch {
    // A sandboxed frame may be refused this call and still allow the older command below.
  }
  let focused = document.activeElement;
  while (focused?.shadowRoot?.activeElement) focused = focused.shadowRoot.activeElement;
  const area = document.createElement("textarea");
  area.value = text;
  document.body.append(area);
  area.select();
  const copied = document.execCommand("copy");
  area.remove();
  (focused as HTMLElement | null)?.focus();
  if (!copied) throw new Error("the clipboard isn't available here.");
}
