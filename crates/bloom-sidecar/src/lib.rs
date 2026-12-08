// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Bloom contributors

//! Bloom's sidecar: answers JSON-RPC from Croft over stdio through the `srctool-sprout` SDK and
//! calls `bloom-core`. Methods: `docs/design/03 - Protocol.md`; payloads:
//! `protocol/schema/bloom.json`.
//!
//! Plugin API v0 doesn't define how a view calls its own sidecar. Until it does, each method is a
//! command declared in `sprout.toml`, which the host passes on as `commands.execute`.

mod gallery;
mod info;
mod media;
mod thumbs;
mod watch;

use std::path::PathBuf;
use std::sync::Arc;

use croft_protocol::generated::CommandsExecuteParams;
use croft_protocol::{ErrorCode, RpcError};
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::Value;
use srctool_sprout::{Context, Sprout};

use bloom_core::index::ItemId;
use gallery::Gallery;
use info::InfoParams;
use media::MediaParams;
use thumbs::{CancelParams, Thumbs, ThumbsParams};

/// The methods the sidecar serves, each declared under `[[contributes.commands]]`.
pub const COMMANDS: &[&str] = &[
    "bloom.open",
    "bloom.items",
    "bloom.position",
    "bloom.thumbs",
    "bloom.thumbs.cancel",
    "bloom.media",
    "bloom.info",
];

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
    let state = Arc::new(State {
        gallery: Gallery::new(config),
        thumbs: Thumbs::default(),
    });
    let (changed, rescan) = (state.clone(), state.clone());
    Sprout::new()
        .method("commands.execute", move |ctx, params| {
            execute(state.clone(), ctx, params)
        })
        .notification("fs.changed", move |_, params: Value| {
            let state = changed.clone();
            async move { state.gallery.changed(&params) }
        })
        // The host lost track: anything may be different.
        .notification("fs.rescan", move |_, _: Value| {
            let state = rescan.clone();
            async move { state.gallery.rescan() }
        })
}

struct State {
    gallery: Gallery,
    thumbs: Thumbs,
}

async fn execute(
    state: Arc<State>,
    ctx: Context,
    params: CommandsExecuteParams,
) -> Result<Value, RpcError> {
    let args = params.args.map_or(Value::Null, |args| args.0);
    match params.id.as_str() {
        "bloom.open" => reply(
            state
                .gallery
                .open(ctx, read(args)?, || state.thumbs.cancel_all())?,
        ),
        "bloom.items" => reply(state.gallery.items(read(args)?)?),
        "bloom.position" => reply(state.gallery.position(read(args)?)?),
        "bloom.thumbs" => {
            let params: ThumbsParams = read(args)?;
            let paths = |ids: &[_]| state.gallery.paths(&params.index_id, ids);
            reply(state.thumbs.request(&ctx, &params, paths).await?)
        }
        "bloom.thumbs.cancel" => {
            let params: CancelParams = read(args)?;
            state.thumbs.cancel(&params);
            reply(serde_json::Map::new())
        }
        "bloom.media" => {
            let params: MediaParams = read(args)?;
            let path = state.gallery.in_project(&ItemId::from(params.id))?;
            reply(media::url(&ctx, &path).await?)
        }
        "bloom.info" => {
            let params: InfoParams = read(args)?;
            let item = state.gallery.item(&ItemId::from(params.id))?;
            reply(info::read(item).await?)
        }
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
