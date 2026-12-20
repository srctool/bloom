// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Bloom contributors

//! Cache tests: the Development note's "Cache" row (invalidation on change, size bound,
//! concurrent requests for the same item) and NFR-3 (outside the project, bounded, LRU,
//! reused across restarts).

#![allow(clippy::unwrap_used)] // helpers outside #[test] functions

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Barrier};
use std::time::{Duration, SystemTime};

use bloom_core::cache::{Cache, CacheKey, DEFAULT_MAX_BYTES};
use bloom_core::thumbs::{ThumbError, ThumbSize, cached};

const T0: SystemTime = SystemTime::UNIX_EPOCH;

fn key(name: &str) -> CacheKey {
    CacheKey::new(Path::new(name), 10, Some(T0), 3)
}

/// Looks `name` up, making `len` bytes on a miss. Returns whether it had to make them.
fn get(cache: &Cache, name: &str, len: usize) -> bool {
    let mut made = false;
    let bytes = cache
        .get_or_make(&key(name), || {
            made = true;
            Ok::<_, ThumbError>(vec![name.as_bytes()[0]; len])
        })
        .unwrap();
    assert_eq!(*bytes, vec![name.as_bytes()[0]; len]);
    made
}

fn files(dir: &Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            found.extend(files(&path));
        } else {
            found.push(path);
        }
    }
    found
}

#[test]
fn nfr3_default_bound_is_one_gib() {
    assert_eq!(DEFAULT_MAX_BYTES, 1 << 30);
}

#[test]
fn nfr3_a_hit_is_not_made_again_even_after_a_restart() {
    let dir = tempfile::tempdir().unwrap();
    let cache = Cache::open(dir.path(), 1000).unwrap();
    assert!(get(&cache, "a", 100));
    assert!(!get(&cache, "a", 100));
    drop(cache);
    let reopened = Cache::open(dir.path(), 1000).unwrap();
    assert_eq!(reopened.size(), 100);
    assert!(!get(&reopened, "a", 100));
}

#[test]
fn nfr3_a_changed_path_size_mtime_or_thumb_size_is_a_new_key() {
    let base = CacheKey::new(Path::new("a/b.png"), 10, Some(T0), 3);
    assert_eq!(base, CacheKey::new(Path::new("a/b.png"), 10, Some(T0), 3));
    // Windows keeps times in 100 ns steps, so "1 ns later" would be the same time there.
    let later = T0 + Duration::from_micros(1);
    for other in [
        CacheKey::new(Path::new("a/c.png"), 10, Some(T0), 3),
        CacheKey::new(Path::new("a/b.png"), 11, Some(T0), 3),
        CacheKey::new(Path::new("a/b.png"), 10, Some(later), 3),
        CacheKey::new(Path::new("a/b.png"), 10, None, 3),
        CacheKey::new(Path::new("a/b.png"), 10, Some(T0), 4),
    ] {
        assert_ne!(base, other);
    }
}

#[test]
fn nfr3_the_bound_holds_and_the_least_recently_used_goes_first() {
    let dir = tempfile::tempdir().unwrap();
    let cache = Cache::open(dir.path(), 300).unwrap();
    get(&cache, "a", 100);
    get(&cache, "b", 100);
    get(&cache, "c", 100);
    assert!(!get(&cache, "a", 100), "using `a` makes `b` the oldest");
    get(&cache, "d", 100);
    assert_eq!(cache.size(), 300);
    assert_eq!(files(dir.path()).len(), 3);
    assert!(!get(&cache, "a", 100));
    assert!(!get(&cache, "c", 100));
    assert!(!get(&cache, "d", 100));
    assert!(get(&cache, "b", 100), "`b` was evicted");
    assert!(cache.size() <= 300);
}

#[test]
fn nfr3_use_order_and_a_smaller_bound_survive_a_restart() {
    let dir = tempfile::tempdir().unwrap();
    let cache = Cache::open(dir.path(), 1000).unwrap();
    for name in ["a", "b", "c"] {
        get(&cache, name, 100);
        // File times order the entries after a restart.
        std::thread::sleep(Duration::from_millis(30));
    }
    get(&cache, "a", 100);
    drop(cache);
    let smaller = Cache::open(dir.path(), 200).unwrap();
    assert_eq!(smaller.size(), 200);
    assert!(!get(&smaller, "a", 100));
    assert!(!get(&smaller, "c", 100));
    assert!(get(&smaller, "b", 100));
}

#[test]
fn nfr3_an_item_larger_than_the_bound_is_returned_but_not_kept() {
    let dir = tempfile::tempdir().unwrap();
    let cache = Cache::open(dir.path(), 100).unwrap();
    get(&cache, "a", 50);
    assert!(get(&cache, "b", 101));
    assert!(get(&cache, "b", 101));
    assert!(!get(&cache, "a", 50), "nothing was evicted for it");
}

#[test]
fn nfr3_files_that_are_not_the_caches_are_never_touched() {
    let dir = tempfile::tempdir().unwrap();
    let mine = dir.path().join("notes.txt");
    let nested = dir.path().join("ab").join("photo.webp");
    std::fs::create_dir(nested.parent().unwrap()).unwrap();
    std::fs::write(&mine, vec![0; 500]).unwrap();
    std::fs::write(&nested, vec![0; 500]).unwrap();
    let cache = Cache::open(dir.path(), 100).unwrap();
    assert_eq!(cache.size(), 0);
    get(&cache, "a", 80);
    get(&cache, "b", 80);
    assert!(mine.exists() && nested.exists());
}

#[test]
fn nfr3_a_deleted_entry_is_made_again() {
    let dir = tempfile::tempdir().unwrap();
    let cache = Cache::open(dir.path(), 1000).unwrap();
    get(&cache, "a", 100);
    for file in files(dir.path()) {
        std::fs::remove_file(file).unwrap();
    }
    assert!(get(&cache, "a", 100));
    assert_eq!(cache.size(), 100);
}

#[test]
fn nfr3_concurrent_requests_for_one_item_share_the_work() {
    let dir = tempfile::tempdir().unwrap();
    let cache = Cache::open(dir.path(), 1000).unwrap();
    let made = AtomicUsize::new(0);
    let start = Barrier::new(8);
    let results: Vec<Result<Arc<Vec<u8>>, ThumbError>> = std::thread::scope(|scope| {
        let threads: Vec<_> = (0..8)
            .map(|_| {
                scope.spawn(|| {
                    start.wait();
                    cache.get_or_make(&key("a"), || {
                        made.fetch_add(1, Ordering::SeqCst);
                        std::thread::sleep(Duration::from_millis(200));
                        Ok(vec![1, 2, 3])
                    })
                })
            })
            .collect();
        threads.into_iter().map(|t| t.join().unwrap()).collect()
    });
    assert_eq!(made.load(Ordering::SeqCst), 1);
    assert!(results.iter().all(|r| **r.as_ref().unwrap() == [1, 2, 3]));
}

#[test]
fn nfr3_a_failure_is_not_cached() {
    let dir = tempfile::tempdir().unwrap();
    let cache = Cache::open(dir.path(), 1000).unwrap();
    let failed = cache.get_or_make(&key("a"), || {
        Err(ThumbError::Decode {
            reason: "bad".into(),
        })
    });
    assert!(failed.is_err());
    assert!(get(&cache, "a", 10));
}

#[test]
fn nfr3_thumbnails_are_cached_until_the_file_changes() {
    let project = tempfile::tempdir().unwrap();
    let store = tempfile::tempdir().unwrap();
    let cache = Cache::open(store.path(), DEFAULT_MAX_BYTES).unwrap();
    let path = project.path().join("a.png");
    image::RgbImage::new(300, 200).save(&path).unwrap();

    let first = cached(&cache, &path, ThumbSize::XS).unwrap();
    assert_eq!(cached(&cache, &path, ThumbSize::XS).unwrap(), first);
    assert_eq!(files(store.path()).len(), 1);

    image::RgbImage::new(200, 300).save(&path).unwrap();
    // Make sure the modified time moves even on a coarse file system.
    std::fs::File::options()
        .write(true)
        .open(&path)
        .unwrap()
        .set_modified(SystemTime::now() + Duration::from_secs(5))
        .unwrap();
    assert_ne!(cached(&cache, &path, ThumbSize::XS).unwrap(), first);
    assert_eq!(files(store.path()).len(), 2);
    assert_eq!(
        files(project.path()),
        [path],
        "nothing is written into the project"
    );
}
