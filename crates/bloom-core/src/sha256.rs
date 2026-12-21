// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Bloom contributors

//! SHA-256 of a download, as the pinned list writes it (FR-17): 64 lowercase hex digits. A thin
//! layer over `sha2`, which the cache keys already use.

use sha2::Digest;

/// A hash being fed bytes in pieces.
#[derive(Default)]
pub struct Sha256(sha2::Sha256);

impl Sha256 {
    pub fn update(&mut self, bytes: &[u8]) {
        self.0.update(bytes);
    }

    pub fn finish_hex(self) -> String {
        self.0
            .finalize()
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect()
    }
}

/// The hash of `bytes` in one go.
pub fn hex(bytes: &[u8]) -> String {
    let mut hash = Sha256::default();
    hash.update(bytes);
    hash.finish_hex()
}
