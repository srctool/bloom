// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Bloom contributors

//! `bloom.ffmpeg.status`, `.get` and `.remove` (FR-17): where FFmpeg is, getting a pinned build
//! into the sprout's storage, and taking it out again.
//!
//! Which FFmpeg runs is decided in [`Processes`]: the `ffmpegPath` setting, then `PATH`, then
//! storage. This module reports it and changes what is in storage.

use std::fs;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use bloom_core::ffmpeg::{self, Pin, Source};
use bloom_core::play::transcode::Os;
use croft_protocol::RpcError;
use serde::{Deserialize, Serialize};
use srctool_sprout::Context;

use crate::download::{self, Failure};
use crate::gallery::publish;
use crate::play::Player;
use crate::process::{Failed, Processes};
use crate::remux::coded;
use crate::transcode;

/// `ffmpeg -version` is instant.
const VERSION_WITHIN: Duration = Duration::from_secs(10);

pub const PROGRESS_TOPIC: &str = "srctool.bloom.ffmpeg.progress";

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Empty {}

#[derive(Serialize)]
pub struct Status {
    found: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    path: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    version: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    source: Option<&'static str>,
    hardware: Vec<&'static str>,
    #[serde(rename = "tooOld", skip_serializing_if = "std::ops::Not::not")]
    too_old: bool,
    #[serde(rename = "canGet")]
    can_get: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    getting: Option<String>,
}

/// `bloom-ffmpeg-failed` (-32014).
pub fn failed(message: impl Into<String>) -> RpcError {
    coded(-32014, "bloom-ffmpeg-failed", message)
}

pub struct Ffmpeg {
    /// The builds Get may download; the real list unless a test gives another.
    pins: &'static [Pin],
    /// The hardware encoder in use, found once per FFmpeg.
    hardware: tokio::sync::Mutex<Option<Vec<&'static str>>>,
    /// The id of the download under way.
    job: Mutex<Option<String>>,
    next: Mutex<u64>,
}

impl Ffmpeg {
    pub fn new(pins: Option<&'static [Pin]>) -> Arc<Self> {
        Arc::new(Self {
            pins: pins.unwrap_or(ffmpeg::PINS),
            hardware: tokio::sync::Mutex::new(None),
            job: Mutex::new(None),
            next: Mutex::new(0),
        })
    }

    fn pin(&self) -> Option<&'static Pin> {
        ffmpeg::pin_for(self.pins, std::env::consts::OS, std::env::consts::ARCH)
    }

    pub fn getting(&self) -> Option<String> {
        self.job
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
    }

    /// What is found, from where, and what it can do.
    pub async fn status(&self, ctx: &Context, processes: &Processes) -> Result<Status, RpcError> {
        let ran = processes
            .run(ctx, "ffmpeg", &["-version".to_owned()], VERSION_WITHIN)
            .await;
        let can_get = self.pin().is_some();
        let getting = self.getting();
        let output = match ran {
            Ok(output) if output.code == Some(0) => output,
            Ok(_) | Err(Failed::Missing | Failed::TooSlow) => {
                return Ok(Status {
                    found: false,
                    path: None,
                    version: None,
                    source: None,
                    hardware: Vec::new(),
                    too_old: false,
                    can_get,
                    getting,
                });
            }
            Err(Failed::Host(refused)) => return Err(refused),
        };
        let version = ffmpeg::parse_version(&String::from_utf8_lossy(&output.stdout));
        let (source, path) = match processes.tools() {
            Some(tools) => (tools.source, tools.ffmpeg),
            None => (Source::System, "ffmpeg".to_owned()),
        };
        Ok(Status {
            found: true,
            path: Some(path),
            too_old: version.as_deref().is_some_and(ffmpeg::too_old),
            version,
            source: Some(source.as_str()),
            hardware: self.hardware(ctx, processes).await,
            can_get,
            getting,
        })
    }

    /// The hardware H.264 encoder this machine uses; empty for software. Looked at once: a
    /// one-frame test encode wakes the GPU.
    async fn hardware(&self, ctx: &Context, processes: &Processes) -> Vec<&'static str> {
        let mut known = self.hardware.lock().await;
        if let Some(known) = known.as_ref() {
            return known.clone();
        }
        let found: Vec<&'static str> = match transcode::detect(ctx, processes, Os::current()).await
        {
            Ok(detected) => detected
                .encoder
                .filter(|encoder| encoder.hardware())
                .map(|encoder| encoder.name())
                .into_iter()
                .collect(),
            Err(_) => Vec::new(),
        };
        *known = Some(found.clone());
        found
    }

    /// Forgets what was found about the FFmpeg that was in use.
    pub async fn forget(&self, processes: &Processes) {
        processes.forget_tools().await;
        *self.hardware.lock().await = None;
    }

    /// Deletes every FFmpeg in storage, after stopping the plays that use one.
    ///
    /// # Errors
    /// `bloom-ffmpeg-failed` when a file can't be deleted.
    pub async fn remove(
        &self,
        ctx: &Context,
        processes: &Processes,
        player: &Player,
    ) -> Result<(), RpcError> {
        if self.getting().is_some() {
            return Err(failed("FFmpeg is being downloaded; wait for it to finish."));
        }
        player.stop_all(ctx, processes).await;
        let storage = processes.storage(ctx).await?;
        ffmpeg::remove(&storage).map_err(|error| failed(error.to_string()))?;
        self.forget(processes).await;
        Ok(())
    }

    /// `bloom.ffmpeg.get`: starts the download of this machine's pinned build and answers with its
    /// job; the work and its progress (`bloom.ffmpeg.progress`) go on in the background. Asking
    /// again while one runs gives the same job.
    ///
    /// # Errors
    /// `bloom-ffmpeg-failed` when no build is pinned for this OS and CPU.
    pub async fn get(
        self: &Arc<Self>,
        ctx: &Context,
        processes: &Processes,
    ) -> Result<String, RpcError> {
        let pin = self.pin().ok_or_else(|| {
            failed(
                "No FFmpeg build is pinned for this computer yet, so there is nothing to download.",
            )
        })?;
        let storage = processes.storage(ctx).await?;
        let id = {
            let mut job = self
                .job
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if let Some(running) = job.as_ref() {
                return Ok(running.clone());
            }
            let mut next = self
                .next
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            *next += 1;
            let id = format!("ffmpeg-{next}");
            *job = Some(id.clone());
            id
        };
        let (me, ctx, processes, job) = (self.clone(), ctx.clone(), processes.clone(), id.clone());
        tokio::spawn(async move {
            let ended = me.download(&ctx, &job, pin, &storage).await;
            let _ = fs::remove_dir_all(storage.join(ffmpeg::DOWNLOADING));
            let (state, error) = match ended {
                Ok(()) => ("done", None),
                Err(Failure(message)) => ("failed", Some(message)),
            };
            if state == "done" {
                me.forget(&processes).await;
            }
            *me.job
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner) = None;
            me.progress(&ctx, &job, 0, 0, state, error).await;
        });
        Ok(id)
    }

    async fn progress(
        &self,
        ctx: &Context,
        job: &str,
        done: u64,
        total: u64,
        state: &str,
        error: Option<String>,
    ) {
        let mut payload = serde_json::json!({
            "jobId": job, "done": done, "total": total, "state": state,
        });
        if let Some(message) = error {
            payload["error"] = serde_json::json!({
                "code": "bloom-ffmpeg-failed", "message": message,
            });
        }
        publish(ctx, PROGRESS_TOPIC, payload).await;
    }

    /// Downloads, checks and unpacks `pin` into `bin` of the storage.
    async fn download(
        self: &Arc<Self>,
        ctx: &Context,
        job: &str,
        pin: &'static Pin,
        storage: &Path,
    ) -> Result<(), Failure> {
        let work = storage.join(ffmpeg::DOWNLOADING);
        let _ = fs::remove_dir_all(&work);
        fs::create_dir_all(&work)?;
        let archive = work.join("archive");
        // The pieces report from a plain closure; a task forwards them as events.
        let (to, mut pieces) = tokio::sync::mpsc::unbounded_channel::<(u64, u64)>();
        let forward = {
            let (me, ctx, job) = (self.clone(), ctx.clone(), job.to_owned());
            tokio::spawn(async move {
                let mut last = (0, 0);
                while let Some((done, total)) = pieces.recv().await {
                    last = (done, total);
                    me.progress(&ctx, &job, done, total, "running", None).await;
                }
                last
            })
        };
        let fetched = download::fetch(ctx, pin.url, &archive, |done, total| {
            let _ = to.send((done, total));
        })
        .await;
        drop(to);
        let last = forward.await.unwrap_or_default();
        let hash = fetched?;
        self.progress(ctx, job, last.0, last.1, "verifying", None)
            .await;
        if hash != pin.sha256 {
            // Nothing from a download that isn't the pinned build is kept or run.
            return Err(Failure(
                "The download isn't the build Bloom expected (its checksum didn't match), so it was thrown away."
                    .into(),
            ));
        }
        self.progress(ctx, job, last.0, last.1, "unpacking", None)
            .await;
        let into = work.join("unpacked");
        let (archive_path, into_path) = (archive.clone(), into.clone());
        tokio::task::spawn_blocking(move || ffmpeg::unpack(&archive_path, pin, &into_path))
            .await
            .map_err(|error| Failure(error.to_string()))?
            .map_err(|error| Failure(error.to_string()))?;
        ffmpeg::install(storage, &into).map_err(|error| Failure(error.to_string()))?;
        Ok(())
    }
}
