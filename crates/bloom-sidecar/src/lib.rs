// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Bloom contributors

//! Bloom's sidecar: answers JSON-RPC from Croft over stdio through the `srctool-sprout` SDK and
//! calls `bloom-core`. Methods: `docs/design/03 - Protocol.md`.
//!
//! Plugin API v0 doesn't define how a view calls its own sidecar. Until it does, each method is a
//! command declared in `sprout.toml`, which the host passes on as `commands.execute`.

use croft_protocol::generated::CommandsExecuteParams;
use croft_protocol::{ErrorCode, RpcError};
use serde_json::Value;
use srctool_sprout::{Context, Sprout};

/// The methods the sidecar serves, each declared under `[[contributes.commands]]`.
pub const COMMANDS: &[&str] = &["bloom.open"];

/// The sidecar with every method Bloom serves. A function, not `main`, so tests can serve it
/// over an in-memory pipe.
pub fn sprout() -> Sprout {
    Sprout::new().method("commands.execute", execute)
}

async fn execute(_ctx: Context, params: CommandsExecuteParams) -> Result<Value, RpcError> {
    let command: &str = &params.id;
    // `bloom.open` is declared already, because the system action names it; it does its work
    // from M1-1 on.
    let code = if COMMANDS.contains(&command) {
        ErrorCode::NotAvailable
    } else {
        ErrorCode::MethodNotFound
    };
    Err(RpcError::with_message(
        code,
        format!("Bloom doesn't serve {command} yet."),
    ))
}
