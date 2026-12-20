// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Bloom contributors

//! The thumbnail cache (BL-1, NFR-3): outside the project, bounded, least recently used first
//! out, reused across restarts.
//!
//! An entry's key is a hash of the source's path, size and modified time, so a changed file gets
//! a new entry and the old one ages out. Entries are files named `ab/<64 hex>.webp`; a file's
//! modified time records when it was last used, which keeps the order across restarts without an
//! index file that could go stale. Only files with that shape are ever counted or deleted.

use std::collections::{BTreeMap, HashMap};
use std::fs::{self, File};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::SystemTime;

use sha2::{Digest, Sha256};

/// The default size bound (NFR-3: 1 GB).
pub const DEFAULT_MAX_BYTES: u64 = 1 << 30;
/// Part of every key; raise it when thumbnails would come out differently.
const FORMAT_VERSION: u8 = 1;

/// Identifies one thumbnail of one version of one file.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct CacheKey(String);

impl CacheKey {
    pub fn new(path: &Path, len: u64, modified: Option<SystemTime>, variant: u8) -> Self {
        let mut hash = Sha256::new();
        hash.update([FORMAT_VERSION, variant]);
        hash.update(len.to_le_bytes());
        // A time before 1970 or an unknown one is marked apart from "exactly 1970".
        match modified.and_then(|t| t.duration_since(SystemTime::UNIX_EPOCH).ok()) {
            Some(since) => {
                hash.update([1]);
                hash.update(since.as_nanos().to_le_bytes());
            }
            None => hash.update([0]),
        }
        hash.update(path.as_os_str().as_encoded_bytes());
        Self(
            hash.finalize()
                .iter()
                .map(|byte| format!("{byte:02x}"))
                .collect(),
        )
    }

    /// The key an entry file stands for, if the path has the shape the cache writes.
    fn from_file(path: &Path) -> Option<Self> {
        let name = path.file_name()?.to_str()?.strip_suffix(".webp")?;
        let folder = path.parent()?.file_name()?.to_str()?;
        let hex = name.len() == 64 && name.bytes().all(|b| b.is_ascii_hexdigit());
        (hex && name.starts_with(folder) && folder.len() == 2).then(|| Self(name.to_owned()))
    }

    fn file(&self, root: &Path) -> PathBuf {
        root.join(&self.0[..2]).join(format!("{}.webp", self.0))
    }
}

#[derive(Default)]
struct Index {
    /// Key → (bytes, position in `order`).
    entries: HashMap<CacheKey, (u64, u64)>,
    /// Oldest use first.
    order: BTreeMap<u64, CacheKey>,
    next: u64,
    bytes: u64,
}

impl Index {
    /// Records `key` as the most recently used.
    fn insert(&mut self, key: CacheKey, len: u64) {
        self.remove(&key);
        self.next += 1;
        self.order.insert(self.next, key.clone());
        self.entries.insert(key, (len, self.next));
        self.bytes += len;
    }

    fn remove(&mut self, key: &CacheKey) {
        if let Some((len, position)) = self.entries.remove(key) {
            self.order.remove(&position);
            self.bytes -= len;
        }
    }

    /// Deletes the oldest entries until the cache fits in `max_bytes`.
    fn evict(&mut self, root: &Path, max_bytes: u64) {
        while self.bytes > max_bytes {
            let Some(key) = self.order.values().next().cloned() else {
                return;
            };
            // If the file can't be deleted it's dropped from the count anyway, or eviction
            // would spin on it; the next start counts it again.
            let _ = fs::remove_file(key.file(root));
            self.remove(&key);
        }
    }
}

type Shared<E> = Arc<OnceLock<Result<Arc<Vec<u8>>, E>>>;

/// A bounded, on-disk cache. Share it between threads by reference.
pub struct Cache {
    root: PathBuf,
    max_bytes: u64,
    index: Mutex<Index>,
    /// Work in progress, so requests for one item share it. Type-erased because the error type
    /// belongs to the caller.
    running: Mutex<HashMap<CacheKey, Arc<dyn std::any::Any + Send + Sync>>>,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    // Every update leaves the maps consistent, so a poisoned lock is still usable.
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Cache {
    /// Opens the cache in `root` (the sprout's cache folder, never the project), creating it.
    pub fn open(root: &Path, max_bytes: u64) -> io::Result<Self> {
        fs::create_dir_all(root)?;
        let mut found = Vec::new();
        for folder in fs::read_dir(root)?.flatten() {
            if !folder.file_type().is_ok_and(|t| t.is_dir()) {
                continue;
            }
            for file in fs::read_dir(folder.path()).into_iter().flatten().flatten() {
                let path = file.path();
                if path.extension().is_some_and(|e| e == "tmp") {
                    // Left by a crash in the middle of a write.
                    if is_temporary(&path) {
                        let _ = fs::remove_file(&path);
                    }
                    continue;
                }
                if let (Some(key), Ok(meta)) = (CacheKey::from_file(&path), file.metadata()) {
                    let used = meta.modified().unwrap_or(SystemTime::UNIX_EPOCH);
                    found.push((used, key, meta.len()));
                }
            }
        }
        found.sort_by_key(|(used, ..)| *used);
        let mut index = Index::default();
        for (_, key, len) in found {
            index.insert(key, len);
        }
        index.evict(root, max_bytes);
        Ok(Self {
            root: root.to_path_buf(),
            max_bytes,
            index: Mutex::new(index),
            running: Mutex::default(),
        })
    }

    /// Bytes the cached entries take.
    pub fn size(&self) -> u64 {
        lock(&self.index).bytes
    }

    /// Returns the entry for `key`, calling `make` if there's none. Callers asking for the same
    /// key at the same time wait for one `make` and share its result. Errors aren't cached.
    pub fn get_or_make<E>(
        &self,
        key: &CacheKey,
        make: impl FnOnce() -> Result<Vec<u8>, E>,
    ) -> Result<Arc<Vec<u8>>, E>
    where
        E: Clone + Send + Sync + 'static,
    {
        let slot: Shared<E> = {
            let mut running = lock(&self.running);
            let slot = running
                .entry(key.clone())
                .or_insert_with(|| Arc::new(OnceLock::<Result<Arc<Vec<u8>>, E>>::new()))
                .clone();
            // One key is only ever used with one error type; if not, don't share.
            slot.downcast().unwrap_or_default()
        };
        let result = slot
            .get_or_init(|| {
                if let Some(bytes) = self.read(key) {
                    return Ok(Arc::new(bytes));
                }
                let bytes = make()?;
                self.store(key, &bytes);
                Ok(Arc::new(bytes))
            })
            .clone();
        // Remove only our own slot: a later request may already have started another.
        let mut running = lock(&self.running);
        if running
            .get(key)
            .is_some_and(|current| std::ptr::addr_eq(Arc::as_ptr(current), Arc::as_ptr(&slot)))
        {
            running.remove(key);
        }
        drop(running);
        result
    }

    fn read(&self, key: &CacheKey) -> Option<Vec<u8>> {
        let path = key.file(&self.root);
        let Ok(bytes) = fs::read(&path) else {
            lock(&self.index).remove(key);
            return None;
        };
        lock(&self.index).insert(key.clone(), bytes.len() as u64);
        // Remembers the use across restarts; losing it only affects eviction order.
        if let Ok(file) = File::options().write(true).open(&path) {
            let _ = file.set_modified(SystemTime::now());
        }
        Some(bytes)
    }

    /// Keeps `bytes` if they fit. A full or read-only disk doesn't fail the request: the
    /// thumbnail was made, it just isn't remembered.
    fn store(&self, key: &CacheKey, bytes: &[u8]) {
        let len = bytes.len() as u64;
        if len > self.max_bytes || write_atomically(&key.file(&self.root), bytes).is_err() {
            return;
        }
        let mut index = lock(&self.index);
        index.insert(key.clone(), len);
        index.evict(&self.root, self.max_bytes);
    }
}

fn is_temporary(path: &Path) -> bool {
    path.file_name()
        .and_then(|name| name.to_str())
        .is_some_and(|name| name.starts_with("bloom-"))
}

/// Writes through a temporary file, so a reader never sees half an entry.
fn write_atomically(path: &Path, bytes: &[u8]) -> io::Result<()> {
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let folder = path.parent().ok_or(io::ErrorKind::InvalidInput)?;
    fs::create_dir_all(folder)?;
    let temporary = folder.join(format!(
        "bloom-{}-{}.tmp",
        std::process::id(),
        COUNTER.fetch_add(1, Ordering::Relaxed)
    ));
    let written = fs::write(&temporary, bytes).and_then(|()| fs::rename(&temporary, path));
    if written.is_err() {
        let _ = fs::remove_file(&temporary);
    }
    written
}
