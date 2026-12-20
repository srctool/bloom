// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Bloom contributors

//! Plays the host over an in-memory pipe, as Croft's SDK tests do: it sends requests, answers
//! `events.publish`, `storage.cachePath`, `projects.active`, `fs.streamUrl` and the watch calls, and keeps
//! what was published.

#![allow(dead_code)] // each test binary uses its own part
#![allow(clippy::unwrap_used)]

use std::time::Duration;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use bloom_sidecar::Config;
use croft_protocol::codec::MessageCodec;
use croft_protocol::handshake::{self, IdRef, InitializeParams, SproutInfo};
use croft_protocol::{ErrorCode, Message, Notification, Request, Response, RpcError};
use futures_util::{SinkExt, StreamExt};
use serde_json::{Value, json};
use srctool_sprout::{Exit, SproutError};
use tokio::io::{DuplexStream, ReadHalf, WriteHalf, duplex, split};
use tokio::task::JoinHandle;
use tokio_util::codec::{FramedRead, FramedWrite};

pub struct Host {
    input: FramedRead<ReadHalf<DuplexStream>, MessageCodec>,
    output: FramedWrite<WriteHalf<DuplexStream>, MessageCodec>,
    next_id: i64,
    /// `(topic, payload)` of every event the sidecar published.
    pub events: Vec<(String, Value)>,
    /// The address of every `fs.streamUrl` the sidecar asked for.
    pub streamed: Vec<String>,
    /// The address of every `fs.watch`, and the id of every `fs.unwatch`.
    pub watched: Vec<String>,
    pub unwatched: Vec<String>,
    /// What `fs.localPath` answers; `None` is a host that doesn't serve it yet.
    pub local: Option<std::path::PathBuf>,
    /// The address of every `fs.localPath` the sidecar asked for.
    pub located: Vec<String>,
    /// Methods this host doesn't serve, as Croft today.
    pub unserved: Vec<&'static str>,
    /// The cache folder the host hands out.
    pub cache: tempfile::TempDir,
    /// The id `projects.active` answers with: the window may show another project by now.
    pub active: String,
    /// What `ffprobe` prints; `None` is a device with no `ffprobe` on `PATH`.
    pub ffprobe: Option<String>,
    /// How `ffprobe` ends, and what it says on stderr.
    pub ffprobe_exit: i64,
    pub ffprobe_stderr: String,
    /// Sends the output and the exit before the answer to `process.spawn`, which the real host
    /// may do.
    pub output_first: bool,
    /// The command and arguments of every `process.spawn` the sidecar asked for.
    pub spawned: Vec<(String, Vec<String>)>,
}

impl Host {
    pub async fn send(&mut self, message: impl Into<Message>) {
        self.output.send(message.into()).await.expect("send");
    }

    /// The next message; events are recorded and answered on the way.
    async fn next(&mut self) -> Message {
        let next = tokio::time::timeout(Duration::from_secs(10), self.input.next())
            .await
            .expect("the sidecar answers in time");
        let message = next.expect("open").expect("framing").expect("message");
        if let Message::Request(request) = &message
            && self.unserved.contains(&request.method.as_str())
        {
            let answer = request
                .clone()
                .err(RpcError::new(ErrorCode::MethodNotFound));
            self.send(Message::Response(answer)).await;
            return message;
        }
        if let Message::Request(request) = &message
            && request.method == "storage.cachePath"
        {
            let path = self.cache.path().to_string_lossy().into_owned();
            let answer = request.clone().ok(json!({ "path": path }));
            self.send(Message::Response(answer)).await;
        }
        if let Message::Request(request) = &message
            && request.method == "projects.active"
        {
            let answer = request
                .clone()
                .ok(json!({ "project": { "id": self.active, "name": "Demo" } }));
            self.send(Message::Response(answer)).await;
        }
        if let Message::Request(request) = &message
            && request.method == "projects.roots"
        {
            let answer = request
                .clone()
                .ok(json!({ "roots": ["croft://local/p1/"] }));
            self.send(Message::Response(answer)).await;
        }
        if let Message::Request(request) = &message
            && request.method == "fs.localPath"
        {
            let uri = request.params.clone().unwrap()["uri"].clone();
            self.located.push(uri.as_str().unwrap().to_owned());
            let answer = match &self.local {
                Some(path) => request.clone().ok(json!({ "path": path })),
                None => request
                    .clone()
                    .err(RpcError::new(ErrorCode::MethodNotFound)),
            };
            self.send(Message::Response(answer)).await;
        }
        if let Message::Request(request) = &message
            && request.method == "fs.streamUrl"
        {
            let uri = request.params.clone().unwrap()["uri"].clone();
            self.streamed.push(uri.as_str().unwrap().to_owned());
            let url = format!("http://127.0.0.1:1/s/{}", self.streamed.len());
            let answer = request.clone().ok(json!({ "url": url }));
            self.send(Message::Response(answer)).await;
        }
        if let Message::Request(request) = &message
            && request.method == "process.spawn"
        {
            self.spawn(request.clone()).await;
        }
        if let Message::Request(request) = &message
            && request.method == "fs.watch"
        {
            let uri = request.params.clone().unwrap()["uri"].clone();
            self.watched.push(uri.as_str().unwrap().to_owned());
            let id = format!("w{}", self.watched.len());
            let answer = request.clone().ok(json!({ "watchId": id }));
            self.send(Message::Response(answer)).await;
        }
        if let Message::Request(request) = &message
            && request.method == "fs.unwatch"
        {
            let id = request.params.clone().unwrap()["watchId"].clone();
            self.unwatched.push(id.as_str().unwrap().to_owned());
            let answer = request.clone().ok(Value::Null);
            self.send(Message::Response(answer)).await;
        }
        if let Message::Request(request) = &message
            && request.method == "events.publish"
        {
            let params = request.params.clone().unwrap();
            let topic = params["topic"].as_str().unwrap().to_owned();
            self.events.push((topic, params["payload"].clone()));
            let answer = request.clone().ok(Value::Null);
            self.send(Message::Response(answer)).await;
        }
        message
    }

    /// Answers `process.spawn` the way the host does: an id, then the output and the exit.
    async fn spawn(&mut self, request: Request) {
        let params = request.params.clone().unwrap();
        let command = params["command"].as_str().unwrap().to_owned();
        let args: Vec<String> = params["args"]
            .as_array()
            .unwrap()
            .iter()
            .map(|arg| arg.as_str().unwrap().to_owned())
            .collect();
        self.spawned.push((command.clone(), args));
        let Some(json) = self.ffprobe.clone().filter(|_| command == "ffprobe") else {
            let answer = request.err(RpcError::new(ErrorCode::NotFound));
            self.send(Message::Response(answer)).await;
            return;
        };
        let id = format!("pr{}", self.spawned.len());
        let mut notices = Vec::new();
        for chunk in json.as_bytes().chunks(16 * 1024) {
            notices.push(Notification::new(
                "process.output",
                Some(json!({
                    "processId": id, "stream": "stdout", "encoding": "base64",
                    "data": STANDARD.encode(chunk),
                })),
            ));
        }
        if !self.ffprobe_stderr.is_empty() {
            notices.push(Notification::new(
                "process.output",
                Some(json!({
                    "processId": id, "stream": "stderr", "encoding": "base64",
                    "data": STANDARD.encode(&self.ffprobe_stderr),
                })),
            ));
        }
        notices.push(Notification::new(
            "process.exit",
            Some(json!({ "processId": id, "code": self.ffprobe_exit })),
        ));
        let answer = request.ok(json!({ "processId": id }));
        if self.output_first {
            for notice in notices {
                self.send(Message::Notification(notice)).await;
            }
            self.send(Message::Response(answer)).await;
        } else {
            self.send(Message::Response(answer)).await;
            for notice in notices {
                self.send(Message::Notification(notice)).await;
            }
        }
    }

    pub async fn notify(&mut self, method: &str, params: Value) {
        let notification = Notification::new(method, Some(params));
        self.send(Message::Notification(notification)).await;
    }

    pub async fn request(&mut self, method: &str, params: Option<Value>) -> Response {
        self.next_id += 1;
        self.send(Request::new(self.next_id, method, params)).await;
        loop {
            if let Message::Response(response) = self.next().await {
                return response;
            }
        }
    }

    /// Runs a command the way the host passes a view's call on.
    pub async fn execute(&mut self, command: &str, args: Value) -> Response {
        self.request(
            "commands.execute",
            Some(json!({ "id": command, "args": args })),
        )
        .await
    }

    /// Reads until the sidecar's calls so far satisfy `done`; some are sent whenever it gets
    /// to them.
    pub async fn wait_until(&mut self, done: impl Fn(&Self) -> bool) {
        while !done(self) {
            self.next().await;
        }
    }

    /// Reads until an event satisfies `done`, and returns its payload.
    pub async fn wait_for(&mut self, done: impl Fn(&Value) -> bool) -> Value {
        loop {
            if let Some((_, payload)) = self.events.iter().find(|(_, p)| done(p)) {
                return payload.clone();
            }
            self.next().await;
        }
    }
}

pub fn start(config: Config) -> (Host, JoinHandle<Result<Exit, SproutError>>) {
    let (host_io, sidecar_io) = duplex(1024 * 1024);
    let (read, write) = split(sidecar_io);
    let task = tokio::spawn(bloom_sidecar::sprout(config).serve(read, write));
    let (read, write) = split(host_io);
    let host = Host {
        input: FramedRead::new(read, MessageCodec::default()),
        output: FramedWrite::new(write, MessageCodec::default()),
        next_id: 0,
        events: Vec::new(),
        streamed: Vec::new(),
        watched: Vec::new(),
        unwatched: Vec::new(),
        local: None,
        located: Vec::new(),
        unserved: Vec::new(),
        cache: tempfile::tempdir().expect("temp"),
        active: "p1".to_owned(),
        ffprobe: None,
        ffprobe_exit: 0,
        ffprobe_stderr: String::new(),
        output_first: false,
        spawned: Vec::new(),
    };
    (host, task)
}

pub fn initialize_params() -> Value {
    serde_json::to_value(InitializeParams {
        api_version: croft_protocol::api_version(),
        sprout: SproutInfo {
            id: "srctool.bloom".into(),
            version: "0.1.0".into(),
        },
        field: IdRef {
            id: "software".into(),
        },
        device: IdRef { id: "local".into() },
        locale: "en".into(),
        theme: json!({}),
    })
    .expect("json")
}

/// A sidecar that has been through the handshake.
pub async fn ready(config: Config) -> Host {
    let (mut host, _task) = start(config);
    host.request("initialize", Some(initialize_params())).await;
    host.send(handshake::initialized()).await;
    host
}
