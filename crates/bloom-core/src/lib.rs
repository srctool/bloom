// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Bloom contributors

//! Bloom's domain logic as a plain library: no I/O framework and no protocol, so it can be
//! tested, benchmarked and reused without the sidecar.
//! Design: `docs/design/02 - Architecture.md`.

pub mod audio;
pub mod cache;
pub mod decode;
pub mod ffmpeg;
pub mod index;
pub mod info;
pub mod play;
pub mod sha256;
pub mod sort;
pub mod thumbs;
pub mod video;
pub mod walk;

/// The plugin API version range this sprout is built against (`api` in `sprout.toml`).
pub const API: &str = "^0.7";

#[cfg(test)]
mod tests {
    #[test]
    fn api_matches_the_manifest() {
        let manifest = include_str!("../../../sprout.toml");
        assert!(manifest.contains(&format!("api = \"{}\"", super::API)));
    }
}
