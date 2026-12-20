// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Bloom contributors

//! Runs a program through the host's `process` API and collects what it prints (BL-5).
//!
//! The host answers `process.spawn` with an id and then sends `process.output` and
//! `process.exit` notifications, which may reach the sidecar before the answer does. Each run is
//! therefore kept by id from whichever message comes first, and `run` waits for its exit.

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use croft_protocol::{ErrorCode, RpcError};
use serde_json::{Value, json};
use srctool_sprout::Context;
use tokio::sync::{mpsc, oneshot};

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
    /// A run whose stdout is passed on as it comes instead of kept (FFmpeg's remux).
    sink: Option<Sink>,
}

struct Sink {
    to: mpsc::UnboundedSender<Event>,
    /// Bytes sent and not yet taken by the reader.
    pending: Arc<AtomicUsize>,
}

/// What a streaming run reports.
#[derive(Debug)]
pub enum Event {
    Out(Vec<u8>),
    /// A piece of stderr. The tail is kept for [`Processes::finish`] as well; a run that prints
    /// progress there reads it as it comes.
    Err(Vec<u8>),
    Exit,
}

/// A run started with [`Processes::stream`].
pub struct Streaming {
    pub id: String,
    pub events: mpsc::UnboundedReceiver<Event>,
    /// Bytes the host sent that the reader hasn't taken: the host's `process.output` has no
    /// way to slow a program down, so this is what a slow reader costs in memory.
    pub pending: Arc<AtomicUsize>,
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

/// Cheap to clone: the notification handlers and the tasks that read a run share one table.
#[derive(Default, Clone)]
pub struct Processes {
    runs: Arc<Mutex<HashMap<String, Run>>>,
    /// Runs that were killed or dropped: their late output is thrown away.
    forgotten: Arc<Mutex<HashSet<String>>>,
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
        if self.is_forgotten(&id) {
            return;
        }
        let mut runs = lock(&self.runs);
        let run = runs.entry(id).or_default();
        if params["stream"] != "stderr"
            && let Some(sink) = &run.sink
        {
            sink.pending.fetch_add(bytes.len(), Ordering::SeqCst);
            let _ = sink.to.send(Event::Out(bytes));
            return;
        }
        if params["stream"] == "stderr" {
            if let Some(sink) = &run.sink {
                let _ = sink.to.send(Event::Err(bytes.clone()));
            }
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
        if self.forgotten_ends(&id) {
            return;
        }
        let mut runs = lock(&self.runs);
        let run = runs.entry(id).or_default();
        run.exit = Some(params["code"].as_i64());
        if let Some(sink) = &run.sink {
            let _ = sink.to.send(Event::Exit);
        }
        if let Some(waiting) = run.waiting.take() {
            let _ = waiting.send(());
        }
    }

    fn is_forgotten(&self, id: &str) -> bool {
        self.forgotten
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .contains(id)
    }

    /// True (and the id is dropped from the list) when the run was forgotten: its end is the
    /// last message about it.
    fn forgotten_ends(&self, id: &str) -> bool {
        self.forgotten
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .remove(id)
    }

    /// Starts `command` and passes its stdout on as [`Event::Out`] as it comes; the end is
    /// [`Event::Exit`], after which [`Processes::finish`] gives stderr and the code.
    pub async fn stream(
        &self,
        ctx: &Context,
        command: &str,
        args: &[String],
    ) -> Result<Streaming, Failed> {
        let id = spawn(ctx, command, args).await?;
        let (to, events) = mpsc::unbounded_channel();
        let pending = Arc::new(AtomicUsize::new(0));
        let mut runs = lock(&self.runs);
        let run = runs.entry(id.clone()).or_default();
        // What came before the answer to `process.spawn` goes first.
        let early = std::mem::take(&mut run.stdout);
        if !early.is_empty() {
            pending.fetch_add(early.len(), Ordering::SeqCst);
            let _ = to.send(Event::Out(early));
        }
        if run.exit.is_some() {
            let _ = to.send(Event::Exit);
        }
        run.sink = Some(Sink {
            to,
            pending: pending.clone(),
        });
        Ok(Streaming {
            id,
            events,
            pending,
        })
    }

    /// What a streaming run left once it has ended.
    pub fn finish(&self, id: &str) -> Output {
        let run = lock(&self.runs).remove(id).unwrap_or_default();
        Output {
            stdout: Vec::new(),
            stderr: String::from_utf8_lossy(&run.stderr).into_owned(),
            code: run.exit.flatten(),
        }
    }

    /// Kills a run and drops what it still says. Does nothing for one that has ended or that
    /// was never started.
    pub async fn kill(&self, ctx: &Context, id: &str) {
        let running = lock(&self.runs)
            .remove(id)
            .is_some_and(|run| run.exit.is_none());
        if running {
            self.forgotten
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .insert(id.to_owned());
            // Best effort: it may have ended just now.
            let _: Result<Value, _> = ctx
                .client
                .call("process.kill", &json!({ "processId": id }))
                .await;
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
        let id = spawn(ctx, command, args).await?;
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

/// `process.spawn`: the id of the new run.
async fn spawn(ctx: &Context, command: &str, args: &[String]) -> Result<String, Failed> {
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
    started["processId"]
        .as_str()
        .map(str::to_owned)
        .ok_or(Failed::Missing)
}
