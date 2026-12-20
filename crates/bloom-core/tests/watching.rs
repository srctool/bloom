// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Bloom contributors

//! Updating an index from what changed on disk, without walking everything again (FR-11): add,
//! remove, rename and move between folders.

#![allow(clippy::unwrap_used)]

use std::path::{Path, PathBuf};

use bloom_core::index::{Change, Index, ItemId};
use bloom_core::walk::{WalkEvent, WalkOptions, walk_changed};

fn write(root: &Path, relative: &str, bytes: &[u8]) -> PathBuf {
    let path = root.join(relative);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(&path, bytes).unwrap();
    path
}

/// Reads what is at `changed` now and puts it into the index; no paths means everything.
fn refresh(index: &mut Index, root: &Path, changed: &[&str]) -> Change {
    let changed: Vec<PathBuf> = changed.iter().map(|path| root.join(path)).collect();
    let mut files = Vec::new();
    let mut issues = Vec::new();
    walk_changed(root, &WalkOptions::default(), &changed, |event| {
        match event {
            WalkEvent::File(file) => files.push(file),
            WalkEvent::Issue(issue) => issues.push(issue),
        }
        std::ops::ControlFlow::Continue(())
    })
    .unwrap();
    index.apply(&changed, files, &issues)
}

fn open(files: &[&str]) -> (tempfile::TempDir, Index) {
    let dir = tempfile::tempdir().unwrap();
    for (n, file) in files.iter().enumerate() {
        // Sizes differ, so no two files look like each other.
        write(dir.path(), file, &vec![0; n + 1]);
    }
    let mut index = Index::new(dir.path());
    refresh(&mut index, dir.path(), &[]);
    (dir, index)
}

fn names(index: &Index) -> Vec<String> {
    index
        .items(0, 100)
        .iter()
        .map(|item| match item.section.as_str() {
            "" => item.name.clone(),
            section => format!("{section}/{}", item.name),
        })
        .collect()
}

fn id(index: &Index, name: &str) -> ItemId {
    let at = names(index).iter().position(|each| each == name).unwrap();
    index.items(at, 1)[0].id.clone()
}

#[test]
fn fr11_an_added_file_takes_its_place_in_the_order() {
    let (dir, mut index) = open(&["img1.png", "img10.png"]);
    write(dir.path(), "img2.png", b"new");
    write(dir.path(), "notes.txt", b"text");
    let change = refresh(&mut index, dir.path(), &["img2.png", "notes.txt"]);
    assert_eq!(names(&index), ["img1.png", "img2.png", "img10.png"]);
    assert_eq!(change.added, [id(&index, "img2.png")]);
    assert!(change.removed.is_empty() && change.renamed.is_empty());
}

#[test]
fn fr11_a_removed_file_and_folder_leave_the_index() {
    let (dir, mut index) = open(&["a.png", "trips/b.png", "trips/rome/c.png"]);
    let gone = id(&index, "a.png");
    std::fs::remove_file(dir.path().join("a.png")).unwrap();
    let change = refresh(&mut index, dir.path(), &["a.png"]);
    assert_eq!(change.removed.len(), 1);
    assert_eq!(change.removed[0].id, gone);
    assert!(index.get(&gone).is_none());

    std::fs::remove_dir_all(dir.path().join("trips")).unwrap();
    let change = refresh(&mut index, dir.path(), &["trips"]);
    assert_eq!(change.removed.len(), 2);
    assert!(index.is_empty());
    assert!(index.sections().is_empty(), "no empty headers stay behind");
}

#[test]
fn fr11_a_renamed_file_keeps_its_id() {
    let (dir, mut index) = open(&["a.png", "b.png", "c.png"]);
    let before = id(&index, "a.png");
    std::fs::rename(dir.path().join("a.png"), dir.path().join("z.png")).unwrap();
    // A host may name only the new path, so a rename is read as "anything may have moved".
    let change = refresh(&mut index, dir.path(), &[]);
    assert_eq!(names(&index), ["b.png", "c.png", "z.png"]);
    assert_eq!(change.renamed.len(), 1);
    assert_eq!(change.renamed[0].0.name, "a.png");
    assert_eq!(change.renamed[0].1, before);
    assert_eq!(id(&index, "z.png"), before);
    assert!(change.added.is_empty() && change.removed.is_empty());

    // A new file under the old name is another item.
    write(dir.path(), "a.png", b"another one");
    refresh(&mut index, dir.path(), &["a.png"]);
    assert_ne!(id(&index, "a.png"), before);
    assert_eq!(id(&index, "z.png"), before);
    assert_eq!(index.len(), 4);
}

#[test]
fn fr11_a_file_moved_between_folders_leaves_one_and_joins_the_other() {
    let (dir, mut index) = open(&["in/a.png", "in/b.png"]);
    let before = id(&index, "in/a.png");
    std::fs::create_dir(dir.path().join("out")).unwrap();
    std::fs::rename(dir.path().join("in/a.png"), dir.path().join("out/a.png")).unwrap();
    let change = refresh(&mut index, dir.path(), &["in/a.png", "out"]);
    assert_eq!(names(&index), ["in/b.png", "out/a.png"]);
    assert_eq!(change.removed[0].id, before);
    assert_eq!(change.added, [id(&index, "out/a.png")]);
    assert!(change.renamed.is_empty());
}

#[test]
fn fr11_an_overwritten_file_is_reported_again_and_an_untouched_one_isnt() {
    let (dir, mut index) = open(&["a.png", "b.png"]);
    let before = id(&index, "a.png");
    write(dir.path(), "a.png", b"longer than before");
    let change = refresh(&mut index, dir.path(), &[]);
    assert_eq!(change.added, [before]);
    assert!(change.removed.is_empty() && change.renamed.is_empty());
    assert!(refresh(&mut index, dir.path(), &[]).is_empty());
}

#[test]
fn fr11_only_what_changed_is_read_with_the_walks_own_rules() {
    let (dir, mut index) = open(&["a.png", "trips/b.png"]);
    write(dir.path(), ".gitignore", b"build/\n*.tmp.png\n");
    for hidden in ["build/x.png", "trips/y.tmp.png", ".cache/z.png"] {
        write(dir.path(), hidden, b"x");
    }
    // Not named as changed, so not seen yet.
    write(dir.path(), "later.png", b"later");
    let change = refresh(
        &mut index,
        dir.path(),
        &["build/x.png", "trips/y.tmp.png", ".cache/z.png"],
    );
    assert!(change.is_empty(), "{change:?}");
    assert_eq!(names(&index), ["a.png", "trips/b.png"]);
}
