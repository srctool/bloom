// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Bloom contributors

//! The sidecar on plugin API v0: it accepts the host's handshake and shuts down cleanly. These
//! tests play the host over an in-memory pipe, as Croft's SDK tests do.

use std::time::Duration;

use croft_protocol::codec::MessageCodec;
use croft_protocol::handshake::{self, IdRef, InitializeParams, SproutInfo};
use croft_protocol::{Message, Request, Response};
use futures_util::{SinkExt, StreamExt};
use serde_json::{Value, json};
use srctool_sprout::{Exit, SproutError};
use tokio::io::{DuplexStream, ReadHalf, WriteHalf, duplex, split};
use tokio::task::JoinHandle;
use tokio_util::codec::{FramedRead, FramedWrite};

struct Host {
    input: FramedRead<ReadHalf<DuplexStream>, MessageCodec>,
    output: FramedWrite<WriteHalf<DuplexStream>, MessageCodec>,
    next_id: i64,
}

impl Host {
    async fn send(&mut self, message: impl Into<Message>) {
        self.output.send(message.into()).await.expect("send");
    }

    async fn request(&mut self, method: &str, params: Option<Value>) -> Response {
        self.next_id += 1;
        self.send(Request::new(self.next_id, method, params)).await;
        loop {
            let next = tokio::time::timeout(Duration::from_secs(5), self.input.next())
                .await
                .expect("the sidecar answers in time");
            if let Message::Response(response) =
                next.expect("open").expect("framing").expect("message")
            {
                return response;
            }
        }
    }
}

fn start() -> (Host, JoinHandle<Result<Exit, SproutError>>) {
    let (host_io, sidecar_io) = duplex(64 * 1024);
    let (read, write) = split(sidecar_io);
    let task = tokio::spawn(bloom_sidecar::sprout().serve(read, write));
    let (read, write) = split(host_io);
    let host = Host {
        input: FramedRead::new(read, MessageCodec::default()),
        output: FramedWrite::new(write, MessageCodec::default()),
        next_id: 0,
    };
    (host, task)
}

fn initialize_params() -> Value {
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

#[test]
fn api_range_in_the_manifest_accepts_the_sdks_plugin_api() {
    handshake::check_api_range(bloom_core::API, &croft_protocol::api_version())
        .expect("sprout.toml's `api` covers the SDK's plugin API version");
}

#[tokio::test]
async fn the_sidecar_answers_the_handshake_and_shuts_down_cleanly() {
    let (mut host, task) = start();

    let init = host.request("initialize", Some(initialize_params())).await;
    assert_eq!(init.outcome, Ok(json!({ "capabilities": {} })));
    host.send(handshake::initialized()).await;

    let shutdown = host.request("shutdown", None).await;
    assert_eq!(shutdown.outcome, Ok(Value::Null));
    host.send(handshake::exit()).await;

    let exit = task.await.expect("joins").expect("ok");
    assert_eq!(exit, Exit::Clean);
    assert_eq!(exit.code(), 0);
}

/// Views reach the sidecar as commands: `sprout.toml` declares them and the host passes each
/// call on as `commands.execute`.
#[tokio::test]
async fn the_sidecar_answers_the_commands_the_host_passes_on() {
    let (mut host, _task) = start();
    host.request("initialize", Some(initialize_params())).await;
    host.send(handshake::initialized()).await;

    for (command, code, text) in [
        ("bloom.open", -32004, "bloom.open"),
        ("bloom.nothing", -32601, "bloom.nothing"),
    ] {
        let response = host
            .request("commands.execute", Some(json!({ "id": command })))
            .await;
        let error = response.outcome.expect_err(command);
        let wire = serde_json::to_value(&error).expect("json");
        assert_eq!(wire["code"], json!(code), "{command}");
        assert!(error.to_string().contains(text), "{error}");
    }
}

#[test]
fn the_manifest_declares_every_command_the_sidecar_serves() {
    let manifest = include_str!("../../../sprout.toml");
    for command in bloom_sidecar::COMMANDS {
        let declared = format!("[[contributes.commands]]\nid = \"{command}\"\n");
        assert!(
            manifest.replace("\r\n", "\n").contains(&declared),
            "{command}"
        );
    }
}
