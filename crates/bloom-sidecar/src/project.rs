// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Bloom contributors

//! Where the active project is on disk, asked of the host: the sidecar walks and decodes files
//! where they are (ADR-64), so it needs a path and not only an address.

use std::path::PathBuf;

use croft_protocol::{ErrorCode, RpcError};
use serde_json::{Value, json};
use srctool_sprout::Context;

use crate::gallery::error;
use crate::media::active_project;

pub async fn folder(ctx: &Context) -> Result<PathBuf, RpcError> {
    locate(ctx).await.map_err(|refused| {
        eprintln!("bloom-sidecar: no project folder: {refused:?}");
        error(
            ErrorCode::NotAvailable,
            "Croft didn't say where the project's folder is.",
        )
    })
}

async fn locate(ctx: &Context) -> Result<PathBuf, RpcError> {
    let project = active_project(ctx).await?;
    let asked = json!({ "projectId": project });
    let answer: Value = ctx.client.call("projects.roots", &asked).await?;
    // Bloom shows one folder; a project's first root is that folder.
    let root = answer["roots"][0]
        .as_str()
        .ok_or_else(|| error(ErrorCode::NotFound, "The project has no folder."))?;
    let answer: Value = ctx
        .client
        .call("fs.localPath", &json!({ "uri": root }))
        .await?;
    answer["path"]
        .as_str()
        .map(PathBuf::from)
        .ok_or_else(|| error(ErrorCode::InternalError, "The host gave no path."))
}
