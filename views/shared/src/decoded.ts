// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Bloom contributors

/**
 * Pictures a webview can't show (FR-20): they are asked from `bloom.image`, which decodes them,
 * not from `bloom.media`, which would hand over a file an `<img>` can't draw.
 */

/** Formats Bloom's own decoders read: HEIC, RAW, TIFF, PSD, JPEG XL, EXR, HDR, TGA. */
const DECODED = new Set([
  "heic",
  "heif",
  "hif",
  "tif",
  "tiff",
  "psd",
  "psb",
  "jxl",
  "exr",
  "hdr",
  "tga",
  ...[
    "cr2",
    "cr3",
    "crw",
    "nef",
    "nrw",
    "arw",
    "srf",
    "sr2",
    "raf",
    "orf",
    "rw2",
    "dng",
    "pef",
    "srw",
    "x3f",
    "3fr",
    "erf",
    "kdc",
    "mrw",
    "iiq",
  ],
]);

function extension(name: string): string {
  const dot = name.lastIndexOf(".");
  return dot < 0 ? "" : name.slice(dot + 1).toLowerCase();
}

/** Whether a file of this name needs Bloom to decode it for the viewer. */
export function needsDecoder(name: string): boolean {
  return DECODED.has(extension(name));
}

/** Whether the file may have several pages (a TIFF). */
export function mayHavePages(name: string): boolean {
  return ["tif", "tiff"].includes(extension(name));
}
