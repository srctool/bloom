// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Bloom contributors

//! Filters (FR-7): by kind and by name. The filtered grid keeps the order of the whole one, and
//! counts, paging and positions are of what matches.

#![allow(clippy::unwrap_used)]

use std::path::Path;

use bloom_core::index::{Index, ItemId, Query};
use bloom_core::walk::{MediaFile, MediaKind, WalkIssue};

fn index(files: &[(&str, MediaKind)]) -> Index {
    let root = Path::new("/p");
    let mut index = Index::new(root);
    for (relative, kind) in files {
        index.insert(MediaFile {
            path: root.join(relative),
            kind: *kind,
            size: 1,
            modified: None,
        });
    }
    index
}

fn sample() -> Index {
    use MediaKind::{Audio, Image, Video};
    index(&[
        ("img10.png", Image),
        ("img2.png", Image),
        ("Clip.mp4", Video),
        ("clips/a.mp4", Video),
        ("clips/IMG1.png", Image),
        ("songs/img.flac", Audio),
        ("ünï/Straße.png", Image),
    ])
}

fn names(index: &Index, query: &Query) -> Vec<String> {
    index
        .items_matching(query, 0, 100)
        .into_iter()
        .map(|item| item.name.clone())
        .collect()
}

fn sections(index: &Index, query: &Query) -> Vec<(String, usize)> {
    index
        .sections_matching(query)
        .into_iter()
        .map(|s| (s.path, s.count))
        .collect()
}

#[test]
fn fr7_by_kind_in_grid_order_with_counts_of_what_matches() {
    let index = sample();
    let images = Query::new(Some(MediaKind::Image), "");
    assert_eq!(
        names(&index, &images),
        ["img2.png", "img10.png", "IMG1.png", "Straße.png"]
    );
    // Folders the filter empties have no section.
    assert_eq!(
        sections(&index, &images),
        [("".into(), 2), ("clips".into(), 1), ("ünï".into(), 1)]
    );
    assert_eq!(index.len_matching(&images), 4);
    let videos = Query::new(Some(MediaKind::Video), "");
    assert_eq!(names(&index, &videos), ["Clip.mp4", "a.mp4"]);
}

#[test]
fn fr7_by_name_ignores_case_and_composition_and_looks_at_the_file_name_only() {
    let index = sample();
    let query = |name| Query::new(None, name);
    assert_eq!(
        names(&index, &query("IMG")),
        ["img2.png", "img10.png", "IMG1.png", "img.flac"]
    );
    // `clips` is a folder's name, not a file's.
    assert_eq!(names(&index, &query("clip")), ["Clip.mp4"]);
    assert_eq!(names(&index, &query("STRASSE")), ["Straße.png"]);
    assert!(names(&index, &query("nothing")).is_empty());
    assert!(sections(&index, &query("nothing")).is_empty());
}

#[test]
fn fr7_kind_and_name_together() {
    let index = sample();
    let query = Query::new(Some(MediaKind::Image), "img1");
    assert_eq!(names(&index, &query), ["img10.png", "IMG1.png"]);
}

#[test]
fn fr7_paging_and_positions_count_only_what_matches() {
    let index = sample();
    let images = Query::new(Some(MediaKind::Image), "");
    let page: Vec<_> = index.items_matching(&images, 1, 2);
    assert_eq!(page[0].name, "img10.png");
    assert_eq!(page[1].name, "IMG1.png");
    for (at, item) in index.items_matching(&images, 0, 100).iter().enumerate() {
        assert_eq!(index.position_matching(&images, &item.id), Some(at));
    }
    // `Clip.mp4` is first of all and no image.
    let video: ItemId = index.items(0, 1)[0].id.clone();
    assert_eq!(index.position_matching(&images, &video), None);
}

#[test]
fn fr7_no_filter_is_the_whole_index_with_its_notices() {
    let mut index = sample();
    index.record(&WalkIssue::PermissionDenied {
        path: "/p/locked/file.png".into(),
    });
    let all = Query::default();
    assert!(all.is_all());
    assert_eq!(index.sections_matching(&all), index.sections());
    assert_eq!(index.len_matching(&all), index.len());
    // A notice says nothing about what matches, so a filter leaves it out.
    let images = Query::new(Some(MediaKind::Image), "");
    assert!(sections(&index, &images).iter().all(|(p, _)| p != "locked"));
}
