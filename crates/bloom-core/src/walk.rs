// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Bloom contributors

//! Walks the root and detects media by extension and magic bytes (FR-1).
//!
//! Problems below the root (an unreadable folder, a symlink loop) don't stop the walk: they're
//! collected as [`WalkIssue`]s so the gallery can show a notice in that section
//! (`bloom-walk-permission-denied`). Only a root that can't be walked at all is an error.
//! Order is the file system's; sorting is `sort`'s job (FR-2, FR-3).

mod detect;

pub use detect::{ByExtension, MediaKind, SNIFF_LEN, by_extension, detect, sniff};

use std::fs::Metadata;
use std::io;
use std::ops::ControlFlow;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

/// The walk's settings (Settings › Bloom: include hidden, follow `.gitignore`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WalkOptions {
    /// Skip what `.gitignore` files (and `.git/info/exclude`, the global gitignore) exclude,
    /// whether or not the folder is a git repository.
    pub follow_gitignore: bool,
    /// Include hidden files and folders (dot-names, and the hidden attribute on Windows).
    /// `.git` is never walked.
    pub include_hidden: bool,
    /// Follow symbolic links. Off by default: a link can lead outside the project.
    pub follow_links: bool,
}

impl Default for WalkOptions {
    fn default() -> Self {
        Self {
            follow_gitignore: true,
            include_hidden: false,
            follow_links: false,
        }
    }
}

/// One media file found by the walk.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MediaFile {
    /// The root joined with the path below it.
    pub path: PathBuf,
    pub kind: MediaKind,
    pub size: u64,
    /// `None` where the platform doesn't report it.
    pub modified: Option<SystemTime>,
}

/// A problem below the root; the walk carries on past it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WalkIssue {
    /// A folder or file that can't be read (`bloom-walk-permission-denied`).
    PermissionDenied { path: PathBuf },
    /// A symbolic link back to one of its own ancestors; not walked twice.
    SymlinkLoop { ancestor: PathBuf, child: PathBuf },
    /// Any other I/O error, kept as text so issues stay comparable.
    Io {
        path: Option<PathBuf>,
        message: String,
    },
}

/// Everything the walk found.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Walk {
    pub files: Vec<MediaFile>,
    pub issues: Vec<WalkIssue>,
}

/// The root itself can't be walked.
#[derive(Debug, thiserror::Error)]
pub enum WalkError {
    #[error("can't open {path}: {source}")]
    Root { path: PathBuf, source: io::Error },
    #[error("{path} is not a folder")]
    NotAFolder { path: PathBuf },
}

/// What [`walk_with`] hands over, one at a time.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WalkEvent {
    File(MediaFile),
    Issue(WalkIssue),
}

/// Walks `root` and its subfolders and returns every media file in it.
pub fn walk(root: &Path, options: &WalkOptions) -> Result<Walk, WalkError> {
    let mut found = Walk::default();
    walk_with(root, options, |event| {
        match event {
            WalkEvent::File(file) => found.files.push(file),
            WalkEvent::Issue(issue) => found.issues.push(issue),
        }
        ControlFlow::Continue(())
    })?;
    Ok(found)
}

/// Like [`walk`], but hands each file and issue to `visit` as soon as it's found, so a large
/// folder shows up while the walk continues. Returning `Break` stops the walk.
pub fn walk_with(
    root: &Path,
    options: &WalkOptions,
    visit: impl FnMut(WalkEvent) -> ControlFlow<()>,
) -> Result<(), WalkError> {
    walk_changed(root, options, &[], visit)
}

/// Like [`walk_with`], for only what is at or below the paths in `changed` (all of it when there
/// are none). The same rules apply as to a whole walk, since it starts at the root and merely
/// doesn't descend elsewhere.
pub fn walk_changed(
    root: &Path,
    options: &WalkOptions,
    changed: &[PathBuf],
    mut visit: impl FnMut(WalkEvent) -> ControlFlow<()>,
) -> Result<(), WalkError> {
    let meta = std::fs::metadata(root).map_err(|source| WalkError::Root {
        path: root.to_path_buf(),
        source,
    })?;
    if !meta.is_dir() {
        return Err(WalkError::NotAFolder {
            path: root.to_path_buf(),
        });
    }

    let gitignore = options.follow_gitignore;
    let only = changed.to_vec();
    let walker = |max_depth: Option<usize>| {
        let only = only.clone();
        ignore::WalkBuilder::new(root)
            .max_depth(max_depth)
            .hidden(!options.include_hidden)
            .follow_links(options.follow_links)
            .git_ignore(gitignore)
            .git_exclude(gitignore)
            .git_global(gitignore)
            .parents(gitignore)
            // Bloom's setting is about `.gitignore`; ripgrep's own `.ignore` files aren't the
            // user's intent for a gallery.
            .ignore(false)
            // A plain folder (not a repository) with a `.gitignore` still means "skip these".
            .require_git(false)
            .filter_entry(move |entry| {
                let path = entry.path();
                entry.file_name() != ".git"
                    && (only.is_empty()
                        || only
                            .iter()
                            .any(|c| path.starts_with(c) || c.starts_with(path)))
            })
            .build()
    };

    // The first screen is the open folder's own files (#110), but the walk goes into a subfolder
    // as soon as it meets one, so on a big tree they would arrive last. A whole walk therefore
    // reads the root's own entries first, then walks everything again but those files. Errors
    // are left to the second pass, which reaches them too, so nothing is reported twice.
    let root_first = changed.is_empty();
    if root_first {
        for entry in walker(Some(1)).flatten() {
            if entry.depth() == 1
                && let Some(event) = media(&entry)
                && visit(event).is_break()
            {
                return Ok(());
            }
        }
    }
    for entry in walker(None) {
        let event = match entry {
            Ok(entry) => {
                if root_first && entry.depth() == 1 {
                    // Folders are walked here; the root's files were handed over above.
                    if entry.file_type().is_some_and(|t| t.is_file()) {
                        continue;
                    }
                }
                match media(&entry) {
                    Some(event) => event,
                    None => continue,
                }
            }
            Err(err) => WalkEvent::Issue(issue(err)),
        };
        if visit(event).is_break() {
            break;
        }
    }
    Ok(())
}

/// The event for one entry, if it's a media file or can't be read.
fn media(entry: &ignore::DirEntry) -> Option<WalkEvent> {
    // Without `follow_links`, a symlink's file type is "symlink", so links are skipped here.
    if !entry.file_type().is_some_and(|t| t.is_file()) {
        return None;
    }
    let path = entry.path();
    let kind = match detect(path) {
        Ok(kind) => kind?,
        Err(err) => {
            return Some(WalkEvent::Issue(io_issue(Some(path.to_path_buf()), &err)));
        }
    };
    let meta: Option<Metadata> = entry.metadata().ok();
    Some(WalkEvent::File(MediaFile {
        path: path.to_path_buf(),
        kind,
        size: meta.as_ref().map_or(0, Metadata::len),
        modified: meta.and_then(|m| m.modified().ok()),
    }))
}

/// Turns the `ignore` crate's nested error into a flat [`WalkIssue`].
fn issue(err: ignore::Error) -> WalkIssue {
    let mut path = None;
    let mut err = err;
    loop {
        match err {
            ignore::Error::WithPath {
                path: p,
                err: inner,
            } => {
                path.get_or_insert(p);
                err = *inner;
            }
            ignore::Error::WithDepth { err: inner, .. }
            | ignore::Error::WithLineNumber { err: inner, .. } => err = *inner,
            ignore::Error::Loop { ancestor, child } => {
                return WalkIssue::SymlinkLoop { ancestor, child };
            }
            ignore::Error::Io(io) => return io_issue(path, &io),
            other => {
                return WalkIssue::Io {
                    path,
                    message: other.to_string(),
                };
            }
        }
    }
}

fn io_issue(path: Option<PathBuf>, err: &io::Error) -> WalkIssue {
    match (err.kind(), path) {
        (io::ErrorKind::PermissionDenied, Some(path)) => WalkIssue::PermissionDenied { path },
        (_, path) => WalkIssue::Io {
            path,
            message: err.to_string(),
        },
    }
}
