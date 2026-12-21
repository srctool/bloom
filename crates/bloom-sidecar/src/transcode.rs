// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Bloom contributors

//! Which H.264 encoder this FFmpeg and this machine can use (FR-16): what `ffmpeg -encoders`,
//! `-hwaccels` and `-filters` list, then a one-frame test encode for each hardware encoder,
//! since a listed encoder doesn't mean the GPU is there. The first that works wins; software is
//! the end of the list. Found once per sidecar, since the machine doesn't change while it runs.

use std::time::Duration;

use bloom_core::play::transcode::{
    Encoder, LIST_ENCODERS, LIST_FILTERS, LIST_HWACCELS, Offered, Os, check_args, parse_encoders,
    parse_filters, parse_hwaccels,
};
use croft_protocol::RpcError;
use srctool_sprout::Context;

use crate::process::{Failed, Processes};
use crate::remux::missing;

/// A listing is instant; a test encode may wake a sleeping GPU.
const LIST_WITHIN: Duration = Duration::from_secs(10);
const CHECK_WITHIN: Duration = Duration::from_secs(10);

/// What a transcode of video uses.
#[derive(Debug, Clone, Copy)]
pub struct Detected {
    /// `None` when this FFmpeg has no H.264 encoder at all.
    pub encoder: Option<Encoder>,
    /// `zscale` and `tonemap` are there, so HDR can be tone-mapped.
    pub tonemaps: bool,
}

async fn list(ctx: &Context, processes: &Processes, args: &[&str]) -> Result<String, RpcError> {
    let args: Vec<String> = args.iter().map(|arg| (*arg).to_owned()).collect();
    match processes.run(ctx, "ffmpeg", &args, LIST_WITHIN).await {
        Ok(output) => Ok(String::from_utf8_lossy(&output.stdout).into_owned()),
        Err(Failed::Missing) => Err(missing()),
        // A listing that never came: the same as an empty one.
        Err(Failed::TooSlow) => Ok(String::new()),
        Err(Failed::Host(refused)) => Err(refused),
    }
}

/// Whether one frame encodes with `encoder` on this machine.
async fn works(ctx: &Context, processes: &Processes, encoder: Encoder) -> bool {
    processes
        .run(ctx, "ffmpeg", &check_args(encoder), CHECK_WITHIN)
        .await
        .is_ok_and(|output| output.code == Some(0))
}

/// Looks at this FFmpeg and picks the encoder for `os`.
///
/// # Errors
/// `bloom-ffmpeg-missing` when there is no FFmpeg to ask.
pub async fn detect(ctx: &Context, processes: &Processes, os: Os) -> Result<Detected, RpcError> {
    let offered = Offered {
        encoders: parse_encoders(&list(ctx, processes, LIST_ENCODERS).await?),
        hwaccels: parse_hwaccels(&list(ctx, processes, LIST_HWACCELS).await?),
        filters: parse_filters(&list(ctx, processes, LIST_FILTERS).await?),
    };
    let mut chosen = None;
    for encoder in offered.candidates(os) {
        if !encoder.hardware() || works(ctx, processes, encoder).await {
            chosen = Some(encoder);
            break;
        }
    }
    Ok(Detected {
        encoder: chosen,
        tonemaps: offered.tonemaps(),
    })
}
