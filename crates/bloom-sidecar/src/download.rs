// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Bloom contributors

//! Downloads one file through the host's `http.request` (FR-17), in pieces.
//!
//! The host answers a request with the whole body in one reply, at most 32 MiB, and follows a
//! redirect only to the same host, which GitHub's release addresses leave. So the file is asked
//! for in `Range` pieces, each a few MiB: memory stays small, the progress is real, and a
//! redirect is followed here, to the hosts the manifest allows and no others.

use std::fs::File;
use std::io::Write;
use std::path::Path;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use bloom_core::ffmpeg::HOSTS;
use bloom_core::sha256::Sha256;
use serde_json::{Value, json};
use srctool_sprout::Context;

/// One piece. Well under the host's 32 MiB limit on a reply, and small enough for a progress
/// that moves.
pub const PIECE: u64 = 4 * 1024 * 1024;
/// Redirects followed for one piece.
const REDIRECTS: usize = 5;
/// A piece that hasn't come after this long has failed.
const PIECE_TIMEOUT_MS: u64 = 60_000;

/// What went wrong, in words for the card.
#[derive(Debug)]
pub struct Failure(pub String);

impl From<std::io::Error> for Failure {
    fn from(error: std::io::Error) -> Self {
        Self(format!("Couldn't write the download: {error}"))
    }
}

fn host_of(url: &str) -> Option<&str> {
    url.strip_prefix("https://")?.split(['/', '?', '#']).next()
}

fn allowed(url: &str) -> bool {
    host_of(url).is_some_and(|host| HOSTS.contains(&host))
}

/// The piece `[from, from + PIECE)` of `url`: the bytes, and the file's whole length when the
/// server said it.
async fn piece(
    ctx: &Context,
    url: &mut String,
    from: u64,
) -> Result<(Vec<u8>, Option<u64>), Failure> {
    for _ in 0..=REDIRECTS {
        let range = format!("bytes={from}-{}", from + PIECE - 1);
        let answer: Value = ctx
            .client
            .call(
                "http.request",
                &json!({
                    "method": "GET",
                    "url": url,
                    "headers": { "Range": range },
                    "timeoutMs": PIECE_TIMEOUT_MS,
                    "followRedirects": true,
                }),
            )
            .await
            .map_err(|error| Failure(format!("The download failed: {}", error.message)))?;
        let status = answer["status"].as_u64().unwrap_or(0);
        if matches!(status, 301 | 302 | 303 | 307 | 308) {
            let to = header(&answer, "location")
                .ok_or_else(|| Failure("The address moved, but not where.".into()))?;
            if !allowed(&to) {
                return Err(Failure(format!(
                    "The address moved to {}, which Bloom may not use.",
                    host_of(&to).unwrap_or("another host")
                )));
            }
            *url = to;
            continue;
        }
        match status {
            200 | 206 => {}
            416 => return Ok((Vec::new(), None)),
            other => return Err(Failure(format!("The server answered {other}."))),
        }
        let body = &answer["body"];
        let data = body["data"].as_str().unwrap_or_default();
        let bytes = if body["encoding"] == "base64" {
            STANDARD
                .decode(data)
                .map_err(|_| Failure("The download was damaged on the way.".into()))?
        } else {
            data.as_bytes().to_vec()
        };
        let total = if status == 206 {
            header(&answer, "content-range").and_then(|range| {
                range
                    .rsplit('/')
                    .next()
                    .and_then(|total| total.parse().ok())
            })
        } else {
            // The server ignored the range and sent everything.
            Some(bytes.len() as u64)
        };
        return Ok((bytes, total));
    }
    Err(Failure("The address moved too many times.".into()))
}

fn header(answer: &Value, name: &str) -> Option<String> {
    answer["headers"]
        .as_object()?
        .iter()
        .find_map(|(key, value)| {
            key.eq_ignore_ascii_case(name)
                .then(|| value.as_str().map(str::to_owned))
                .flatten()
        })
}

/// Downloads `url` into `to`, reporting `(done, total)` after each piece, and returns the file's
/// SHA-256 as hex. `total` is 0 until the first piece says.
pub async fn fetch(
    ctx: &Context,
    url: &str,
    to: &Path,
    mut progress: impl FnMut(u64, u64),
) -> Result<String, Failure> {
    if !allowed(url) {
        return Err(Failure(
            "This address isn't one Bloom may download from.".into(),
        ));
    }
    let mut file = File::create(to)?;
    let mut hash = Sha256::default();
    let mut url = url.to_owned();
    let mut done = 0_u64;
    let mut total = 0_u64;
    progress(0, 0);
    loop {
        let (bytes, whole) = piece(ctx, &mut url, done).await?;
        if let Some(whole) = whole {
            total = whole;
        }
        if bytes.is_empty() {
            break;
        }
        file.write_all(&bytes)?;
        hash.update(&bytes);
        done += bytes.len() as u64;
        progress(done, total);
        // A server that sent everything at once has nothing more to ask for.
        if total != 0 && done >= total {
            break;
        }
    }
    file.flush()?;
    if done == 0 {
        return Err(Failure("The server sent nothing.".into()));
    }
    Ok(hash.finish_hex())
}
