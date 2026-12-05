// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Bloom contributors

//! Bloom's sidecar: decodes JSON-RPC requests from Croft over stdio, calls `bloom-core`, and
//! encodes results and events. Methods: `docs/design/03 - Protocol.md`.
//! Wired to the `srctool-sprout` SDK once Croft publishes plugin API v0 (Croft L0-7).

fn main() {
    eprintln!(
        "bloom-sidecar: not implemented yet (plugin API {})",
        bloom_core::API
    );
}
