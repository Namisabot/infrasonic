// SPDX-License-Identifier: GPL-3.0-only
//! The presets as the players keep them: favourites, skipped presets, the user's own lists, which
//! list plays and the presets given to songs ([`PresetLibrary`]), and the categories of presets.
//!
//! A preset is known by its id: its path in the collection, such as `Fractal/Name.milk`, so that
//! it stays the same across updates of the collection; the visualizer's own scenes are
//! `builtin:…` ([`OSCILLOSCOPE`], [`WATERFALL`]).

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::{OSCILLOSCOPE, Order, WATERFALL};

/// Lists the visualizer can play from, by key: all presets, the favourites, the scenes, a
/// category of the collection (`category:Fractal`) or a list of the user's own (`list:<id>`);
/// the skipped presets only for the preset browser.
pub const ALL: &str = "all";
pub const FAVORITES: &str = "favorites";
pub const SKIPPED: &str = "skipped";
pub const BUILTIN: &str = "builtin";
pub const CATEGORY: &str = "category:";
pub const LIST: &str = "list:";

/// Lists of the user's own, presets in one, and presets marked as favourite or skipped or given to
/// a song, at most.
pub const MAX_LISTS: usize = 200;
pub const MAX_LIST_PRESETS: usize = 2_000;
pub const MAX_MARKED: usize = 50_000;
const MAX_NAME: usize = 100;

/// The category of a preset: its folders, such as "Dancer › Lasers"; none for the scenes.
pub fn preset_category(id: &str) -> Option<String> {
    id.rsplit_once('/')
        .map(|(dirs, _)| dirs.replace('/', " › "))
}

/// The category a preset's automatic list goes by: its first folder.
pub fn top_category(id: &str) -> Option<&str> {
    id.split_once('/').map(|(c, _)| c).filter(|c| !c.is_empty())
}

/// A list of the user's own: presets in the order they were put.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PresetList {
    pub id: String,
    pub name: String,
    pub presets: Vec<String>,
}

/// Favourites, skipped presets and the user's preset lists, which list plays, and the presets given
/// to songs (by song id). A favourite is never skipped and a skipped preset never a favourite;
/// skipped presets are left out of every list, the user's own too.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct PresetLibrary {
    pub favorites: BTreeSet<String>,
    pub skipped: BTreeSet<String>,
    pub lists: Vec<PresetList>,
    pub playing: String,
    /// Lists (by key) played in their order; the others are shuffled.
    #[serde(alias = "inOrder")]
    pub in_order: BTreeSet<String>,
    pub songs: BTreeMap<String, String>,
}

impl Default for PresetLibrary {
    fn default() -> Self {
        Self {
            favorites: BTreeSet::new(),
            skipped: BTreeSet::new(),
            lists: Vec::new(),
            playing: ALL.into(),
            in_order: BTreeSet::new(),
            songs: BTreeMap::new(),
        }
    }
}

fn name_of(name: &str) -> Option<String> {
    let n: String = name.trim().chars().take(MAX_NAME).collect();
    (!n.is_empty()).then_some(n)
}

impl PresetLibrary {
    /// The library saved as `json`, within the limits; an empty one if it cannot be read.
    pub fn from_json(json: &str) -> Self {
        let mut l: Self = serde_json::from_str(json).unwrap_or_default();
        let trim = |s: &mut BTreeSet<String>, max: usize| {
            while s.len() > max {
                s.pop_last();
            }
        };
        trim(&mut l.favorites, MAX_MARKED);
        trim(&mut l.skipped, MAX_MARKED);
        trim(&mut l.in_order, MAX_LISTS + 64);
        while l.songs.len() > MAX_MARKED {
            l.songs.pop_last();
        }
        l.lists.truncate(MAX_LISTS);
        for list in &mut l.lists {
            list.name = list.name.chars().take(MAX_NAME).collect();
            list.presets.truncate(MAX_LIST_PRESETS);
        }
        l
    }

    pub fn to_json(&self) -> String {
        serde_json::to_string(self).unwrap_or_default()
    }

    pub fn favorite(&mut self, id: &str, on: bool) {
        if !on {
            self.favorites.remove(id);
        } else if self.favorites.len() < MAX_MARKED {
            self.favorites.insert(id.to_owned());
            self.skipped.remove(id);
        }
    }

    pub fn skip(&mut self, id: &str, on: bool) {
        if !on {
            self.skipped.remove(id);
        } else if self.skipped.len() < MAX_MARKED {
            self.skipped.insert(id.to_owned());
            self.favorites.remove(id);
        }
    }

    /// Give `song` the preset `id`, or (none) none.
    pub fn for_song(&mut self, song: &str, id: Option<&str>) {
        match id {
            None => {
                self.songs.remove(song);
            }
            Some(id) if self.songs.contains_key(song) || self.songs.len() < MAX_MARKED => {
                self.songs.insert(song.to_owned(), id.to_owned());
            }
            Some(_) => {}
        }
    }

    pub fn list(&self, key: &str) -> Option<&PresetList> {
        let id = key.strip_prefix(LIST)?;
        self.lists.iter().find(|l| l.id == id)
    }

    fn list_mut(&mut self, key: &str) -> Option<&mut PresetList> {
        let id = key.strip_prefix(LIST)?;
        self.lists.iter_mut().find(|l| l.id == id)
    }

    /// A new, empty list named `name` with id `id`; its key, or none if there are too many or
    /// the name is empty.
    pub fn new_list(&mut self, name: &str, id: &str) -> Option<String> {
        let name = name_of(name)?;
        if self.lists.len() >= MAX_LISTS || self.lists.iter().any(|l| l.id == id) {
            return None;
        }
        self.lists.push(PresetList {
            id: id.to_owned(),
            name,
            presets: Vec::new(),
        });
        Some(format!("{LIST}{id}"))
    }

    pub fn rename(&mut self, key: &str, name: &str) {
        if let (Some(name), Some(l)) = (name_of(name), self.list_mut(key)) {
            l.name = name;
        }
    }

    pub fn delete(&mut self, key: &str) {
        self.lists.retain(|l| format!("{LIST}{}", l.id) != key);
        if self.playing == key {
            self.playing = ALL.into();
        }
        self.in_order.remove(key);
    }

    /// Add `ids` at the end of the list, those it does not hold yet.
    pub fn add(&mut self, key: &str, ids: &[String]) {
        if let Some(l) = self.list_mut(key) {
            for id in ids {
                if l.presets.len() >= MAX_LIST_PRESETS {
                    break;
                }
                if !l.presets.contains(id) {
                    l.presets.push(id.clone());
                }
            }
        }
    }

    pub fn remove(&mut self, key: &str, id: &str) {
        if let Some(l) = self.list_mut(key) {
            l.presets.retain(|p| p != id);
        }
    }

    /// Move the preset at `from` in the list to `to`.
    pub fn move_preset(&mut self, key: &str, from: usize, to: usize) {
        if let Some(l) = self.list_mut(key)
            && from < l.presets.len()
            && to < l.presets.len()
        {
            let p = l.presets.remove(from);
            l.presets.insert(to, p);
        }
    }

    pub fn play(&mut self, key: &str) {
        self.playing = key.to_owned();
    }

    pub fn shuffled(&self, key: &str) -> bool {
        !self.in_order.contains(key)
    }

    pub fn shuffle(&mut self, key: &str, on: bool) {
        if on {
            self.in_order.remove(key);
        } else {
            self.in_order.insert(key.to_owned());
        }
    }

    /// The presets of the list `key`, in its order, from `all` (every preset id, as the
    /// visualizer has them).
    pub fn presets(&self, key: &str, all: &[String]) -> Vec<String> {
        match key {
            ALL => all.to_vec(),
            FAVORITES => all
                .iter()
                .filter(|id| self.favorites.contains(*id))
                .cloned()
                .collect(),
            SKIPPED => all
                .iter()
                .filter(|id| self.skipped.contains(*id))
                .cloned()
                .collect(),
            BUILTIN => vec![OSCILLOSCOPE.into(), WATERFALL.into()],
            _ => match key.strip_prefix(CATEGORY) {
                Some(c) => all
                    .iter()
                    .filter(|id| top_category(id) == Some(c))
                    .cloned()
                    .collect(),
                None => self
                    .list(key)
                    .map(|l| l.presets.clone())
                    .unwrap_or_default(),
            },
        }
    }

    /// The presets the list `key` plays: those of `all` that are not skipped, in "All" the scenes
    /// only if `scenes_in_all`.
    pub fn playable(&self, key: &str, all: &[String], scenes_in_all: bool) -> Vec<String> {
        let known: BTreeSet<&str> = all.iter().map(String::as_str).collect();
        self.presets(key, all)
            .into_iter()
            .filter(|id| {
                known.contains(id.as_str())
                    && !self.skipped.contains(id)
                    && (scenes_in_all || key != ALL || (id != OSCILLOSCOPE && id != WATERFALL))
            })
            .collect()
    }

    /// What the visualizer plays: the list that plays (all if it is gone), in its order or
    /// shuffled.
    pub fn order(&self, all: &[String], scenes_in_all: bool) -> Order {
        let key = if self.playing.starts_with(LIST) && self.list(&self.playing).is_none() {
            ALL
        } else {
            self.playing.as_str()
        };
        Order {
            list: (key != ALL).then(|| self.presets(key, all)),
            shuffle: self.shuffled(key),
            skipped: self.skipped.iter().cloned().collect(),
            scenes_in_all,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::preset_name;

    fn ids(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| (*s).to_owned()).collect()
    }

    #[test]
    fn names_and_categories() {
        assert_eq!(preset_name("Dancer/Lasers/A - b.milk"), "A - b");
        assert_eq!(preset_name("loose.MILK"), "loose");
        assert_eq!(preset_name(OSCILLOSCOPE), OSCILLOSCOPE);
        assert_eq!(
            preset_category("Dancer/Lasers/x.milk").as_deref(),
            Some("Dancer › Lasers")
        );
        assert_eq!(preset_category("x.milk"), None);
        assert_eq!(top_category("Dancer/Lasers/x.milk"), Some("Dancer"));
        assert_eq!(top_category(WATERFALL), None);
    }

    #[test]
    fn a_favourite_is_never_skipped_and_skipped_presets_play_nowhere() {
        let all = ids(&["A/1.milk", "A/2.milk", "B/3.milk", OSCILLOSCOPE, WATERFALL]);
        let mut l = PresetLibrary::default();
        l.favorite("A/1.milk", true);
        l.skip("A/1.milk", true);
        assert!(l.favorites.is_empty() && l.skipped.contains("A/1.milk"));
        l.favorite("A/2.milk", true);
        assert_eq!(l.presets(FAVORITES, &all), ids(&["A/2.milk"]));
        assert_eq!(l.playable("category:A", &all, true), ids(&["A/2.milk"]));
        assert_eq!(l.playable(ALL, &all, false), ids(&["A/2.milk", "B/3.milk"]));
        assert_eq!(l.presets(SKIPPED, &all), ids(&["A/1.milk"]));
        let o = l.order(&all, true);
        assert_eq!(
            (o.list, o.shuffle, o.skipped),
            (None, true, ids(&["A/1.milk"]))
        );
    }

    #[test]
    fn own_lists_keep_their_order_and_survive_a_reload() {
        let all = ids(&["A/1.milk", "A/2.milk", "B/3.milk"]);
        let mut l = PresetLibrary::default();
        assert_eq!(l.new_list("  ", "x"), None);
        let key = l.new_list(" Mine ", "x").expect("list");
        l.add(
            &key,
            &ids(&["B/3.milk", "A/1.milk", "B/3.milk", "gone.milk"]),
        );
        l.move_preset(&key, 0, 1);
        assert_eq!(
            l.presets(&key, &all),
            ids(&["A/1.milk", "B/3.milk", "gone.milk"])
        );
        assert_eq!(l.playable(&key, &all, true), ids(&["A/1.milk", "B/3.milk"]));
        l.play(&key);
        l.shuffle(&key, false);
        let o = l.order(&all, true);
        assert_eq!(
            o.list.as_deref(),
            Some(&ids(&["A/1.milk", "B/3.milk", "gone.milk"])[..])
        );
        assert!(!o.shuffle);
        l.rename(&key, "Ours");
        let back = PresetLibrary::from_json(&l.to_json());
        assert_eq!(back, l);
        assert_eq!(back.lists[0].name, "Ours");
        l.delete(&key);
        assert_eq!((l.playing.as_str(), l.lists.len()), (ALL, 0));
        assert_eq!(
            PresetLibrary::from_json("not json"),
            PresetLibrary::default()
        );
    }

    #[test]
    fn songs_keep_their_presets_and_the_app_s_old_file_reads() {
        let mut l = PresetLibrary::default();
        l.for_song("s1", Some("A/1.milk"));
        l.for_song("s2", Some("A/2.milk"));
        l.for_song("s2", None);
        assert_eq!(l.songs.get("s1").map(String::as_str), Some("A/1.milk"));
        assert!(!l.songs.contains_key("s2"));
        let old = r#"{"favorites":["A/1.milk"],"skipped":[],"lists":[{"id":"x","name":"Mine","presets":["A/2.milk"]}],
            "playing":"list:x","inOrder":["list:x"],"songs":{"s1":"A/1.milk"}}"#;
        let l = PresetLibrary::from_json(old);
        assert!(!l.shuffled("list:x") && l.playing == "list:x");
        assert_eq!((l.lists[0].name.as_str(), l.songs.len()), ("Mine", 1));
    }
}
