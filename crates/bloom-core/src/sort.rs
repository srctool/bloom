// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Bloom contributors

//! The one order the grid and the carousel share (BL-3): files by natural name ([`NameKey`],
//! FR-3), sections by folder path ([`FolderKey`], FR-2).
//!
//! Names are compared in NFC and case-folded, with each run of ASCII digits taken as one number;
//! names that are equal that way are ordered by their exact bytes, so the order is total and
//! doesn't depend on how the file system listed them. Other characters compare by code point:
//! there's no locale collation, so `é` sorts after `z`.
//!
//! A key is built once per item and compared many times (`sort_by_cached_key`).

use std::cmp::Ordering;
use std::path::{Component, Path};

use unicode_normalization::UnicodeNormalization;

/// One step of a folded name.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Token {
    Char(char),
    /// A digit run without its leading zeros, so any length compares without overflowing.
    Number(Box<str>),
}

impl Ord for Token {
    fn cmp(&self, other: &Self) -> Ordering {
        match (self, other) {
            (Self::Char(a), Self::Char(b)) => a.cmp(b),
            // Without leading zeros, the longer number is the larger one.
            (Self::Number(a), Self::Number(b)) => a.len().cmp(&b.len()).then_with(|| a.cmp(b)),
            // A number stands where digits do among characters. `c` is never an ASCII digit,
            // so these are never equal.
            (Self::Number(_), Self::Char(c)) => '0'.cmp(c),
            (Self::Char(c), Self::Number(_)) => c.cmp(&'0'),
        }
    }
}

impl PartialOrd for Token {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

/// A name as it's compared and searched: NFC and case-folded.
pub(crate) fn fold(text: &str) -> impl Iterator<Item = char> + '_ {
    // Upper then lower case also folds what lowercasing alone keeps apart (`ß`/`ss`, `ς`/`σ`).
    // NFC again at the end, since case mapping can decompose.
    text.nfc()
        .flat_map(char::to_uppercase)
        .flat_map(char::to_lowercase)
        .nfc()
}

fn tokens(text: &str) -> Vec<Token> {
    let mut chars = fold(text).peekable();
    let mut tokens = Vec::with_capacity(text.len());
    while let Some(c) = chars.next() {
        if !c.is_ascii_digit() {
            tokens.push(Token::Char(c));
            continue;
        }
        let mut digits = String::from(c);
        while let Some(d) = chars.next_if(char::is_ascii_digit) {
            digits.push(d);
        }
        tokens.push(Token::Number(digits.trim_start_matches('0').into()));
    }
    tokens
}

/// The sort key of a file name (FR-3).
///
/// The stem is compared before the extension, so `photo.jpg` comes before `photo 2.jpg` and
/// `photo-edit.jpg`.
// Field order is comparison order.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct NameKey {
    stem: Vec<Token>,
    extension: Vec<Token>,
    exact: String,
}

impl NameKey {
    pub fn new(name: &str) -> Self {
        let (stem, extension) = match name.rsplit_once('.') {
            // A dotfile like `.hidden` is all stem.
            Some((stem, extension)) if !stem.is_empty() => (stem, extension),
            _ => (name, ""),
        };
        Self {
            stem: tokens(stem),
            extension: tokens(extension),
            exact: name.to_owned(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
struct FolderName {
    tokens: Vec<Token>,
    exact: String,
}

/// The sort key of a folder path relative to the root (FR-2).
///
/// Paths compare folder by folder, so a parent comes before its children and a folder's whole
/// subtree stays together. The root (an empty path) comes first.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct FolderKey(Vec<FolderName>);

impl FolderKey {
    pub fn new(relative: &Path) -> Self {
        Self(
            relative
                .components()
                .filter(|c| matches!(c, Component::Normal(_)))
                .map(|c| {
                    let exact = c.as_os_str().to_string_lossy().into_owned();
                    FolderName {
                        // Folder names have no extension: a dot is just a character.
                        tokens: tokens(&exact),
                        exact,
                    }
                })
                .collect(),
        )
    }
}
