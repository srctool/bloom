// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Bloom contributors

//! Bloom's sidecar: answers JSON-RPC from Croft over stdio through the `srctool-sprout` SDK and
//! calls `bloom-core`. Methods: `docs/design/03 - Protocol.md`; payloads:
//! `protocol/schema/bloom.json`.
//!
//! Plugin API v0 doesn't define how a view calls its own sidecar. Until it does, each method is a
//! command declared in `sprout.toml`, which the host passes on as `commands.execute`.

mod gallery;

use std::path::PathBuf;
use std::sync::Arc;

use croft_protocol::generated::CommandsExecuteParams;
use croft_protocol::{ErrorCode, RpcError};
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::Value;
use srctool_sprout::{Context, Sprout};

use gallery::Gallery;

/// The methods the sidecar serves, each declared under `[[contributes.commands]]`.
pub const COMMANDS: &[&str] = &["bloom.open", "bloom.items", "bloom.position"];

/// What the sidecar is started with.
#[derive(Debug, Default, Clone)]
pub struct Config {
    /// The project's folder on disk. Plugin API v0 can't tell a sidecar this, so in development
    /// it comes from `BLOOM_DEV_PROJECT`.
    pub project: Option<PathBuf>,
}

/// The sidecar with every method Bloom serves. A function, not `main`, so tests can serve it
/// over an in-memory pipe.
pub fn sprout(config: Config) -> Sprout {
    let gallery = Arc::new(Gallery::new(config));
    Sprout::new().method("commands.execute", move |ctx, params| {
        execute(gallery.clone(), ctx, params)
    })
}

async fn execute(
    gallery: Arc<Gallery>,
    ctx: Context,
    params: CommandsExecuteParams,
) -> Result<Value, RpcError> {
    let args = params.args.map_or(Value::Null, |args| args.0);
    match params.id.as_str() {
        "bloom.open" => reply(gallery.open(ctx, read(args)?)?),
        "bloom.items" => reply(gallery.items(read(args)?)?),
        "bloom.position" => reply(gallery.position(read(args)?)?),
        other => Err(RpcError::with_message(
            ErrorCode::MethodNotFound,
            format!("Bloom doesn't serve {other}."),
        )),
    }
}

fn read<T: DeserializeOwned>(args: Value) -> Result<T, RpcError> {
    serde_json::from_value(args)
        .map_err(|error| RpcError::with_message(ErrorCode::InvalidParams, error.to_string()))
}

fn reply(result: impl Serialize) -> Result<Value, RpcError> {
    serde_json::to_value(result)
        .map_err(|error| RpcError::with_message(ErrorCode::InternalError, error.to_string()))
}
