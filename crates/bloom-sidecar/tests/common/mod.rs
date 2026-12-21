// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Bloom contributors

//! Plays the host over an in-memory pipe, as Croft's SDK tests do: it sends requests, answers
//! `events.publish`, `storage.cachePath`, `projects.active`, `fs.streamUrl` and the watch calls, and keeps
//! what was published.

#![allow(dead_code)] // each test binary uses its own part
#![allow(clippy::unwrap_used)]

use std::collections::{HashMap, VecDeque};
use std::time::{Duration, Instant};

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
use tokio::sync::{mpsc, oneshot};
use tokio::task::JoinHandle;
use tokio_util::codec::{FramedRead, FramedWrite};

/// What a scripted FFmpeg does: prints `chunks` and `stderr`, then ends with `exit`, or keeps
/// running (until killed) when `exit` is `None`.
#[derive(Clone, Default)]
pub struct Script {
    pub chunks: Vec<Vec<u8>>,
    pub stderr: String,
    pub exit: Option<i64>,
}

/// An FFmpeg with every encoder Bloom knows.
pub const ENCODERS: &str = "Encoders:\n ------\n V....D libx264 x\n V....D h264_nvenc x\n \
    V....D h264_qsv x\n V....D h264_vaapi x\n V....D h264_amf x\n V....D h264_videotoolbox x\n \
    A....D aac x\n";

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
    /// What each `ffmpeg` the sidecar starts does, in order.
    pub ffmpeg: VecDeque<Script>,
    /// Runs the real `ffmpeg` on this device instead of a script.
    pub real_ffmpeg: bool,
    /// What `ffmpeg -encoders`, `-hwaccels` and `-filters` print.
    pub encoders: String,
    pub hwaccels: String,
    pub filters: String,
    /// The encoders whose one-frame test encode succeeds (the machine has the hardware).
    pub hardware_works: Vec<String>,
    /// A device with no `ffmpeg` on `PATH`.
    pub ffmpeg_missing: bool,
    /// A device with no `ffprobe` on `PATH` (the `ffprobe` text is still what a copy in storage
    /// prints).
    pub ffprobe_missing: bool,
    /// The sprout's storage folder the host hands out.
    pub storage: tempfile::TempDir,
    /// What `settings.get` answers; a key that isn't here is `null`.
    pub settings: HashMap<String, Value>,
    /// What `<command> -version` prints for a command, which exists only when listed here.
    pub versions: HashMap<String, String>,
    /// What `http.request` serves: the bytes at each address, with `Range` as a server does.
    pub files: HashMap<String, Vec<u8>>,
    /// An address that answers 302 with another one (GitHub's release assets do).
    pub redirects: HashMap<String, String>,
    /// Every `http.request`: the address and the `Range` header.
    pub requests: Vec<(String, Option<String>)>,
    /// The calls that start and stop programs and streams, in the order they came.
    pub log: Vec<String>,
    /// What was written to each stream, and the streams that were closed.
    pub streams: HashMap<String, Vec<u8>>,
    pub closed: Vec<String>,
    /// Per FFmpeg start: when it was asked for and when its first bytes reached a stream.
    pub timings: Vec<(Instant, Option<Instant>)>,
    live: mpsc::UnboundedReceiver<Message>,
    live_tx: mpsc::UnboundedSender<Message>,
    killers: HashMap<String, oneshot::Sender<()>>,
    scripted: HashMap<String, bool>,
}

impl Host {
    pub async fn send(&mut self, message: impl Into<Message>) {
        self.output.send(message.into()).await.expect("send");
    }

    /// The next message; events are recorded and answered on the way.
    async fn next(&mut self) -> Message {
        let message = loop {
            let live = self.live.try_recv().ok();
            if let Some(message) = live {
                self.send(message).await;
                continue;
            }
            tokio::select! {
                next = tokio::time::timeout(Duration::from_secs(10), self.input.next()) => {
                    let next = next.expect("the sidecar answers in time");
                    break next.expect("open").expect("framing").expect("message");
                }
                Some(message) = self.live.recv() => self.send(message).await,
            }
        };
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
            && request.method == "storage.path"
        {
            let path = self.storage.path().to_string_lossy().into_owned();
            let answer = request.clone().ok(json!({ "path": path }));
            self.send(Message::Response(answer)).await;
        }
        if let Message::Request(request) = &message
            && request.method == "settings.get"
        {
            let key = request.params.clone().unwrap()["key"].clone();
            let value = self
                .settings
                .get(key.as_str().unwrap())
                .cloned()
                .unwrap_or(Value::Null);
            let answer = request.clone().ok(json!({ "value": value }));
            self.send(Message::Response(answer)).await;
        }
        if let Message::Request(request) = &message
            && request.method == "http.request"
        {
            self.http(request.clone()).await;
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
            && request.method == "streams.open"
        {
            let id = format!("st{}", self.streams.len() + 1);
            self.streams.insert(id.clone(), Vec::new());
            self.log.push(format!("open {id}"));
            let answer = request.clone().ok(json!({ "streamId": id }));
            self.send(Message::Response(answer)).await;
        }
        if let Message::Request(request) = &message
            && request.method == "streams.write"
        {
            let params = request.params.clone().unwrap();
            let id = params["streamId"].as_str().unwrap().to_owned();
            let bytes = STANDARD.decode(params["data"].as_str().unwrap()).unwrap();
            if let Some(timing) = self.timings.last_mut()
                && timing.1.is_none()
            {
                timing.1 = Some(Instant::now());
            }
            self.streams.entry(id).or_default().extend(bytes);
            let answer = request.clone().ok(Value::Null);
            self.send(Message::Response(answer)).await;
        }
        if let Message::Request(request) = &message
            && request.method == "streams.close"
        {
            let id = request.params.clone().unwrap()["streamId"]
                .as_str()
                .unwrap()
                .to_owned();
            self.log.push(format!("close {id}"));
            self.closed.push(id);
            let answer = request.clone().ok(Value::Null);
            self.send(Message::Response(answer)).await;
        }
        if let Message::Request(request) = &message
            && request.method == "process.kill"
        {
            let id = request.params.clone().unwrap()["processId"]
                .as_str()
                .unwrap()
                .to_owned();
            self.log.push(format!("kill {id}"));
            if let Some(kill) = self.killers.remove(&id) {
                let _ = kill.send(());
            }
            // A scripted program that is still running ends with the signal.
            if self.scripted.remove(&id) == Some(true) {
                let exit = Notification::new(
                    "process.exit",
                    Some(json!({ "processId": id, "signal": "kill" })),
                );
                self.send(Message::Notification(exit)).await;
            }
            let answer = request.clone().ok(Value::Null);
            self.send(Message::Response(answer)).await;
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

    /// Answers `http.request` the way a server with ranges does, and like the host: a body of at
    /// most 32 MiB, and a redirect left to the caller.
    async fn http(&mut self, request: Request) {
        let params = request.params.clone().unwrap();
        let url = params["url"].as_str().unwrap().to_owned();
        let range = params["headers"]["Range"].as_str().map(str::to_owned);
        self.requests.push((url.clone(), range.clone()));
        let answer = if let Some(to) = self.redirects.get(&url) {
            request.ok(json!({
                "status": 302, "headers": { "location": to },
                "body": { "data": "", "encoding": "utf8" },
            }))
        } else if let Some(bytes) = self.files.get(&url) {
            let total = bytes.len();
            let (status, from, to) = match range.as_deref().and_then(|r| r.strip_prefix("bytes=")) {
                Some(span) => {
                    let (a, b) = span.split_once('-').unwrap();
                    let from: usize = a.parse().unwrap();
                    let to = b.parse::<usize>().unwrap().min(total - 1);
                    (206, from, to)
                }
                None => (200, 0, total - 1),
            };
            let body = &bytes[from..=to];
            assert!(
                body.len() <= 32 * 1024 * 1024,
                "the host refuses a body this large"
            );
            let mut headers = json!({ "content-length": body.len().to_string() });
            if status == 206 {
                headers["content-range"] = json!(format!("bytes {from}-{to}/{total}"));
            }
            request.ok(json!({
                "status": status, "headers": headers,
                "body": { "data": STANDARD.encode(body), "encoding": "base64" },
            }))
        } else {
            request.ok(json!({
                "status": 404, "headers": {}, "body": { "data": "", "encoding": "utf8" },
            }))
        };
        self.send(Message::Response(answer)).await;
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
        self.spawned.push((command.clone(), args.clone()));
        if args == ["-version"] {
            let id = format!("pr{}", self.spawned.len());
            let known = self.versions.get(&command).cloned();
            let answer = match known {
                Some(text) => {
                    let out = Notification::new(
                        "process.output",
                        Some(json!({
                            "processId": id, "stream": "stdout", "encoding": "base64",
                            "data": STANDARD.encode(text),
                        })),
                    );
                    let exit = Notification::new(
                        "process.exit",
                        Some(json!({ "processId": id, "code": 0 })),
                    );
                    let answer = request.ok(json!({ "processId": id }));
                    self.send(Message::Response(answer)).await;
                    self.send(Message::Notification(out)).await;
                    self.send(Message::Notification(exit)).await;
                    return;
                }
                None => request.err(RpcError::new(ErrorCode::NotFound)),
            };
            self.send(Message::Response(answer)).await;
            return;
        }
        if command == "ffmpeg" && self.ffmpeg_missing {
            let answer = request.err(RpcError::new(ErrorCode::NotFound));
            self.send(Message::Response(answer)).await;
            return;
        }
        if command == "ffmpeg" || command.ends_with("/ffmpeg") || command.ends_with("/ffmpeg.exe") {
            self.spawn_ffmpeg(request, args).await;
            return;
        }
        let Some(json) = self.ffprobe.clone().filter(|_| {
            (command == "ffprobe" && !self.ffprobe_missing) || command.contains("/ffprobe")
        }) else {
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

    /// Answers `process.spawn` for `ffmpeg`: a script or the real program.
    async fn spawn_ffmpeg(&mut self, request: Request, args: Vec<String>) {
        let id = format!("pr{}", self.spawned.len());
        self.log.push(format!("spawn {id}"));
        self.timings.push((Instant::now(), None));
        if self.real_ffmpeg {
            let mut child = tokio::process::Command::new("ffmpeg")
                .args(&args)
                .stdin(std::process::Stdio::null())
                .stdout(std::process::Stdio::piped())
                .stderr(std::process::Stdio::piped())
                .kill_on_drop(true)
                .spawn()
                .expect("ffmpeg starts");
            let (kill, killed) = oneshot::channel();
            self.killers.insert(id.clone(), kill);
            let tx = self.live_tx.clone();
            let mut stdout = child.stdout.take().unwrap();
            let mut stderr = child.stderr.take().unwrap();
            let pid = id.clone();
            tokio::spawn(async move {
                use tokio::io::AsyncReadExt;
                let out = |stream: &str, bytes: &[u8]| {
                    Message::Notification(Notification::new(
                        "process.output",
                        Some(json!({
                            "processId": pid, "stream": stream, "encoding": "base64",
                            "data": STANDARD.encode(bytes),
                        })),
                    ))
                };
                let mut buffer = vec![0u8; 16 * 1024];
                let mut errors = vec![0u8; 4096];
                let mut killed = killed;
                let mut signal = None;
                loop {
                    tokio::select! {
                        read = stdout.read(&mut buffer) => match read {
                            Ok(0) | Err(_) => break,
                            Ok(n) => { let _ = tx.send(out("stdout", &buffer[..n])); }
                        },
                        read = stderr.read(&mut errors) => {
                            if let Ok(n) = read && n > 0 { let _ = tx.send(out("stderr", &errors[..n])); }
                        },
                        _ = &mut killed => { signal = Some("kill"); let _ = child.kill().await; break; }
                    }
                }
                let code = child.wait().await.ok().and_then(|status| status.code());
                let mut exit = json!({ "processId": pid });
                match (signal, code) {
                    (None, Some(code)) => exit["code"] = json!(code),
                    _ => exit["signal"] = json!("kill"),
                }
                let _ = tx.send(Message::Notification(Notification::new(
                    "process.exit",
                    Some(exit),
                )));
            });
            let answer = request.ok(json!({ "processId": id }));
            self.send(Message::Response(answer)).await;
            return;
        }
        let has = |flag: &str| args.iter().any(|arg| arg == flag);
        let script = if has("-encoders") {
            Script {
                chunks: vec![self.encoders.clone().into_bytes()],
                exit: Some(0),
                ..Script::default()
            }
        } else if has("-hwaccels") {
            Script {
                chunks: vec![self.hwaccels.clone().into_bytes()],
                exit: Some(0),
                ..Script::default()
            }
        } else if has("-filters") {
            Script {
                chunks: vec![self.filters.clone().into_bytes()],
                exit: Some(0),
                ..Script::default()
            }
        } else if has("-sn") {
            // A video's frame for its thumbnail (`bloom_core::video::frame_args`): a script's.
            self.ffmpeg.pop_front().unwrap_or_default()
        } else if has("-frames:v") {
            // The test encode of a hardware encoder.
            let encoder = args
                .iter()
                .position(|arg| arg == "-c:v")
                .and_then(|at| args.get(at + 1));
            let works = encoder.is_some_and(|name| self.hardware_works.contains(name));
            Script {
                stderr: if works {
                    String::new()
                } else {
                    "no device\n".to_owned()
                },
                exit: Some(i64::from(!works)),
                ..Script::default()
            }
        } else {
            self.ffmpeg.pop_front().unwrap_or_default()
        };
        let answer = request.ok(json!({ "processId": id }));
        self.send(Message::Response(answer)).await;
        for chunk in &script.chunks {
            let output = Notification::new(
                "process.output",
                Some(json!({
                    "processId": id, "stream": "stdout", "encoding": "base64",
                    "data": STANDARD.encode(chunk),
                })),
            );
            self.send(Message::Notification(output)).await;
        }
        if !script.stderr.is_empty() {
            let output = Notification::new(
                "process.output",
                Some(json!({
                    "processId": id, "stream": "stderr", "encoding": "base64",
                    "data": STANDARD.encode(&script.stderr),
                })),
            );
            self.send(Message::Notification(output)).await;
        }
        match script.exit {
            Some(code) => {
                let exit = Notification::new(
                    "process.exit",
                    Some(json!({ "processId": id, "code": code })),
                );
                self.send(Message::Notification(exit)).await;
            }
            None => {
                self.scripted.insert(id, true);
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
    start_with(config, None)
}

pub fn start_with(
    config: Config,
    pins: Option<&'static [bloom_core::ffmpeg::Pin]>,
) -> (Host, JoinHandle<Result<Exit, SproutError>>) {
    let (live_tx, live) = mpsc::unbounded_channel();
    let (host_io, sidecar_io) = duplex(1024 * 1024);
    let (read, write) = split(sidecar_io);
    let task = tokio::spawn(bloom_sidecar::sprout_with(config, pins).serve(read, write));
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
        ffmpeg: VecDeque::new(),
        real_ffmpeg: false,
        encoders: ENCODERS.to_owned(),
        hwaccels: "Hardware acceleration methods:\nvideotoolbox\ncuda\nqsv\nvaapi\nd3d11va\n"
            .to_owned(),
        filters: "Filters:\n  ------\n ... tonemap V->V x\n .S. zscale V->V y\n".to_owned(),
        hardware_works: Vec::new(),
        ffmpeg_missing: false,
        ffprobe_missing: false,
        storage: tempfile::tempdir().expect("temp"),
        settings: HashMap::new(),
        versions: HashMap::new(),
        files: HashMap::new(),
        redirects: HashMap::new(),
        requests: Vec::new(),
        log: Vec::new(),
        streams: HashMap::new(),
        closed: Vec::new(),
        timings: Vec::new(),
        live,
        live_tx,
        killers: HashMap::new(),
        scripted: HashMap::new(),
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
    ready_with(config, None).await
}

pub async fn ready_with(config: Config, pins: Option<&'static [bloom_core::ffmpeg::Pin]>) -> Host {
    let (mut host, _task) = start_with(config, pins);
    host.request("initialize", Some(initialize_params())).await;
    host.send(handshake::initialized()).await;
    host
}
