// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Bloom contributors

//! Walker tests: the Development note's "Walking" row (symlink loops, unreadable folders,
//! 100k files, `.gitignore` on and off) and FR-1's detection on disk.

#![allow(clippy::unwrap_used)] // helpers outside #[test] functions

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use bloom_core::walk::{MediaKind, WalkError, WalkEvent, WalkOptions, walk, walk_with};

const PNG: &[u8] = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR";
const JPEG: &[u8] = b"\xff\xd8\xff\xe0\0\x10JFIF\0";

fn write(root: &Path, rel: &str, bytes: &[u8]) {
    let path = root.join(rel);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, bytes).unwrap();
}

/// Two MPEG-TS packets: the sync byte 0x47 every 188 bytes.
fn mpeg_ts() -> Vec<u8> {
    let mut bytes = vec![0u8; 376];
    bytes[0] = 0x47;
    bytes[188] = 0x47;
    bytes
}

/// Media found under `root`, as `relative path → kind`, with `/` separators on every OS.
fn found(root: &Path, options: &WalkOptions) -> BTreeMap<String, MediaKind> {
    let result = walk(root, options).unwrap();
    result
        .files
        .iter()
        .map(|f| (rel(root, &f.path), f.kind))
        .collect()
}

fn rel(root: &Path, path: &Path) -> String {
    path.strip_prefix(root)
        .unwrap()
        .components()
        .map(|c| c.as_os_str().to_string_lossy().into_owned())
        .collect::<Vec<_>>()
        .join("/")
}

/// A folder exercising every detection path of FR-1.
fn sample_project() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    // Known media extensions are trusted without reading (empty files on purpose).
    write(root, "photo.jpg", b"");
    write(root, "Shot.PNG", b"");
    write(root, "clips/intro.mp4", b"");
    write(root, "clips/deep/raw/IMG_0001.CR3", b"");
    write(root, "music/song.flac", b"");
    // Known non-media extensions are skipped without reading, even with a media header.
    write(root, "notes.txt", JPEG);
    write(root, "src/main.rs", PNG);
    // No or unknown extension: sniffed.
    write(root, "downloads/picture", PNG);
    write(root, "downloads/blob.bin2", JPEG);
    write(root, "downloads/README", b"# not media\n");
    // `.ts` is ambiguous (TypeScript or MPEG-TS): sniffed.
    write(root, "clips/broadcast.ts", &mpeg_ts());
    write(root, "web/app.ts", b"export const x = 1;\n");
    dir
}

#[test]
fn fr1_finds_media_by_extension_and_by_header() {
    let dir = sample_project();
    let got = found(dir.path(), &WalkOptions::default());
    let want: BTreeMap<String, MediaKind> = [
        ("photo.jpg", MediaKind::Image),
        ("Shot.PNG", MediaKind::Image),
        ("clips/intro.mp4", MediaKind::Video),
        ("clips/deep/raw/IMG_0001.CR3", MediaKind::Image),
        ("music/song.flac", MediaKind::Audio),
        ("downloads/picture", MediaKind::Image),
        ("downloads/blob.bin2", MediaKind::Image),
        ("clips/broadcast.ts", MediaKind::Video),
    ]
    .into_iter()
    .map(|(k, v)| (k.to_owned(), v))
    .collect();
    assert_eq!(got, want);
}

#[test]
fn fr1_reports_size_and_modified_time() {
    let dir = tempfile::tempdir().unwrap();
    write(dir.path(), "a.png", PNG);
    let result = walk(dir.path(), &WalkOptions::default()).unwrap();
    assert_eq!(result.files.len(), 1);
    assert_eq!(result.files[0].size, PNG.len() as u64);
    assert!(result.files[0].modified.is_some());
}

#[test]
fn fr1_gitignore_on_and_off() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    write(root, ".gitignore", b"build/\n*.tmp.png\n");
    write(root, "keep.png", b"");
    write(root, "build/out.png", b"");
    write(root, "scratch.tmp.png", b"");

    let on = found(root, &WalkOptions::default());
    assert_eq!(on.keys().collect::<Vec<_>>(), ["keep.png"]);

    let off = found(
        root,
        &WalkOptions {
            follow_gitignore: false,
            ..WalkOptions::default()
        },
    );
    assert_eq!(
        off.keys().collect::<Vec<_>>(),
        ["build/out.png", "keep.png", "scratch.tmp.png"]
    );
}

#[test]
fn fr1_hidden_files_by_setting_and_git_folder_never() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    write(root, "seen.png", b"");
    write(root, ".hidden.png", b"");
    write(root, ".cache/thumb.png", b"");
    write(root, ".git/objects/blob.png", b"");

    let default = found(root, &WalkOptions::default());
    assert_eq!(default.keys().collect::<Vec<_>>(), ["seen.png"]);

    let with_hidden = found(
        root,
        &WalkOptions {
            include_hidden: true,
            ..WalkOptions::default()
        },
    );
    assert_eq!(
        with_hidden.keys().collect::<Vec<_>>(),
        [".cache/thumb.png", ".hidden.png", "seen.png"]
    );
}

#[test]
fn fr1_root_must_be_a_folder() {
    let dir = tempfile::tempdir().unwrap();
    write(dir.path(), "a.png", b"");
    assert!(matches!(
        walk(&dir.path().join("a.png"), &WalkOptions::default()),
        Err(WalkError::NotAFolder { .. })
    ));
    assert!(matches!(
        walk(&dir.path().join("missing"), &WalkOptions::default()),
        Err(WalkError::Root { .. })
    ));
}

#[cfg(unix)]
#[test]
fn fr1_symlink_loop_is_reported_and_the_walk_finishes() {
    use bloom_core::walk::WalkIssue;
    use std::os::unix::fs::symlink;
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    write(root, "a/one.png", b"");
    write(root, "a/b/two.png", b"");
    symlink(root.join("a"), root.join("a/b/back")).unwrap();

    // Following links: the loop is detected, reported, and not walked again.
    let options = WalkOptions {
        follow_links: true,
        ..WalkOptions::default()
    };
    let result = walk(root, &options).unwrap();
    let names: Vec<String> = result.files.iter().map(|f| rel(root, &f.path)).collect();
    assert_eq!(names.len(), 2, "each file once: {names:?}");
    assert!(
        result
            .issues
            .iter()
            .any(|i| matches!(i, WalkIssue::SymlinkLoop { .. })),
        "{:?}",
        result.issues
    );

    // Not following links (the default): the link is skipped, nothing to report.
    let result = walk(root, &WalkOptions::default()).unwrap();
    assert_eq!(result.files.len(), 2);
    assert!(result.issues.is_empty(), "{:?}", result.issues);
}

#[cfg(unix)]
#[test]
fn fr1_unreadable_folder_is_reported_not_fatal() {
    use bloom_core::walk::WalkIssue;
    use std::os::unix::fs::PermissionsExt;
    use std::path::PathBuf;
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    write(root, "open/fine.png", b"");
    write(root, "locked/secret.png", b"");
    let locked: PathBuf = root.join("locked");
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o000)).unwrap();
    if fs::read_dir(&locked).is_ok() {
        // Running as root (some containers): permissions aren't enforced.
        fs::set_permissions(&locked, fs::Permissions::from_mode(0o755)).unwrap();
        eprintln!("skipped: permissions aren't enforced for this user");
        return;
    }

    let result = walk(root, &WalkOptions::default());
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o755)).unwrap();
    let result = result.unwrap();

    let names: Vec<String> = result.files.iter().map(|f| rel(root, &f.path)).collect();
    assert_eq!(names, ["open/fine.png"]);
    assert_eq!(
        result.issues,
        [WalkIssue::PermissionDenied { path: locked }],
        "the section shows bloom-walk-permission-denied"
    );
}

/// 100k files: slow to create, so it runs in the nightly job (M0-5) with `--include-ignored`.
#[test]
#[ignore = "100k files; run with --include-ignored (nightly)"]
fn fr1_walks_100k_files() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    for folder in 0..100 {
        let path = root.join(format!("f{folder:03}"));
        fs::create_dir(&path).unwrap();
        for file in 0..1000 {
            // Half media by extension, a quarter sniffed, a quarter skipped.
            let (name, bytes): (String, &[u8]) = match file % 4 {
                0 | 1 => (format!("img{file}.jpg"), b""),
                2 => (format!("blob{file}"), PNG),
                _ => (format!("note{file}.txt"), b""),
            };
            fs::write(path.join(name), bytes).unwrap();
        }
    }
    let start = std::time::Instant::now();
    let result = walk(root, &WalkOptions::default()).unwrap();
    eprintln!("walked 100,000 files in {:?}", start.elapsed());
    assert_eq!(result.files.len(), 75_000);
    assert!(result.issues.is_empty());
}

/// #110: the first screen is the open folder's own files, so they come before any subfolder's,
/// whatever order the file system lists them in, and nothing is reported twice.
#[test]
fn fr6_the_open_folders_own_files_come_before_its_subfolders() {
    let dir = tempfile::tempdir().unwrap();
    for folder in ["a", "b", "c"] {
        for n in 0..5 {
            write(dir.path(), &format!("{folder}/deep{n}.jpg"), JPEG);
        }
    }
    write(dir.path(), "a/b/nested.png", PNG);
    for n in 0..5 {
        write(dir.path(), &format!("zz{n}.png"), PNG);
    }
    let mut order = Vec::new();
    walk_with(dir.path(), &WalkOptions::default(), |event| {
        if let WalkEvent::File(file) = event {
            order.push(rel(dir.path(), &file.path));
        }
        std::ops::ControlFlow::Continue(())
    })
    .unwrap();
    assert_eq!(order.len(), 21, "every file once: {order:?}");
    assert!(
        order[..5].iter().all(|path| !path.contains('/')),
        "the root's files first: {order:?}"
    );
    let mut unique = order.clone();
    unique.sort();
    unique.dedup();
    assert_eq!(unique.len(), order.len());
}
