// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Bloom contributors

//! The media of one root, behind `bloom.open`, `bloom.items` and `bloom.position` (FR-1).
//!
//! Filled one file at a time while the walk runs, and always in grid order (sections by folder
//! path, files by natural name; BL-3), so positions are right at every moment: they move as
//! files arrive, but never need a final re-sort.
//!
//! An item's id is a hash of its full path: the same on every open, and distinct between
//! projects, because `bloom.media` and `bloom.info` name no index.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use sha2::{Digest, Sha256};

use crate::sort::{FolderKey, NameKey, fold};
use crate::walk::{MediaFile, MediaKind, WalkIssue};

/// 32 hex characters.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ItemId(String);

impl ItemId {
    fn of(path: &Path) -> Self {
        let digest = Sha256::digest(path.as_os_str().as_encoded_bytes());
        Self(digest[..16].iter().map(|b| format!("{b:02x}")).collect())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// An id as a view sends it back.
impl From<String> for ItemId {
    fn from(id: String) -> Self {
        Self(id)
    }
}

/// One media file, with what `bloom.items` reports. Dimensions and duration come later.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Item {
    pub id: ItemId,
    /// The folder below the root, with `/` on every OS; empty for the root itself.
    pub section: String,
    pub name: String,
    pub kind: MediaKind,
    pub size: u64,
    pub modified: Option<SystemTime>,
    /// Where the file is, for thumbnails and playback.
    pub path: PathBuf,
}

/// One folder's header in the grid and the side list (FR-2).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Section {
    /// As [`Item::section`].
    pub path: String,
    pub count: usize,
    /// Something in this folder can't be read (`bloom-walk-permission-denied`); the header
    /// shows a notice. Such a section may be empty.
    pub unreadable: bool,
}

/// Which items a filtered grid shows (FR-7). The default shows everything.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Query {
    kind: Option<MediaKind>,
    /// Folded, to be looked for in folded file names.
    name: String,
}

impl Query {
    pub fn new(kind: Option<MediaKind>, name: &str) -> Self {
        Self {
            kind,
            name: fold(name).collect(),
        }
    }

    pub fn is_all(&self) -> bool {
        self.kind.is_none() && self.name.is_empty()
    }

    fn matches(&self, item: &Item) -> bool {
        self.kind.is_none_or(|kind| kind == item.kind)
            && (self.name.is_empty() || fold(&item.name).collect::<String>().contains(&self.name))
    }
}

/// The folder as the views see it: `/` on every OS.
fn section_path(folder: &Path) -> String {
    folder
        .components()
        .map(|c| c.as_os_str().to_string_lossy())
        .collect::<Vec<_>>()
        .join("/")
}

// The exact path or name breaks ties the keys can't: names that aren't Unicode can look alike.
type SectionKey = (FolderKey, PathBuf);
type ItemKey = (NameKey, OsString);

/// The items of one root.
#[derive(Debug)]
pub struct Index {
    root: PathBuf,
    sections: BTreeMap<SectionKey, BTreeMap<ItemKey, Item>>,
    ids: HashMap<ItemId, (SectionKey, ItemKey)>,
    unreadable: BTreeSet<SectionKey>,
}

impl Index {
    pub fn new(root: &Path) -> Self {
        Self {
            root: root.to_path_buf(),
            sections: BTreeMap::new(),
            ids: HashMap::new(),
            unreadable: BTreeSet::new(),
        }
    }

    pub fn len(&self) -> usize {
        self.ids.len()
    }

    pub fn is_empty(&self) -> bool {
        self.ids.is_empty()
    }

    /// Adds a file, or updates it if it's already there. `None` if it isn't below the root.
    pub fn insert(&mut self, file: MediaFile) -> Option<ItemId> {
        let relative = file.path.strip_prefix(&self.root).ok()?;
        let name = relative.file_name()?.to_os_string();
        let folder = relative.parent().unwrap_or(Path::new("")).to_path_buf();
        let section = section_path(&folder);
        let display = name.to_string_lossy().into_owned();
        let section_key = (FolderKey::new(&folder), folder);
        let item_key = (NameKey::new(&display), name);
        let id = ItemId::of(&file.path);
        let item = Item {
            id: id.clone(),
            section,
            name: display,
            kind: file.kind,
            size: file.size,
            modified: file.modified,
            path: file.path,
        };
        self.sections
            .entry(section_key.clone())
            .or_default()
            .insert(item_key.clone(), item);
        self.ids.insert(id.clone(), (section_key, item_key));
        Some(id)
    }

    /// Notes a problem the walk reported. Only unreadable folders and files change what's
    /// shown; a symlink loop is skipped silently.
    pub fn record(&mut self, issue: &WalkIssue) {
        let WalkIssue::PermissionDenied { path } = issue else {
            return;
        };
        // A folder gets the notice itself; a file's notice goes on its folder.
        let folder = if path.is_dir() {
            path.as_path()
        } else {
            match path.parent() {
                Some(parent) => parent,
                None => return,
            }
        };
        if let Ok(relative) = folder.strip_prefix(&self.root) {
            let relative = relative.to_path_buf();
            self.unreadable
                .insert((FolderKey::new(&relative), relative));
        }
    }

    /// Every folder with media or a notice, in path order, parents before children.
    pub fn sections(&self) -> Vec<Section> {
        let keys: BTreeSet<&SectionKey> = self.sections.keys().chain(&self.unreadable).collect();
        keys.into_iter()
            .map(|key| Section {
                path: section_path(&key.1),
                count: self.sections.get(key).map_or(0, BTreeMap::len),
                unreadable: self.unreadable.contains(key),
            })
            .collect()
    }

    pub fn get(&self, id: &ItemId) -> Option<&Item> {
        let (section, item) = self.ids.get(id)?;
        self.sections.get(section)?.get(item)
    }

    /// Up to `count` items in grid order, starting at position `from`.
    pub fn items(&self, from: usize, count: usize) -> Vec<&Item> {
        let mut skip = from;
        let mut found = Vec::with_capacity(count.min(self.len()));
        for items in self.sections.values() {
            // Whole sections before `from` are passed over without visiting their items.
            if skip >= items.len() {
                skip -= items.len();
                continue;
            }
            found.extend(items.values().skip(skip).take(count - found.len()));
            skip = 0;
            if found.len() == count {
                break;
            }
        }
        found
    }

    /// [`Self::sections`] of what matches: counts are of matches, and folders without one are
    /// left out, notices included.
    pub fn sections_matching(&self, query: &Query) -> Vec<Section> {
        if query.is_all() {
            return self.sections();
        }
        self.sections
            .iter()
            .filter_map(|(key, items)| {
                let count = items.values().filter(|item| query.matches(item)).count();
                (count > 0).then(|| Section {
                    path: section_path(&key.1),
                    count,
                    unreadable: self.unreadable.contains(key),
                })
            })
            .collect()
    }

    pub fn len_matching(&self, query: &Query) -> usize {
        if query.is_all() {
            return self.len();
        }
        self.matching(query).count()
    }

    /// [`Self::items`] among what matches, in the same order.
    pub fn items_matching(&self, query: &Query, from: usize, count: usize) -> Vec<&Item> {
        if query.is_all() {
            return self.items(from, count);
        }
        self.matching(query).skip(from).take(count).collect()
    }

    /// [`Self::position`] among what matches; `None` for an item that doesn't.
    pub fn position_matching(&self, query: &Query, id: &ItemId) -> Option<usize> {
        if query.is_all() {
            return self.position(id);
        }
        self.matching(query).position(|item| item.id == *id)
    }

    fn matching<'s>(&'s self, query: &Query) -> impl Iterator<Item = &'s Item> {
        self.sections
            .values()
            .flat_map(BTreeMap::values)
            .filter(|item| query.matches(item))
    }

    /// The item's place in grid order (`bloom.position`).
    pub fn position(&self, id: &ItemId) -> Option<usize> {
        let (section, item) = self.ids.get(id)?;
        let before: usize = self.sections.range(..section).map(|(_, i)| i.len()).sum();
        Some(before + self.sections.get(section)?.range(..item).count())
    }
}
