// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Bloom contributors

//! Runs a program through the host's `process` API and collects what it prints (BL-5).
//!
//! The host answers `process.spawn` with an id and then sends `process.output` and
//! `process.exit` notifications, which may reach the sidecar before the answer does. Each run is
//! therefore kept by id from whichever message comes first, and `run` waits for its exit.

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::Duration;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use croft_protocol::{ErrorCode, RpcError};
use serde_json::{Value, json};
use srctool_sprout::Context;
use tokio::sync::oneshot;

/// What one run keeps of the output: `ffprobe`'s answer is a few kilobytes, so this is far above
/// it, and a program that prints more can't fill the sidecar's memory.
const KEEP: usize = 8 * 1024 * 1024;
/// How much of the end of stderr is kept for an error message.
const KEEP_ERRORS: usize = 4 * 1024;

#[derive(Default)]
struct Run {
    stdout: Vec<u8>,
    stderr: Vec<u8>,
    exit: Option<Option<i64>>,
    waiting: Option<oneshot::Sender<()>>,
}

/// What a finished program left.
#[derive(Debug)]
pub struct Output {
    pub stdout: Vec<u8>,
    /// The last lines of stderr, for a message.
    pub stderr: String,
    /// `None` when a signal ended it.
    pub code: Option<i64>,
}

/// Why a program didn't give an output.
#[derive(Debug)]
pub enum Failed {
    /// The host can't run it: no such program on `PATH`, no `process` API or no permission.
    Missing,
    /// It didn't end in time and was killed.
    TooSlow,
    Host(RpcError),
}

#[derive(Default)]
pub struct Processes {
    runs: Mutex<HashMap<String, Run>>,
}

fn lock(runs: &Mutex<HashMap<String, Run>>) -> std::sync::MutexGuard<'_, HashMap<String, Run>> {
    // A poisoned map is still a map of byte buffers.
    runs.lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn text(params: &Value, key: &str) -> Option<String> {
    params.get(key)?.as_str().map(str::to_owned)
}

impl Processes {
    /// `process.output`.
    pub fn output(&self, params: &Value) {
        let (Some(id), Some(data)) = (text(params, "processId"), text(params, "data")) else {
            return;
        };
        let bytes = if params["encoding"] == "base64" {
            let Ok(bytes) = STANDARD.decode(data) else {
                return;
            };
            bytes
        } else {
            data.into_bytes()
        };
        let mut runs = lock(&self.runs);
        let run = runs.entry(id).or_default();
        if params["stream"] == "stderr" {
            run.stderr.extend_from_slice(&bytes);
            if run.stderr.len() > KEEP_ERRORS * 2 {
                let cut = run.stderr.len() - KEEP_ERRORS;
                run.stderr.drain(..cut);
            }
        } else if run.stdout.len() < KEEP {
            let room = KEEP - run.stdout.len();
            run.stdout
                .extend_from_slice(&bytes[..bytes.len().min(room)]);
        }
    }

    /// `process.exit`.
    pub fn exit(&self, params: &Value) {
        let Some(id) = text(params, "processId") else {
            return;
        };
        let mut runs = lock(&self.runs);
        let run = runs.entry(id).or_default();
        run.exit = Some(params["code"].as_i64());
        if let Some(waiting) = run.waiting.take() {
            let _ = waiting.send(());
        }
    }

    /// Runs `command` (a bare name the host finds on `PATH`) and waits for it to end.
    pub async fn run(
        &self,
        ctx: &Context,
        command: &str,
        args: &[String],
        within: Duration,
    ) -> Result<Output, Failed> {
        let started: Value = ctx
            .client
            .call(
                "process.spawn",
                &json!({ "command": command, "args": args }),
            )
            .await
            .map_err(|error| match error.code {
                ErrorCode::NotFound
                | ErrorCode::MethodNotFound
                | ErrorCode::NotAvailable
                | ErrorCode::PermissionDenied => Failed::Missing,
                _ => Failed::Host(error),
            })?;
        let Some(id) = started["processId"].as_str().map(str::to_owned) else {
            return Err(Failed::Missing);
        };
        let ended = {
            let mut runs = lock(&self.runs);
            let run = runs.entry(id.clone()).or_default();
            if run.exit.is_some() {
                None
            } else {
                let (tell, wait) = oneshot::channel();
                run.waiting = Some(tell);
                Some(wait)
            }
        };
        if let Some(wait) = ended
            && tokio::time::timeout(within, wait).await.is_err()
        {
            lock(&self.runs).remove(&id);
            // Best effort: it may have ended just now.
            let _: Result<Value, _> = ctx
                .client
                .call("process.kill", &json!({ "processId": id }))
                .await;
            return Err(Failed::TooSlow);
        }
        let run = lock(&self.runs).remove(&id).unwrap_or_default();
        Ok(Output {
            stdout: run.stdout,
            stderr: String::from_utf8_lossy(&run.stderr).into_owned(),
            code: run.exit.flatten(),
        })
    }
}
