// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Bloom contributors

//! The host's side of watching (FR-11): `fs.watch` for the open folder, and the paths its
//! `fs.changed` notices name.

use std::path::{Path, PathBuf};

use croft_protocol::RpcError;
use serde_json::{Value, json};
use srctool_sprout::Context;

use crate::media::active_project;

/// Asks to hear about everything below `folder`, a path below the project; the id ends it.
pub async fn start(ctx: &Context, folder: &str) -> Result<String, RpcError> {
    let project = active_project(ctx).await?;
    let uri = format!("croft://local/{project}/{folder}");
    let params = json!({ "uri": uri, "recursive": true });
    let answer: Value = ctx.client.call("fs.watch", &params).await?;
    Ok(answer["watchId"].as_str().unwrap_or_default().to_owned())
}

pub async fn stop(ctx: &Context, watch_id: &str) {
    // Nothing to do if the host has already forgotten it.
    let params = json!({ "watchId": watch_id });
    let _: Result<Value, RpcError> = ctx.client.call("fs.unwatch", &params).await;
}

/// Where the file a `croft://<device>/<project>/<path>` address names is on disk; `None` for an
/// address that tries to leave the project.
pub fn path(project: &Path, uri: &str) -> Option<PathBuf> {
    let below = uri.strip_prefix("croft://")?.splitn(3, '/').nth(2)?;
    let mut path = project.to_path_buf();
    for part in below.split('/').filter(|part| !part.is_empty()) {
        let mut components = Path::new(part).components();
        match (components.next(), components.next()) {
            (Some(std::path::Component::Normal(name)), None) => path.push(name),
            _ => return None,
        }
    }
    Some(path)
}

#[cfg(test)]
mod tests {
    use super::path;
    use std::path::Path;

    #[test]
    fn fr11_an_address_names_a_path_in_the_project() {
        let project = Path::new("project");
        for (uri, expected) in [
            ("croft://local/p1/a.png", Some("project/a.png")),
            (
                "croft://local/p1/in/a b#1.png",
                Some("project/in/a b#1.png"),
            ),
            ("croft://local/p1/", Some("project")),
            ("croft://local/p1/../secret", None),
            ("croft://local/p1/in/../../secret", None),
            ("file:///etc/passwd", None),
        ] {
            assert_eq!(path(project, uri), expected.map(Into::into), "{uri}");
        }
    }
}
