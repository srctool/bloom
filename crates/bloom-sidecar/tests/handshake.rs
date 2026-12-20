// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Bloom contributors

//! The sidecar on plugin API v0: it accepts the host's handshake, shuts down cleanly and serves
//! only the commands the manifest declares.

mod common;

use bloom_sidecar::Config;
use common::{initialize_params, ready, start};
use croft_protocol::handshake;
use serde_json::{Value, json};
use srctool_sprout::Exit;

#[test]
fn api_range_in_the_manifest_accepts_the_sdks_plugin_api() {
    handshake::check_api_range(bloom_core::API, &croft_protocol::api_version())
        .expect("sprout.toml's `api` covers the SDK's plugin API version");
}

#[tokio::test]
async fn the_sidecar_answers_the_handshake_and_shuts_down_cleanly() {
    let (mut host, task) = start(Config::default());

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

#[tokio::test]
async fn a_command_the_sidecar_does_not_serve_is_not_found() {
    let mut host = ready(Config::default()).await;
    let error = host
        .execute("bloom.nothing", json!({}))
        .await
        .outcome
        .expect_err("unknown");
    assert_eq!(
        serde_json::to_value(&error).expect("json")["code"],
        json!(-32601)
    );
}

#[test]
fn the_manifest_declares_every_command_the_sidecar_serves() {
    let manifest = include_str!("../../../sprout.toml").replace("\r\n", "\n");
    for command in bloom_sidecar::COMMANDS {
        let declared = format!("[[contributes.commands]]\nid = \"{command}\"\n");
        assert!(manifest.contains(&declared), "{command}");
    }
}
