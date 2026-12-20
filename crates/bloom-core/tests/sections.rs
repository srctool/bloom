// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Bloom contributors

//! Sections (FR-2, AC-1): one per folder with media, with its path and count, in path order with
//! parents before children, and a notice on folders that can't be read.

#![allow(clippy::unwrap_used)] // helpers outside #[test] functions

use std::ops::ControlFlow;
use std::path::Path;

use bloom_core::index::{Index, Section};
use bloom_core::walk::{WalkEvent, WalkIssue, WalkOptions, walk_with};

fn write(root: &Path, relative: &str) {
    let path = root.join(relative);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, b"").unwrap();
}

/// Indexes a folder as the sidecar will: files and issues as the walk finds them.
fn open(root: &Path) -> Index {
    let mut index = Index::new(root);
    walk_with(root, &WalkOptions::default(), |event| {
        match event {
            WalkEvent::File(file) => {
                index.insert(file);
            }
            WalkEvent::Issue(issue) => index.record(&issue),
        }
        ControlFlow::Continue(())
    })
    .unwrap();
    index
}

/// `(path, count, unreadable)` of every section.
fn shape(index: &Index) -> Vec<(String, usize, bool)> {
    index
        .sections()
        .into_iter()
        .map(
            |Section {
                 path,
                 count,
                 unreadable,
             }| (path, count, unreadable),
        )
        .collect()
}

fn plain(sections: &[(&str, usize)]) -> Vec<(String, usize, bool)> {
    sections
        .iter()
        .map(|(path, count)| ((*path).to_owned(), *count, false))
        .collect()
}

#[test]
fn fr2_one_section_per_folder_with_media_parents_before_children() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    for file in [
        "cover.png",
        "art10/a.png",
        "art2/a.png",
        "art2/b.png",
        "art2/old/a.png",
        "deep/only/here/a.png",
        "notes/readme.txt",
    ] {
        write(root, file);
    }
    std::fs::create_dir(root.join("empty")).unwrap();

    let index = open(root);
    assert_eq!(
        shape(&index),
        plain(&[
            ("", 1),
            ("art2", 2),
            ("art2/old", 1),
            ("art10", 1),
            ("deep/only/here", 1),
        ]),
        "folders without media (empty, notes, deep, deep/only) get no section"
    );
}

#[test]
fn fr2_sections_follow_the_order_of_the_items() {
    let dir = tempfile::tempdir().unwrap();
    for file in [
        "b/2.png", "b/10.png", "B2/1.png", "a/z.png", "a/y.png", "x.png",
    ] {
        write(dir.path(), file);
    }
    let index = open(dir.path());
    let sections = index.sections();
    assert_eq!(sections.iter().map(|s| s.count).sum::<usize>(), index.len());
    let mut from = 0;
    for section in &sections {
        let items = index.items(from, section.count);
        assert!(
            items.iter().all(|i| i.section == section.path),
            "{}",
            section.path
        );
        from += section.count;
    }
}

#[test]
fn fr2_an_empty_folder_has_no_sections() {
    let dir = tempfile::tempdir().unwrap();
    assert!(open(dir.path()).sections().is_empty());
}

#[test]
fn fr2_a_loop_or_an_outside_path_adds_no_notice() {
    let mut index = Index::new(Path::new("/project"));
    index.record(&WalkIssue::SymlinkLoop {
        ancestor: "/project".into(),
        child: "/project/a".into(),
    });
    index.record(&WalkIssue::PermissionDenied {
        path: "/elsewhere".into(),
    });
    assert!(index.sections().is_empty());
}

#[cfg(unix)]
#[test]
fn fr2_a_folder_that_cannot_be_read_shows_a_notice() {
    use std::fs::{Permissions, set_permissions};
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    for file in ["a/one.png", "b/locked.png", "c/one.png", "c/secret"] {
        write(root, file);
    }
    // A folder that can't be listed, and an extensionless file that can't be sniffed.
    let locked = [root.join("b"), root.join("c/secret")];
    for path in &locked {
        set_permissions(path, Permissions::from_mode(0o000)).unwrap();
    }
    if std::fs::read_dir(&locked[0]).is_ok() {
        eprintln!("skipped: permissions aren't enforced for this user");
        return;
    }

    let index = open(root);
    set_permissions(&locked[0], Permissions::from_mode(0o755)).unwrap();
    set_permissions(&locked[1], Permissions::from_mode(0o644)).unwrap();

    assert_eq!(
        shape(&index),
        [
            ("a".to_owned(), 1, false),
            ("b".to_owned(), 0, true),
            ("c".to_owned(), 1, true),
        ]
    );
}
