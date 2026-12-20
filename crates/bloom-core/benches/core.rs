// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Bloom contributors

//! `cargo bench -p bloom-core`: the sort, walk and thumbnail timings behind NFR-1 and M0's
//! "10,000 thumbnails cached in under 60 s".
//!
//! The thumbnail part needs the large folder (`pnpm gen:large`, or `$BLOOM_BENCH_DIR`). It
//! reports and never fails on a slow machine: only the reference machine's numbers count.
//! A plain `main` rather than a benchmark framework: each step runs once and takes seconds.

use std::error::Error;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Instant;

use bloom_core::cache::{Cache, DEFAULT_MAX_BYTES};
use bloom_core::index::{Index, Query};
use bloom_core::sort::{FolderKey, NameKey};
use bloom_core::thumbs::{ThumbSize, cached};
use bloom_core::walk::{MediaFile, MediaKind, WalkOptions, walk};

/// The first screen of tiles.
const FIRST_SCREEN: usize = 60;
const SIZE: ThumbSize = ThumbSize::M;

fn sort_names() {
    let names: Vec<String> = (0..100_000_u32)
        .map(|i| {
            format!(
                "Photo {} edit-{}.jpg",
                i.wrapping_mul(7919) % 100_003,
                i % 7
            )
        })
        .collect();
    let start = Instant::now();
    let mut sorted: Vec<&String> = names.iter().collect();
    sorted.sort_by_cached_key(|name| NameKey::new(name));
    println!("sort 100,000 names:            {:.1?}", start.elapsed());
    std::hint::black_box(sorted);
}

/// A page and a position in a filtered view of 50,000 files (#111): one video in ten, spread over
/// 500 folders, so the filter has to pass many other files. The last page is the worst case.
fn filtered_pages() {
    let root = Path::new("/bench");
    let mut index = Index::new(root);
    let mut last = None;
    for n in 0..50_000_usize {
        let kind = if n % 10 == 9 {
            MediaKind::Video
        } else {
            MediaKind::Image
        };
        let ext = if kind == MediaKind::Video {
            "mp4"
        } else {
            "jpg"
        };
        let path = root.join(format!("f{:03}/file{:05}.{ext}", n / 100, n));
        if let Some(id) = index.insert(MediaFile {
            path,
            kind,
            size: 1,
            modified: None,
        }) {
            last = Some(id);
        }
    }
    let videos = Query::new(Some(MediaKind::Video), "");
    let total = index.len_matching(&videos);
    let start = Instant::now();
    let page = index.items_matching(&videos, total - 60, 60).len();
    println!(
        "last page of {total} videos in {} files ({page} items): {:.1?}",
        index.len(),
        start.elapsed()
    );
    let start = Instant::now();
    let at = last.and_then(|id| index.position_matching(&videos, &id));
    println!(
        "position of the last video ({at:?}):          {:.1?}",
        start.elapsed()
    );
    let named = Query::new(None, "file4");
    let start = Instant::now();
    let page = index.items_matching(&named, 0, 60).len() + index.len_matching(&named);
    println!(
        "name filter, first page and count ({page}):  {:.1?}",
        start.elapsed()
    );
    let start = Instant::now();
    let counted = index.sections_matching(&videos).len();
    println!(
        "sections and count of the filter ({counted}):  {:.1?}",
        start.elapsed()
    );
}

/// Walks the folder and puts the files in grid order.
fn ordered(root: &Path) -> Result<Vec<MediaFile>, Box<dyn Error>> {
    let mut files = walk(root, &WalkOptions::default())?.files;
    files.sort_by_cached_key(|file| {
        let relative = file.path.strip_prefix(root).unwrap_or(&file.path);
        let folder = FolderKey::new(relative.parent().unwrap_or(Path::new("")));
        let name = relative.file_name().unwrap_or_default().to_string_lossy();
        (folder, NameKey::new(&name))
    });
    Ok(files)
}

/// Thumbnails `files` on every core; returns how many failed.
fn thumbnail(cache: &Cache, files: &[MediaFile]) -> usize {
    let (next, failed) = (AtomicUsize::new(0), AtomicUsize::new(0));
    let threads = std::thread::available_parallelism().map_or(4, usize::from);
    std::thread::scope(|scope| {
        for _ in 0..threads {
            scope.spawn(|| {
                while let Some(file) = files.get(next.fetch_add(1, Ordering::Relaxed)) {
                    if cached(cache, &file.path, SIZE).is_err() {
                        failed.fetch_add(1, Ordering::Relaxed);
                    }
                }
            });
        }
    });
    failed.into_inner()
}

fn main() -> Result<(), Box<dyn Error>> {
    sort_names();
    filtered_pages();

    let root = std::env::var_os("BLOOM_BENCH_DIR").map_or_else(
        || PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/large"),
        PathBuf::from,
    );
    if !root.is_dir() {
        println!(
            "thumbnails skipped: no {} (run `pnpm gen:large`)",
            root.display()
        );
        return Ok(());
    }
    let store = tempfile::tempdir()?;
    let cache = Cache::open(store.path(), DEFAULT_MAX_BYTES)?;

    let start = Instant::now();
    let files = ordered(&root)?;
    println!(
        "walk and sort {} files:     {:.1?}",
        files.len(),
        start.elapsed()
    );
    let first = files.len().min(FIRST_SCREEN);
    let failed_first = thumbnail(&cache, &files[..first]);
    println!(
        "open to first {first} thumbnails:    {:.1?}  (NFR-1: 500 ms)",
        start.elapsed()
    );

    let failed = failed_first + thumbnail(&cache, &files[first..]);
    let cold = start.elapsed();
    println!(
        "all {} thumbnails, cold:    {cold:.1?}  (M0: 60 s)",
        files.len()
    );
    println!(
        "failed: {failed}; cache: {:.1} MB",
        cache.size() as f64 / 1e6
    );

    drop(cache);
    let start = Instant::now();
    let reopened = Cache::open(store.path(), DEFAULT_MAX_BYTES)?;
    println!("reopen the cache:              {:.1?}", start.elapsed());
    let start = Instant::now();
    thumbnail(&reopened, &files);
    println!(
        "all {} thumbnails, cached:  {:.1?}",
        files.len(),
        start.elapsed()
    );
    Ok(())
}
