// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Bloom contributors

//! `bloom.media`: full images and videos are loaded from the host's streaming URL, not sent
//! through RPC (BL-2).

use croft_protocol::{ErrorCode, RpcError};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use srctool_sprout::Context;

use crate::gallery::error;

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

/// Asks the host for the URL of the file at `path` below the active project.
pub async fn url(ctx: &Context, path: &str) -> Result<MediaResult, RpcError> {
    let project = active_project(ctx).await?;
    // The sidecar runs on the project's device, which an address calls `local`.
    let uri = format!("croft://local/{project}/{path}");
    let answer: Value = ctx
        .client
        .call("fs.streamUrl", &json!({ "uri": uri }))
        .await?;
    let url = answer["url"]
        .as_str()
        .ok_or_else(|| error(ErrorCode::InternalError, "The host gave no URL."))?;
    Ok(MediaResult {
        url: url.to_owned(),
    })
}
