// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Bloom contributors

//! Bloom's sidecar: answers JSON-RPC from Croft over stdio through the `srctool-sprout` SDK and
//! calls `bloom-core`. Methods: `docs/design/03 - Protocol.md`.
//!
//! Until M1-1 adds `bloom.open` and the rest, it only answers the plugin API's handshake and
//! shutdown, so CI notices as soon as a Croft change breaks the sidecar.

use srctool_sprout::Sprout;

/// The sidecar with every method Bloom serves. A function, not `main`, so tests can serve it
/// over an in-memory pipe.
pub fn sprout() -> Sprout {
    Sprout::new()
}
