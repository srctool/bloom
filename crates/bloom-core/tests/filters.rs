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

/// 50,000 files, one in ten a video, in 500 folders (#111, NFR-1): a page or a position read from
/// the per-folder counts is what a scan of everything would give, and the counts stay right when
/// files go, change kind or arrive.
#[test]
fn nfr1_filtered_pages_and_positions_equal_a_scan_in_a_50000_file_folder() {
    let root = Path::new("/p");
    let file = |n: usize, kind: MediaKind| MediaFile {
        path: root.join(format!("f{:03}/file{n:05}.dat", n / 100)),
        kind,
        size: 1,
        modified: None,
    };
    let kind_of = |n: usize| match n % 10 {
        9 => MediaKind::Video,
        4 => MediaKind::Audio,
        _ => MediaKind::Image,
    };
    let mut index = Index::new(root);
    for n in 0..50_000 {
        index.insert(file(n, kind_of(n)));
    }
    let check = |index: &Index| {
        for kind in [MediaKind::Image, MediaKind::Video, MediaKind::Audio] {
            let query = Query::new(Some(kind), "");
            let all: Vec<_> = index
                .items(0, usize::MAX / 2)
                .into_iter()
                .filter(|item| item.kind == kind)
                .collect();
            assert_eq!(index.len_matching(&query), all.len());
            assert_eq!(
                index
                    .sections_matching(&query)
                    .iter()
                    .map(|s| s.count)
                    .sum::<usize>(),
                all.len()
            );
            for from in [
                0,
                1,
                99,
                100,
                101,
                all.len() / 2,
                all.len().saturating_sub(7),
                all.len(),
            ] {
                let page = index.items_matching(&query, from, 60);
                let want: Vec<_> = all.iter().skip(from).take(60).collect();
                assert_eq!(page.len(), want.len(), "{kind:?} from {from}");
                assert!(
                    page.iter().zip(&want).all(|(a, b)| a.id == b.id),
                    "{kind:?} from {from}"
                );
            }
            for at in [0, 1, all.len() / 3, all.len().saturating_sub(1)] {
                if let Some(item) = all.get(at) {
                    assert_eq!(index.position_matching(&query, &item.id), Some(at));
                }
            }
        }
    };
    check(&index);

    // Files gone, one that changed kind, and a new one: the counts follow.
    let kept: Vec<MediaFile> = (0..50_000)
        .filter(|n| n % 7 != 0 && !(2000..2100).contains(n))
        .map(|n| {
            file(
                n,
                if n == 12_345 {
                    MediaKind::Video
                } else {
                    kind_of(n)
                },
            )
        })
        .chain(std::iter::once(file(60_000, MediaKind::Video)))
        .collect();
    index.apply(&[], kept, &[]);
    check(&index);

    // A video asked for at the position of an image is not there.
    let images = Query::new(Some(MediaKind::Image), "");
    let video = index
        .items(0, usize::MAX / 2)
        .into_iter()
        .find(|i| i.kind == MediaKind::Video)
        .unwrap()
        .id
        .clone();
    assert_eq!(index.position_matching(&images, &video), None);
}

#[test]
fn fr7_a_name_filter_still_finds_by_folded_name_after_a_rename() {
    let root = Path::new("/p");
    let mut index = Index::new(root);
    let file = |name: &str| MediaFile {
        path: root.join(name),
        kind: MediaKind::Image,
        size: 1,
        modified: None,
    };
    index.insert(file("Straße.png"));
    assert_eq!(index.len_matching(&Query::new(None, "strasse")), 1);
    index.apply(&[], vec![file("Other.png")], &[]);
    assert_eq!(index.len_matching(&Query::new(None, "strasse")), 0);
    assert_eq!(index.len_matching(&Query::new(None, "other")), 1);
}
