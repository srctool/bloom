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
        Self::hashed(path.as_os_str().as_encoded_bytes())
    }

    fn hashed(bytes: &[u8]) -> Self {
        let digest = Sha256::digest(bytes);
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

    pub fn matches(&self, item: &Item) -> bool {
        self.kind.is_none_or(|kind| kind == item.kind)
            && (self.name.is_empty() || fold(&item.name).collect::<String>().contains(&self.name))
    }

    /// [`Self::matches`] with the item's folded name already at hand.
    fn matches_folded(&self, item: &Item, folded: &str) -> bool {
        self.kind.is_none_or(|kind| kind == item.kind) && folded.contains(&self.name)
    }

    /// The kind, when that is all the query asks: counts per folder then answer it.
    fn only_kind(&self) -> Option<MediaKind> {
        if self.name.is_empty() {
            self.kind
        } else {
            None
        }
    }
}

/// Slot of a kind in a folder's counts.
fn slot(kind: MediaKind) -> usize {
    match kind {
        MediaKind::Image => 0,
        MediaKind::Video => 1,
        MediaKind::Audio => 2,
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
/// What an update did to the index (`bloom.index.changed`).
#[derive(Debug, Default)]
pub struct Change {
    /// New items, and items whose file was written again.
    pub added: Vec<ItemId>,
    /// As they were.
    pub removed: Vec<Item>,
    /// A file renamed in its folder keeps its id: how it was, and the id.
    pub renamed: Vec<(Item, ItemId)>,
}

impl Change {
    pub fn is_empty(&self) -> bool {
        self.added.is_empty() && self.removed.is_empty() && self.renamed.is_empty()
    }
}

#[derive(Debug)]
pub struct Index {
    root: PathBuf,
    sections: BTreeMap<SectionKey, BTreeMap<ItemKey, Item>>,
    ids: HashMap<ItemId, (SectionKey, ItemKey)>,
    /// Per folder, how many items of each kind (#111): a filter by kind passes over whole folders
    /// by their counts and reads only the items it returns.
    kinds: BTreeMap<SectionKey, [usize; 3]>,
    /// Each item's name, folded once when it comes in: a filter by name compares, not re-folds.
    folded: HashMap<ItemId, String>,
    unreadable: BTreeSet<SectionKey>,
}

impl Index {
    pub fn new(root: &Path) -> Self {
        Self {
            root: root.to_path_buf(),
            sections: BTreeMap::new(),
            ids: HashMap::new(),
            kinds: BTreeMap::new(),
            folded: HashMap::new(),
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
        self.put(file, None)
    }

    /// [`Self::insert`], with the id a renamed file keeps.
    fn put(&mut self, file: MediaFile, kept: Option<ItemId>) -> Option<ItemId> {
        let relative = file.path.strip_prefix(&self.root).ok()?;
        let name = relative.file_name()?.to_os_string();
        let folder = relative.parent().unwrap_or(Path::new("")).to_path_buf();
        let section = section_path(&folder);
        let display = name.to_string_lossy().into_owned();
        let section_key = (FolderKey::new(&folder), folder);
        let item_key = (NameKey::new(&display), name);
        let there = self
            .sections
            .get(&section_key)
            .and_then(|s| s.get(&item_key));
        let id = kept
            .or_else(|| there.map(|item| item.id.clone()))
            .unwrap_or_else(|| self.unused_id(&file.path));
        if let Some(old) = there {
            self.kinds.entry(section_key.clone()).or_default()[slot(old.kind)] -= 1;
        }
        self.kinds.entry(section_key.clone()).or_default()[slot(file.kind)] += 1;
        self.folded
            .insert(id.clone(), fold(&display).collect::<String>());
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

    /// The path's id, unless a file renamed away from that path still holds it.
    fn unused_id(&self, path: &Path) -> ItemId {
        let mut id = ItemId::of(path);
        let mut bytes = path.as_os_str().as_encoded_bytes().to_vec();
        while self.ids.contains_key(&id) {
            bytes.push(0);
            id = ItemId::hashed(&bytes);
        }
        id
    }

    fn remove(&mut self, id: &ItemId) {
        let Some((section, item)) = self.ids.remove(id) else {
            return;
        };
        self.folded.remove(id);
        if let Some(items) = self.sections.get_mut(&section) {
            if let Some(old) = items.remove(&item)
                && let Some(counts) = self.kinds.get_mut(&section)
            {
                counts[slot(old.kind)] -= 1;
            }
            if items.is_empty() {
                self.sections.remove(&section);
                self.kinds.remove(&section);
            }
        }
    }

    /// Makes the index agree with what `walk_changed` found at and below `changed` (everything
    /// when there are no paths).
    pub fn apply(
        &mut self,
        changed: &[PathBuf],
        found: Vec<MediaFile>,
        issues: &[WalkIssue],
    ) -> Change {
        let within =
            |path: &Path| changed.is_empty() || changed.iter().any(|c| path.starts_with(c));
        let mut before: HashMap<PathBuf, Item> = self
            .sections
            .values()
            .flat_map(BTreeMap::values)
            .filter(|item| within(&item.path))
            .map(|item| (item.path.clone(), item.clone()))
            .collect();
        let mut new = Vec::new();
        let mut written = Vec::new();
        for file in found {
            match before.remove(&file.path) {
                Some(old) => {
                    if (old.kind, old.size, old.modified) != (file.kind, file.size, file.modified) {
                        written.push(file);
                    }
                }
                None => new.push(file),
            }
        }
        // What's left of `before` is gone.
        let gone: Vec<Item> = before.into_values().collect();

        // A rename leaves the folder, size and time alone. Only a pair with no other candidate
        // counts: a wrong guess would show one file's place as another's.
        let alike = |old: &Item, file: &MediaFile| {
            old.path.parent() == file.path.parent()
                && old.modified.is_some()
                && (old.kind, old.size, old.modified) == (file.kind, file.size, file.modified)
        };
        let mut kept: Vec<Option<usize>> = vec![None; new.len()];
        for (n, file) in new.iter().enumerate() {
            let mut olds = gone.iter().enumerate().filter(|(_, old)| alike(old, file));
            if let (Some((g, old)), None) = (olds.next(), olds.next())
                && new.iter().filter(|other| alike(old, other)).count() == 1
            {
                kept[n] = Some(g);
            }
        }

        for item in &gone {
            self.remove(&item.id);
        }
        self.unreadable
            .retain(|key| !within(&self.root.join(&key.1)));
        for issue in issues {
            self.record(issue);
        }

        let mut change = Change::default();
        for (file, kept) in new.into_iter().zip(&kept) {
            let old = kept.map(|g| gone[g].clone());
            let Some(id) = self.put(file, old.as_ref().map(|old| old.id.clone())) else {
                continue;
            };
            match old {
                Some(old) => change.renamed.push((old, id)),
                None => change.added.push(id),
            }
        }
        for file in written {
            change.added.extend(self.insert(file));
        }
        let renamed: Vec<usize> = kept.into_iter().flatten().collect();
        change.removed = gone
            .into_iter()
            .enumerate()
            .filter(|(g, _)| !renamed.contains(g))
            .map(|(_, item)| item)
            .collect();
        change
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
                let count = match query.only_kind() {
                    Some(kind) => self.counted(key, kind),
                    None => items
                        .values()
                        .filter(|item| self.matches(query, item))
                        .count(),
                };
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
        match query.only_kind() {
            Some(kind) => self.kinds.values().map(|counts| counts[slot(kind)]).sum(),
            None => self.matching(query).count(),
        }
    }

    /// [`Self::items`] among what matches, in the same order.
    pub fn items_matching<'s>(
        &'s self,
        query: &'s Query,
        from: usize,
        count: usize,
    ) -> Vec<&'s Item> {
        if query.is_all() {
            return self.items(from, count);
        }
        let Some(kind) = query.only_kind() else {
            return self.matching(query).skip(from).take(count).collect();
        };
        // Whole folders before `from` are passed over by their counts; only the items of the
        // folders the page touches are looked at.
        let mut skip = from;
        let mut found = Vec::with_capacity(count.min(self.len()));
        for (key, items) in &self.sections {
            let here = self.counted(key, kind);
            if skip >= here {
                skip -= here;
                continue;
            }
            found.extend(
                items
                    .values()
                    .filter(|item| item.kind == kind)
                    .skip(skip)
                    .take(count - found.len()),
            );
            skip = 0;
            if found.len() == count {
                break;
            }
        }
        found
    }

    /// [`Self::position`] among what matches; `None` for an item that doesn't.
    pub fn position_matching(&self, query: &Query, id: &ItemId) -> Option<usize> {
        if query.is_all() {
            return self.position(id);
        }
        let Some(kind) = query.only_kind() else {
            return self.matching(query).position(|item| item.id == *id);
        };
        let (section, item) = self.ids.get(id)?;
        let items = self.sections.get(section)?;
        if items.get(item)?.kind != kind {
            return None;
        }
        let before: usize = self
            .sections
            .range(..section)
            .map(|(key, _)| self.counted(key, kind))
            .sum();
        Some(before + items.range(..item).filter(|(_, i)| i.kind == kind).count())
    }

    /// How many items of `kind` a folder holds.
    fn counted(&self, key: &SectionKey, kind: MediaKind) -> usize {
        self.kinds.get(key).map_or(0, |counts| counts[slot(kind)])
    }

    fn matches(&self, query: &Query, item: &Item) -> bool {
        self.folded.get(&item.id).map_or_else(
            || query.matches(item),
            |folded| query.matches_folded(item, folded),
        )
    }

    fn matching<'s>(&'s self, query: &'s Query) -> impl Iterator<Item = &'s Item> {
        self.sections
            .values()
            .flat_map(BTreeMap::values)
            .filter(|item| self.matches(query, item))
    }

    /// The item's place in grid order (`bloom.position`).
    pub fn position(&self, id: &ItemId) -> Option<usize> {
        let (section, item) = self.ids.get(id)?;
        let before: usize = self.sections.range(..section).map(|(_, i)| i.len()).sum();
        Some(before + self.sections.get(section)?.range(..item).count())
    }
}
