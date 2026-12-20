// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Bloom contributors

//! Times the walk of a large folder (#110): when the open folder's own files are all known (the
//! first screen) and when the whole subtree is. `cargo run --release -p bloom-core --example
//! walk_timing -- [files] [root files]`. The files are empty with media extensions, which the
//! walk trusts without opening them, so only the walk itself is measured.

use std::error::Error;
use std::fs::{self, File};
use std::ops::ControlFlow;
use std::path::Path;
use std::time::Instant;

use bloom_core::walk::{WalkEvent, WalkOptions, walk_with};

const PER_FOLDER: usize = 100;

fn build(root: &Path, files: usize, root_files: usize) -> Result<(), Box<dyn Error>> {
    // The folders sort before the root's own files, so a walk in file-system order meets them first.
    for index in 0..files {
        let folder = root.join(format!("a{:04}", index / PER_FOLDER));
        if index % PER_FOLDER == 0 {
            fs::create_dir_all(&folder)?;
        }
        File::create(folder.join(format!("img{}.jpg", index % PER_FOLDER)))?;
    }
    for index in 0..root_files {
        File::create(root.join(format!("zz{index}.png")))?;
    }
    Ok(())
}

fn main() -> Result<(), Box<dyn Error>> {
    let mut args = std::env::args().skip(1);
    let files: usize = args.next().map_or(Ok(50_000), |a| a.parse())?;
    let root_files: usize = args.next().map_or(Ok(200), |a| a.parse())?;
    let dir = std::env::temp_dir().join(format!("bloom-walk-timing-{}", std::process::id()));
    build(&dir, files, root_files)?;

    let start = Instant::now();
    let (mut seen, mut first, mut screen) = (0usize, None, None);
    let mut at_root = 0usize;
    walk_with(&dir, &WalkOptions::default(), |event| {
        if let WalkEvent::File(file) = event {
            seen += 1;
            first.get_or_insert_with(|| start.elapsed());
            if file.path.parent() == Some(dir.as_path()) {
                at_root += 1;
                if at_root == root_files {
                    screen = Some(start.elapsed());
                }
            }
        }
        ControlFlow::Continue(())
    })?;
    let whole = start.elapsed();
    println!(
        "{seen} files: first file {:?}, the open folder's {root_files} files all known {:?}, whole walk {:?}",
        first.unwrap_or_default(),
        screen.unwrap_or_default(),
        whole
    );
    fs::remove_dir_all(&dir)?;
    Ok(())
}
