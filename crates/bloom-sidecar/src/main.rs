// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Bloom contributors

//! Runs Bloom's sidecar on stdin and stdout and exits with the plugin API's exit code.

#[tokio::main(flavor = "current_thread")]
async fn main() {
    let config = bloom_sidecar::Config {
        project: std::env::var_os("BLOOM_DEV_PROJECT").map(Into::into),
    };
    match bloom_sidecar::sprout(config).run_stdio().await {
        Ok(exit) => std::process::exit(exit.code()),
        Err(error) => {
            eprintln!("bloom-sidecar: {error}");
            std::process::exit(2);
        }
    }
}
