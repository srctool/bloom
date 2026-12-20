// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Bloom contributors

//! Order tests: the Development note's "Natural sort" row (leading zeros, mixed case, NFC and
//! NFD, dots in names) and FR-2's section order.

use std::cmp::Ordering;
use std::path::Path;

use bloom_core::sort::{FolderKey, NameKey};

/// `want` is the expected order; sorting any shuffle of it must give it back.
fn assert_name_order(what: &str, want: &[&str]) {
    for rotation in 0..want.len() {
        let mut got: Vec<&str> = want.iter().rev().copied().collect();
        got.rotate_left(rotation);
        got.sort_by_cached_key(|name| NameKey::new(name));
        assert_eq!(got, want, "{what}");
    }
}

#[test]
fn fr3_numbers_sort_as_numbers() {
    assert_name_order(
        "digit runs",
        &[
            "img1.png",
            "img2.png",
            "img10.png",
            "img11.png",
            "img100.png",
        ],
    );
    assert_name_order("several runs", &["s1e2.mp4", "s1e10.mp4", "s2e1.mp4"]);
    assert_name_order(
        "runs longer than any integer type",
        &[
            "a99999999999999999999999999999999999999.png",
            "a100000000000000000000000000000000000000.png",
        ],
    );
    assert_name_order(
        "a number before letters",
        &["1.png", "2.png", "10.png", "a.png"],
    );
}

#[test]
fn fr3_leading_zeros_count_by_value_then_exact_name() {
    assert_name_order("value first", &["img001.png", "img002.png", "img10.png"]);
    assert_name_order("equal values", &["img002.png", "img02.png", "img2.png"]);
    assert_name_order("zero", &["0.png", "00a.png", "1.png"]);
    // The rest of the name decides before the number of zeros does.
    assert_name_order("rest of the name first", &["a2a.png", "a02b.png"]);
}

#[test]
fn fr3_case_is_ignored_and_ties_use_the_exact_name() {
    assert_name_order(
        "mixed case",
        &["apple.png", "Banana.png", "cherry.png", "Date.png"],
    );
    assert_name_order("ties", &["IMG.png", "Img.png", "img.png"]);
    assert_name_order("extension case", &["a.JPG", "a.jpg", "a.png"]);
    assert_name_order(
        "folding beyond ASCII",
        &["Äpfel.png", "äpfel 2.png", "ÄPFEL 10.png"],
    );
    assert_name_order("sharp s folds to ss", &["strass.png", "straße 2.png"]);
}

#[test]
fn fr3_nfc_and_nfd_names_sort_together() {
    let nfc = "caf\u{e9}"; // é as one character
    let nfd = "cafe\u{301}"; // e followed by a combining acute accent
    // Without normalisation the NFD name would sort before "cafz" and the NFC one after it.
    let mut got = vec![
        format!("{nfc} 2.png"),
        "cafz.png".to_owned(),
        format!("{nfd} 10.png"),
        format!("{nfd} 1.png"),
    ];
    got.sort_by_cached_key(|name| NameKey::new(name));
    assert_eq!(
        got,
        [
            "cafz.png".to_owned(),
            format!("{nfd} 1.png"),
            format!("{nfc} 2.png"),
            format!("{nfd} 10.png"),
        ]
    );
    // The same name in both forms is a tie broken by the exact name, never "equal".
    let (a, b) = (format!("{nfd}.png"), format!("{nfc}.png"));
    assert_eq!(NameKey::new(&a).cmp(&NameKey::new(&b)), Ordering::Less);
}

#[test]
fn fr3_dots_in_names_compare_the_stem_before_the_extension() {
    assert_name_order(
        "a name before its variants",
        &[
            "photo.jpg",
            "photo 2.jpg",
            "photo-edit.jpg",
            "photo.final.jpg",
            "photo2.jpg",
        ],
    );
    assert_name_order("same stem", &["clip.avi", "clip.mov", "clip.mp4"]);
    assert_name_order("versions", &["v1.2.png", "v1.10.png", "v2.0.png"]);
    assert_name_order(
        "no extension and dotfiles",
        &[".b.png", ".hidden", "a", "a.png"],
    );
}

#[test]
fn fr2_sections_in_path_order_parents_before_children() {
    let want = [
        "", "a", "a/b", "a/b/c", "a/b2", "a/b10", "a b", "a.old", "a2", "A10", "b",
    ];
    for rotation in 0..want.len() {
        let mut got: Vec<&str> = want.iter().rev().copied().collect();
        got.rotate_left(rotation);
        got.sort_by_cached_key(|path| FolderKey::new(Path::new(path)));
        assert_eq!(got, want);
    }
}

#[test]
fn fr2_folders_differing_only_in_case_keep_their_children_together() {
    let want = ["Art", "Art/z", "art", "art/a"];
    let mut got = vec!["art/a", "Art/z", "art", "Art"];
    got.sort_by_cached_key(|path| FolderKey::new(Path::new(path)));
    assert_eq!(got, want);
}
