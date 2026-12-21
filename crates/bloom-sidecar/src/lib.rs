// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Bloom contributors

//! Bloom's sidecar: answers JSON-RPC from Croft over stdio through the `srctool-sprout` SDK and
//! calls `bloom-core`. Methods: `docs/design/03 - Protocol.md`; payloads:
//! `protocol/schema/bloom.json`.
//!
//! Views call each method by name, which the host passes on from `sidecar.call`. The methods are
//! also commands declared in `sprout.toml` (the system action runs `bloom.open`), which arrive as
//! `commands.execute`.

mod download;
mod ffmpeg;
mod gallery;
mod info;
mod media;
mod play;
mod process;
mod project;
mod remux;
mod thumbs;
mod transcode;

pub use thumbs::project_folder;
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
use bloom_core::walk::MediaKind;
use ffmpeg::Ffmpeg;
use gallery::Gallery;
use info::InfoParams;
use media::{ImageParams, MediaParams};
use play::{PlayParams, Player, SeekParams, StopParams, SubtitlesParams, TracksParams};
use process::Processes;
use thumbs::{CancelParams, Thumbs, ThumbsParams};

/// The methods the sidecar serves, each also declared under `[[contributes.commands]]`.
pub const COMMANDS: &[&str] = &[
    "bloom.open",
    "bloom.items",
    "bloom.position",
    "bloom.thumbs",
    "bloom.thumbs.cancel",
    "bloom.media",
    "bloom.image",
    "bloom.info",
    "bloom.play",
    "bloom.play.seek",
    "bloom.play.tracks",
    "bloom.subtitles",
    "bloom.play.stop",
    "bloom.ffmpeg.status",
    "bloom.ffmpeg.get",
    "bloom.ffmpeg.remove",
];

/// What the sidecar is started with.
#[derive(Debug, Default, Clone)]
pub struct Config {
    /// Fixes the project's folder instead of asking the host: for development, from
    /// `BLOOM_DEV_PROJECT`, and for tests.
    pub project: Option<PathBuf>,
}

/// The sidecar with every method Bloom serves. A function, not `main`, so tests can serve it
/// over an in-memory pipe.
pub fn sprout(config: Config) -> Sprout {
    sprout_with(config, None)
}

/// [`sprout`] with another list of builds for Get FFmpeg than `bloom_core::ffmpeg::PINS`: for
/// tests, which give it a build served by their fake host.
pub fn sprout_with(config: Config, pins: Option<&'static [bloom_core::ffmpeg::Pin]>) -> Sprout {
    let fixed = config.project.is_some();
    let state = Arc::new(State {
        fixed,
        gallery: Gallery::new(config),
        thumbs: Thumbs::default(),
        player: Player::default(),
        processes: Processes::default(),
        ffmpeg: Ffmpeg::new(pins),
    });
    let (changed, rescan) = (state.clone(), state.clone());
    let (output, exit, hidden) = (state.clone(), state.clone(), state.clone());
    let mut sprout = Sprout::new();
    for &method in COMMANDS {
        let state = state.clone();
        sprout = sprout.method(method, move |ctx, args: Value| {
            call(state.clone(), ctx, method, args)
        });
    }
    sprout
        .method("commands.execute", move |ctx, params| {
            execute(state.clone(), ctx, params)
        })
        .notification("fs.changed", move |_, params: Value| {
            let state = changed.clone();
            async move { state.gallery.changed(&params) }
        })
        // What a program the sidecar started prints and how it ends (`ffprobe`, FFmpeg).
        .notification("process.output", move |_, params: Value| {
            let state = output.clone();
            async move { state.processes.output(&params) }
        })
        .notification("process.exit", move |_, params: Value| {
            let state = exit.clone();
            async move { state.processes.exit(&params) }
        })
        // The window is hidden: nothing is watching a play, so no FFmpeg keeps running for it.
        .notification("lifecycle.hidden", move |ctx, _: Value| {
            let state = hidden.clone();
            async move { state.player.stop_all(&ctx, &state.processes).await }
        })
        // The host lost track: anything may be different.
        .notification("fs.rescan", move |_, _: Value| {
            let state = rescan.clone();
            async move { state.gallery.rescan() }
        })
}

struct State {
    fixed: bool,
    gallery: Gallery,
    thumbs: Thumbs,
    player: Player,
    processes: Processes,
    ffmpeg: Arc<Ffmpeg>,
}

async fn execute(
    state: Arc<State>,
    ctx: Context,
    params: CommandsExecuteParams,
) -> Result<Value, RpcError> {
    let args = params.args.map_or(Value::Null, |args| args.0);
    call(state, ctx, &params.id, args).await
}

async fn call(
    state: Arc<State>,
    ctx: Context,
    method: &str,
    args: Value,
) -> Result<Value, RpcError> {
    match method {
        "bloom.open" => {
            let params = read(args)?;
            // Asked on every open: the window may show another project by now.
            if !state.fixed {
                state.gallery.set_project(project::folder(&ctx).await?);
            }
            reply(
                state
                    .gallery
                    .open(ctx, params, || state.thumbs.cancel_all())?,
            )
        }
        "bloom.items" => reply(state.gallery.items(read(args)?)?),
        "bloom.position" => reply(state.gallery.position(read(args)?)?),
        "bloom.thumbs" => {
            let params: ThumbsParams = read(args)?;
            let paths = |ids: &[_]| state.gallery.paths(&params.index_id, ids);
            reply(
                state
                    .thumbs
                    .request(&ctx, &state.processes, &params, paths)
                    .await?,
            )
        }
        "bloom.thumbs.cancel" => {
            let params: CancelParams = read(args)?;
            state.thumbs.cancel(&params);
            reply(serde_json::Map::new())
        }
        "bloom.media" => {
            let params: MediaParams = read(args)?;
            let id = ItemId::from(params.id);
            let path = state.gallery.in_project(&id)?;
            let item = state.gallery.item(&id)?;
            // Croft's stream refuses a picture this big without a `Range` header (413).
            if media::too_big_for_stream(&item) {
                return reply(media::inline(item).await?);
            }
            match media::url(&ctx, &path).await? {
                Some(streamed) => reply(streamed),
                None => reply(media::inline(item).await?),
            }
        }
        "bloom.image" => {
            let params: ImageParams = read(args)?;
            let item = state.gallery.item(&ItemId::from(params.id.clone()))?;
            reply(media::image(item, params).await?)
        }
        "bloom.info" => {
            let params: InfoParams = read(args)?;
            let item = state.gallery.item(&ItemId::from(params.id))?;
            reply(info::read(&ctx, &state.processes, item).await?)
        }
        "bloom.play" => {
            let params: PlayParams = read(args)?;
            let id = ItemId::from(params.id.clone());
            let item = state.gallery.item(&id)?;
            if item.kind == MediaKind::Image {
                return Err(RpcError::with_message(
                    ErrorCode::InvalidParams,
                    "A picture isn't played.",
                ));
            }
            let path = state.gallery.in_project(&id)?;
            reply(
                state
                    .player
                    .play(&state.processes, &ctx, item, path, params)
                    .await?,
            )
        }
        "bloom.play.seek" => reply(
            state
                .player
                .seek(&state.processes, &ctx, read::<SeekParams>(args)?)
                .await?,
        ),
        "bloom.play.tracks" => reply(
            state
                .player
                .tracks(&state.processes, &ctx, read::<TracksParams>(args)?)
                .await?,
        ),
        "bloom.subtitles" => {
            let params: SubtitlesParams = read(args)?;
            let item = state.gallery.item(&ItemId::from(params.id.clone()))?;
            if item.kind != MediaKind::Video {
                return Err(RpcError::with_message(
                    ErrorCode::InvalidParams,
                    "Only a video has subtitles.",
                ));
            }
            reply(
                state
                    .player
                    .subtitles(&state.processes, &ctx, item, params)
                    .await?,
            )
        }
        "bloom.play.stop" => {
            state
                .player
                .stop(&state.processes, &ctx, read::<StopParams>(args)?)
                .await?;
            reply(serde_json::Map::new())
        }
        "bloom.ffmpeg.status" => {
            read::<ffmpeg::Empty>(args)?;
            reply(state.ffmpeg.status(&ctx, &state.processes).await?)
        }
        "bloom.ffmpeg.get" => {
            read::<ffmpeg::Empty>(args)?;
            let job = state.ffmpeg.get(&ctx, &state.processes).await?;
            reply(serde_json::json!({ "jobId": job }))
        }
        "bloom.ffmpeg.remove" => {
            read::<ffmpeg::Empty>(args)?;
            state
                .ffmpeg
                .remove(&ctx, &state.processes, &state.player)
                .await?;
            reply(serde_json::Map::new())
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
