// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Bloom contributors

//! `bloom.info`: what the info panel shows (FR-10). A field that isn't known is left out.

use bloom_core::index::Item;
use bloom_core::info;
use bloom_core::walk::MediaKind;
use croft_protocol::{ErrorCode, RpcError};
use serde::{Deserialize, Serialize};

use srctool_sprout::Context;

use crate::gallery::{error, millis};
use crate::process::Processes;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct InfoParams {
    pub id: String,
}

#[derive(Serialize)]
pub struct InfoResult {
    name: String,
    folder: String,
    size: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    width: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    height: Option<u32>,
    #[serde(rename = "durationMs", skip_serializing_if = "Option::is_none")]
    duration_ms: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    codec: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    created: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    modified: Option<u64>,
}

pub async fn read(
    ctx: &Context,
    processes: &Processes,
    item: Item,
) -> Result<InfoResult, RpcError> {
    // Reading the file may be slow (a network drive): not on the thread that answers requests.
    let (path, kind) = (item.path.clone(), item.kind);
    let file = tokio::task::spawn_blocking(move || info::read(&path, kind))
        .await
        .map_err(|failed| error(ErrorCode::InternalError, failed.to_string()))?
        .map_err(|_| error(ErrorCode::NotFound, "The file can't be read."))?;
    // A video's or sound's length, size and codec are what FFmpeg's probe says: the one probe the
    // player uses. Without FFmpeg, or for a file it can't read, they are left out.
    let probed = if kind == MediaKind::Image {
        None
    } else {
        crate::play::probe(processes, ctx, &item.path)
            .await
            .ok()
            .flatten()
    };
    let main = probed.as_ref().and_then(|probe| probe.main_video());
    let sound = probed.as_ref().and_then(|probe| probe.main_audio());
    let (dimensions, codec) = match (kind, main, sound) {
        (MediaKind::Video, Some(video), _) => {
            (video.width.zip(video.height), Some(video.codec.clone()))
        }
        (_, _, Some(audio)) => (None, Some(audio.codec.clone())),
        _ => (None, None),
    };
    Ok(InfoResult {
        name: item.name,
        folder: item.section,
        size: file.size,
        width: file.dimensions.or(dimensions).map(|(width, _)| width),
        height: file.dimensions.or(dimensions).map(|(_, height)| height),
        duration_ms: probed.as_ref().and_then(|probe| probe.duration_ms),
        codec: file.format.map(str::to_owned).or(codec),
        created: file.created.and_then(millis),
        modified: file.modified.and_then(millis),
    })
}
