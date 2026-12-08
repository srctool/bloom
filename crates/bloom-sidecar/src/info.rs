// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Bloom contributors

//! `bloom.info`: what the info panel shows (FR-10). A field that isn't known is left out.

use bloom_core::index::Item;
use bloom_core::info;
use croft_protocol::{ErrorCode, RpcError};
use serde::{Deserialize, Serialize};

use crate::gallery::{error, millis};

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
    #[serde(skip_serializing_if = "Option::is_none")]
    codec: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    created: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    modified: Option<u64>,
}

pub async fn read(item: Item) -> Result<InfoResult, RpcError> {
    // Reading the file may be slow (a network drive): not on the thread that answers requests.
    let (path, kind) = (item.path, item.kind);
    let file = tokio::task::spawn_blocking(move || info::read(&path, kind))
        .await
        .map_err(|failed| error(ErrorCode::InternalError, failed.to_string()))?
        .map_err(|_| error(ErrorCode::NotFound, "The file can't be read."))?;
    Ok(InfoResult {
        name: item.name,
        folder: item.section,
        size: file.size,
        width: file.dimensions.map(|(width, _)| width),
        height: file.dimensions.map(|(_, height)| height),
        codec: file.format,
        created: file.created.and_then(millis),
        modified: file.modified.and_then(millis),
    })
}
