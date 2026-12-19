// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Bloom contributors

//! `bloom.media`: full images and videos are loaded from the host's streaming URL, not sent
//! through RPC (BL-2).
//!
//! Croft doesn't serve `fs.streamUrl` yet. Until it does, an image travels as a `data:` URL,
//! scaled down if it's large, and video and audio can't be played.

use std::path::{Path, PathBuf};

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use bloom_core::index::Item;
use bloom_core::thumbs;
use bloom_core::walk::MediaKind;
use croft_protocol::{ErrorCode, RpcError};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use srctool_sprout::Context;

use crate::gallery::error;

/// Largest file sent as it is. As base64 it's a third larger, and a message has 16 MiB at most.
const MAX_AS_IS: u64 = 3 * 1024 * 1024;
/// The longer side of a scaled-down image: enough for a large window.
const PREVIEW_EDGE: u32 = 2560;

/// STOPGAP, remove when Croft v0.3.1 is out: Croft's stream answers a GET without a `Range`
/// header with only this many bytes, so a picture over it would be cut off (srctool/croft#185).
/// Larger images are sent as a scaled-down preview instead of the stream address.
pub const CROFT_STREAM_CHUNK: u64 = 8 * 1024 * 1024;

/// Whether the host's stream would cut this item off (see [`CROFT_STREAM_CHUNK`]). Only images:
/// a video is read with ranges by the player.
pub fn cut_by_stream(item: &Item) -> bool {
    item.kind == MediaKind::Image && item.size > CROFT_STREAM_CHUNK
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MediaParams {
    pub id: String,
}

#[derive(Serialize)]
pub struct MediaResult {
    url: String,
}

pub async fn active_project(ctx: &Context) -> Result<String, RpcError> {
    let active: Value = ctx.client.call("projects.active", &json!({})).await?;
    let project = active["project"]["id"]
        .as_str()
        .ok_or_else(|| error(ErrorCode::NotAvailable, "No project is open."))?;
    Ok(project.to_owned())
}

/// Asks the host for the URL of the file at `path` below the active project; `None` if the host
/// has no streaming URLs.
pub async fn url(ctx: &Context, path: &str) -> Result<Option<MediaResult>, RpcError> {
    let project = active_project(ctx).await?;
    // The sidecar runs on the project's device, which an address calls `local`.
    let uri = format!("croft://local/{project}/{path}");
    let answer: Value = match ctx
        .client
        .call("fs.streamUrl", &json!({ "uri": uri }))
        .await
    {
        Ok(answer) => answer,
        Err(refused) if refused.code == ErrorCode::MethodNotFound => return Ok(None),
        Err(refused) => return Err(refused),
    };
    let url = answer["url"]
        .as_str()
        .ok_or_else(|| error(ErrorCode::InternalError, "The host gave no URL."))?;
    Ok(Some(MediaResult {
        url: url.to_owned(),
    }))
}

/// The file itself as a `data:` URL, for a host without streaming.
pub async fn inline(item: Item) -> Result<MediaResult, RpcError> {
    if item.kind != MediaKind::Image {
        return Err(error(
            ErrorCode::NotAvailable,
            "Playing video and audio needs Croft streaming, which isn't built yet.",
        ));
    }
    // Reading and scaling may be slow: not on the thread that answers requests.
    let path: PathBuf = item.path;
    let url = tokio::task::spawn_blocking(move || data_url(&path))
        .await
        .map_err(|failed| error(ErrorCode::InternalError, failed.to_string()))??;
    Ok(MediaResult { url })
}

fn data_url(path: &Path) -> Result<String, RpcError> {
    let gone = |_| error(ErrorCode::NotFound, "The file can't be read.");
    let size = std::fs::metadata(path).map_err(gone)?.len();
    let (mime, bytes) = match webview_mime(path) {
        Some(mime) if size <= MAX_AS_IS => (mime, std::fs::read(path).map_err(gone)?),
        _ => {
            let preview = thumbs::scaled(path, PREVIEW_EDGE).map_err(|failed| {
                error(
                    ErrorCode::NotAvailable,
                    format!("Bloom can't show this image yet: {failed}."),
                )
            })?;
            ("image/webp", preview)
        }
    };
    Ok(format!("data:{mime};base64,{}", STANDARD.encode(bytes)))
}

/// The type of a file the webview shows by itself.
fn webview_mime(path: &Path) -> Option<&'static str> {
    let extension = path.extension()?.to_str()?.to_ascii_lowercase();
    Some(match extension.as_str() {
        "jpg" | "jpeg" => "image/jpeg",
        "png" => "image/png",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "bmp" => "image/bmp",
        "avif" => "image/avif",
        "svg" => "image/svg+xml",
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(kind: MediaKind, size: u64) -> Item {
        Item {
            id: bloom_core::index::ItemId::from("x".to_owned()),
            section: String::new(),
            name: "a".to_owned(),
            kind,
            size,
            modified: None,
            path: PathBuf::from("a"),
        }
    }

    #[test]
    fn stopgap_only_images_over_the_chunk_skip_the_stream() {
        let chunk = CROFT_STREAM_CHUNK;
        assert!(!cut_by_stream(&item(MediaKind::Image, chunk)));
        assert!(cut_by_stream(&item(MediaKind::Image, chunk + 1)));
        assert!(!cut_by_stream(&item(MediaKind::Video, chunk * 50)));
    }
}
