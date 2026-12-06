// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Bloom contributors

//! The index behind `bloom.open`, `bloom.items` and `bloom.position` (FR-1): filled while the
//! walk runs, with stable ids, always in grid order (FR-2, FR-3, BL-3).

#![allow(clippy::unwrap_used)] // helpers outside #[test] functions

use std::ops::ControlFlow;
use std::path::Path;
use std::time::SystemTime;

use bloom_core::index::{Index, Item, ItemId};
use bloom_core::walk::{MediaFile, MediaKind, WalkEvent, WalkOptions, walk_with};

fn file(root: &Path, relative: &str) -> MediaFile {
    MediaFile {
        path: root.join(relative),
        kind: MediaKind::Image,
        size: 7,
        modified: Some(SystemTime::UNIX_EPOCH),
    }
}

/// `section/name` of every item, in index order.
fn listing(items: &[&Item]) -> Vec<String> {
    items
        .iter()
        .map(|item| format!("{}/{}", item.section, item.name))
        .collect()
}

fn index_of(root: &Path, names: &[&str]) -> Index {
    let mut index = Index::new(root);
    for name in names {
        index.insert(file(root, name)).unwrap();
    }
    index
}

const GRID_ORDER: &[&str] = &[
    "/img2.png",
    "/img10.png",
    "a/z.png",
    "a/b/c.png",
    "a2/a.png",
    "a10/a.png",
];
const FOUND_ORDER: &[&str] = &[
    "a10/a.png",
    "img10.png",
    "a/b/c.png",
    "a2/a.png",
    "a/z.png",
    "img2.png",
];

#[test]
fn fr1_items_are_in_grid_order_whatever_order_they_arrive_in() {
    let root = Path::new("/project");
    let index = index_of(root, FOUND_ORDER);
    assert_eq!(index.len(), 6);
    assert_eq!(listing(&index.items(0, 100)), GRID_ORDER);
}

#[test]
fn fr1_items_page_by_position_and_position_finds_an_item() {
    let index = index_of(Path::new("/project"), FOUND_ORDER);
    assert_eq!(listing(&index.items(2, 3)), GRID_ORDER[2..5]);
    assert_eq!(listing(&index.items(5, 10)), GRID_ORDER[5..]);
    assert!(index.items(6, 1).is_empty());
    assert!(index.items(0, 0).is_empty());
    for (position, item) in index.items(0, 6).iter().enumerate() {
        assert_eq!(index.position(&item.id), Some(position));
        assert_eq!(index.get(&item.id).unwrap().name, item.name);
    }
    let unknown = ItemId::from("0".repeat(32));
    assert_eq!(index.position(&unknown), None);
    assert!(index.get(&unknown).is_none());
}

#[test]
fn fr1_an_item_carries_what_the_protocol_lists() {
    let root = Path::new("/project");
    let index = index_of(root, &["a/b/c.png"]);
    let item = index.items(0, 1)[0];
    assert_eq!(
        (item.section.as_str(), item.name.as_str()),
        ("a/b", "c.png")
    );
    assert_eq!(item.kind, MediaKind::Image);
    assert_eq!(item.size, 7);
    assert_eq!(item.modified, Some(SystemTime::UNIX_EPOCH));
    assert_eq!(item.path, root.join("a/b/c.png"));
}

#[test]
fn fr1_ids_are_stable_and_distinct() {
    let ids = |root: &str| -> Vec<ItemId> {
        let index = index_of(Path::new(root), FOUND_ORDER);
        index.items(0, 6).iter().map(|i| i.id.clone()).collect()
    };
    let first = ids("/project");
    assert_eq!(first, ids("/project"), "the same on the next open");
    // `bloom.media { id }` names no index, so ids from two projects must not collide.
    let other = ids("/other");
    assert!(first.iter().all(|id| !other.contains(id)));
    let unique: std::collections::HashSet<_> = first.iter().collect();
    assert_eq!(unique.len(), first.len());
    assert!(first.iter().all(|id| id.as_str().len() == 32));
}

#[test]
fn fr1_adding_a_file_again_updates_it() {
    let root = Path::new("/project");
    let mut index = index_of(root, &["a.png", "b.png"]);
    let id = index.items(0, 1)[0].id.clone();
    let mut changed = file(root, "a.png");
    changed.size = 99;
    assert_eq!(index.insert(changed), Some(id.clone()));
    assert_eq!(index.len(), 2);
    assert_eq!(index.get(&id).unwrap().size, 99);
}

#[test]
fn fr1_files_outside_the_root_are_refused() {
    let mut index = Index::new(Path::new("/project"));
    assert_eq!(index.insert(file(Path::new("/elsewhere"), "a.png")), None);
    assert!(index.is_empty());
}

#[cfg(unix)]
#[test]
fn fr1_names_that_are_not_unicode_stay_separate_items() {
    use std::ffi::OsStr;
    use std::os::unix::ffi::OsStrExt;
    let root = Path::new("/project");
    let mut index = Index::new(root);
    // Both show as "\u{FFFD}.png".
    for bytes in [&b"\xff.png"[..], b"\xfe.png"] {
        let mut media = file(root, "x");
        media.path = root.join(OsStr::from_bytes(bytes));
        index.insert(media).unwrap();
    }
    assert_eq!(index.len(), 2);
    let items = index.items(0, 2);
    assert_ne!(items[0].id, items[1].id);
}

#[test]
fn fr1_the_walk_hands_over_files_as_it_finds_them_and_can_stop() {
    let dir = tempfile::tempdir().unwrap();
    for folder in ["a", "b"] {
        std::fs::create_dir(dir.path().join(folder)).unwrap();
        for n in 0..5 {
            std::fs::write(dir.path().join(folder).join(format!("{n}.png")), b"").unwrap();
        }
    }
    let mut index = Index::new(dir.path());
    walk_with(dir.path(), &WalkOptions::default(), |event| {
        if let WalkEvent::File(found) = event {
            index.insert(found);
        }
        ControlFlow::Continue(())
    })
    .unwrap();
    assert_eq!(index.len(), 10);

    let mut seen = 0;
    walk_with(dir.path(), &WalkOptions::default(), |_| {
        seen += 1;
        if seen == 3 {
            ControlFlow::Break(())
        } else {
            ControlFlow::Continue(())
        }
    })
    .unwrap();
    assert_eq!(seen, 3, "a newer `bloom.open` can cancel the walk");
}
