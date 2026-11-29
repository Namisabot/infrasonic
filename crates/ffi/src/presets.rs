// SPDX-License-Identifier: GPL-3.0-only
//! The visualizer's presets for the app, from crates/visualizer as every player has them: the
//! preset library (kept in the app's data directory), the full collection's index and the check
//! of a downloaded collection, the names and categories of presets, and the cover's colours.

use std::collections::HashMap;
use std::path::Path;

use infrasonic_visualizer::Archive;
use infrasonic_visualizer::bundle::{self, BundleIndex};
use infrasonic_visualizer::library::{self, PresetLibrary as Library};

use crate::app::{Infrasonic, write_json};
use crate::{FfiError, Result};

/// The file in the data directory that keeps the library.
const LIBRARY_FILE: &str = "presets.json";

/// The library kept in `data_dir`; an empty one if there is none.
pub(crate) fn load(data_dir: &Path) -> Library {
    std::fs::read_to_string(data_dir.join(LIBRARY_FILE))
        .map(|json| Library::from_json(&json))
        .unwrap_or_default()
}

/// A preset list of the user's own: presets in the order they were put.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct PresetList {
    pub id: String,
    pub name: String,
    pub presets: Vec<String>,
}

/// The preset library: favourites, skipped presets, the user's lists, the list that plays and the
/// lists played in their order (by key: `all`, `favorites`, `builtin`, `category:<folder>` or
/// `list:<id>`), and the preset given to each song (by song id).
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct PresetLibrary {
    pub favorites: Vec<String>,
    pub skipped: Vec<String>,
    pub lists: Vec<PresetList>,
    pub playing: String,
    pub in_order: Vec<String>,
    pub songs: HashMap<String, String>,
}

impl From<&Library> for PresetLibrary {
    fn from(l: &Library) -> Self {
        Self {
            favorites: l.favorites.iter().cloned().collect(),
            skipped: l.skipped.iter().cloned().collect(),
            lists: l
                .lists
                .iter()
                .map(|p| PresetList {
                    id: p.id.clone(),
                    name: p.name.clone(),
                    presets: p.presets.clone(),
                })
                .collect(),
            playing: l.playing.clone(),
            in_order: l.in_order.iter().cloned().collect(),
            songs: l
                .songs
                .iter()
                .map(|(k, v)| (k.clone(), v.clone()))
                .collect(),
        }
    }
}

/// A change to the preset library, lists by their key.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
pub enum PresetChange {
    Favorite {
        id: String,
        on: bool,
    },
    Skip {
        id: String,
        on: bool,
    },
    /// Give `song` the preset `id`, or none.
    ForSong {
        song: String,
        id: Option<String>,
    },
    /// A new, empty list `list:<id>`; none if there are too many or the name is empty.
    NewList {
        id: String,
        name: String,
    },
    Rename {
        key: String,
        name: String,
    },
    Delete {
        key: String,
    },
    /// Add `ids` at the end of the list, those it does not hold yet.
    Add {
        key: String,
        ids: Vec<String>,
    },
    Remove {
        key: String,
        id: String,
    },
    Move {
        key: String,
        from: u32,
        to: u32,
    },
    Play {
        key: String,
    },
    Shuffle {
        key: String,
        on: bool,
    },
}

impl PresetChange {
    fn apply(self, l: &mut Library) {
        match self {
            Self::Favorite { id, on } => l.favorite(&id, on),
            Self::Skip { id, on } => l.skip(&id, on),
            Self::ForSong { song, id } => l.for_song(&song, id.as_deref()),
            Self::NewList { id, name } => {
                l.new_list(&name, &id);
            }
            Self::Rename { key, name } => l.rename(&key, &name),
            Self::Delete { key } => l.delete(&key),
            Self::Add { key, ids } => l.add(&key, &ids),
            Self::Remove { key, id } => l.remove(&key, &id),
            Self::Move { key, from, to } => l.move_preset(&key, from as usize, to as usize),
            Self::Play { key } => l.play(&key),
            Self::Shuffle { key, on } => l.shuffle(&key, on),
        }
    }
}

#[uniffi::export]
impl Infrasonic {
    pub fn preset_library(&self) -> PresetLibrary {
        PresetLibrary::from(&*self.presets.lock())
    }

    /// Change the library in memory; [`Self::save_preset_library`] keeps it.
    pub fn change_preset_library(&self, changes: Vec<PresetChange>) -> PresetLibrary {
        let mut l = self.presets.lock();
        for c in changes {
            c.apply(&mut l);
        }
        PresetLibrary::from(&*l)
    }

    /// Write the library as it is now to the data directory.
    pub fn save_preset_library(&self) -> Result<()> {
        let l = self.presets.lock().clone();
        write_json(&self.data_dir.join(LIBRARY_FILE), &l)
    }

    /// The presets of the list `key`, in its order, of those the visualizer has.
    pub fn preset_list(&self, key: String) -> Vec<String> {
        self.presets
            .lock()
            .presets(&key, &self.visualizer.presets())
    }

    /// The presets the list `key` plays: not skipped, in `all` the scenes only if `scenes_in_all`.
    pub fn playable_presets(&self, key: String, scenes_in_all: bool) -> Vec<String> {
        let all = self.visualizer.presets();
        self.presets.lock().playable(&key, &all, scenes_in_all)
    }

    /// The categories of the visualizer's presets (their first folders), for the lists `category:…`.
    pub fn preset_categories(&self) -> Vec<String> {
        let mut c: Vec<String> = self
            .visualizer
            .presets()
            .iter()
            .filter_map(|id| library::top_category(id).map(str::to_owned))
            .collect();
        c.dedup();
        c
    }

    /// Play the list of the library that plays, in its order or shuffled.
    pub fn visualizer_play_library(&self, scenes_in_all: bool) {
        let order = self
            .presets
            .lock()
            .order(&self.visualizer.presets(), scenes_in_all);
        self.visualizer.set_order(order);
    }
}

/// The full preset collection as its index `lactea-presets.json` names it.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct PresetBundle {
    pub version: i32,
    /// The archive's file name in the release, such as `lactea-presets-3.zip`.
    pub archive: String,
    pub sha256: String,
    pub bytes: i64,
    pub presets: i32,
    /// Its size in megabytes, with one decimal.
    pub megabytes: String,
}

/// The index in `json`, if it is one that names its own archive.
#[uniffi::export]
pub fn preset_bundle(json: String) -> Option<PresetBundle> {
    let i = BundleIndex::parse(&json)?;
    Some(PresetBundle {
        version: i32::try_from(i.version).ok()?,
        megabytes: i.megabytes(),
        sha256: i.sha256,
        bytes: i64::try_from(i.bytes).ok()?,
        presets: i32::try_from(i.presets).ok()?,
        archive: i.archive,
    })
}

/// Check the downloaded collection `version` at `path` against its manifest, file by file; the
/// number of its presets.
#[uniffi::export]
pub fn check_preset_bundle(path: String, version: i32) -> Result<u32> {
    let failed = |reason: String| FfiError::Other { reason };
    let archive = Archive::open_file(Path::new(&path)).map_err(failed)?;
    let n = bundle::check(&std::sync::Arc::new(archive), u32::try_from(version).ok())
        .map_err(|(_, e)| failed(e))?;
    Ok(u32::try_from(n).unwrap_or(u32::MAX))
}

/// The name of preset `id`: its file name without `.milk`; the scenes' ids as they are.
#[uniffi::export]
pub fn preset_name(id: String) -> String {
    infrasonic_visualizer::preset_name(&id).to_owned()
}

/// Where preset `id` belongs: its folders, such as "Dancer › Lasers"; none for the scenes.
#[uniffi::export]
pub fn preset_category(id: String) -> Option<String> {
    library::preset_category(&id)
}

/// Two colours of a cover, as 0xRRGGBB: a dark one from its shadows and a bright one from its
/// most colourful light.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Record)]
pub struct CoverColours {
    pub dark: u32,
    pub bright: u32,
}

/// The colours of a cover from its pixels (as Android's `Bitmap.getPixels` gives them, ARGB).
#[uniffi::export]
pub fn cover_colours(pixels: Vec<i32>) -> CoverColours {
    let rgba: Vec<u8> = pixels
        .iter()
        .flat_map(|&c| {
            let [a, r, g, b] = (c as u32).to_be_bytes();
            [r, g, b, a]
        })
        .collect();
    let (dark, bright) = infrasonic_visualizer::cover_colours(&rgba);
    let rgb = |[r, g, b]: [u8; 3]| u32::from_be_bytes([0, r, g, b]);
    CoverColours {
        dark: rgb(dark),
        bright: rgb(bright),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn changes_reach_the_library_and_its_file() {
        let dir = tempfile::tempdir().expect("tmp");
        let core = Infrasonic::with_null_output(
            dir.path().join("data").display().to_string(),
            dir.path().join("cache").display().to_string(),
            1.0,
        )
        .expect("core");
        let l = core.change_preset_library(vec![
            PresetChange::NewList {
                id: "x".into(),
                name: "Mine".into(),
            },
            PresetChange::Add {
                key: "list:x".into(),
                ids: vec!["A/1.milk".into()],
            },
            PresetChange::Favorite {
                id: "A/1.milk".into(),
                on: true,
            },
            PresetChange::ForSong {
                song: "s1".into(),
                id: Some("A/1.milk".into()),
            },
        ]);
        assert_eq!(l.lists[0].presets, ["A/1.milk"]);
        assert_eq!(l.favorites, ["A/1.milk"]);
        core.save_preset_library().expect("save");
        assert_eq!(PresetLibrary::from(&load(&dir.path().join("data"))), l);
    }

    #[test]
    fn collections_come_from_directories_and_archives() {
        let dir = tempfile::tempdir().expect("tmp");
        let starter = dir.path().join("starter");
        std::fs::create_dir_all(starter.join("presets/A")).expect("mkdir");
        std::fs::write(starter.join("presets/A/1.milk"), "[preset00]\n").expect("write");
        let zip = dir.path().join("lactea-presets-1.zip");
        let files: &[(&str, &[u8])] = &[("presets/B/2.milk", b"[preset00]\n")];
        std::fs::write(&zip, infrasonic_visualizer::archive::write(files)).expect("write");
        let core = Infrasonic::with_null_output(
            dir.path().join("data").display().to_string(),
            dir.path().join("cache").display().to_string(),
            1.0,
        )
        .expect("core");
        let path = |p: &Path| p.display().to_string();
        let roots = vec![
            path(&starter),
            path(&zip),
            path(&dir.path().join("none.zip")),
        ];
        assert_eq!(core.visualizer_set_collections(roots), 2);
        assert_eq!(core.preset_categories(), ["A", "B"]);
        assert!(
            check_preset_bundle(path(&zip), 1).is_err(),
            "the full collection needs its manifest"
        );
    }

    #[test]
    fn a_cover_s_pixels_come_as_android_has_them() {
        let argb = |r: u32, g: u32, b: u32| (0xFF00_0000 | r << 16 | g << 8 | b) as i32;
        // dark blue shadows; in the light, a little strong red among much pale gray
        let mut pixels = vec![argb(10, 10, 40); 50];
        pixels.extend([argb(200, 200, 200); 40]);
        pixels.extend([argb(250, 40, 20); 10]);
        let c = cover_colours(pixels);
        assert_eq!(c.dark, 0x17_17_5A, "blue, brought to 90");
        let [_, r, g, b] = c.bright.to_be_bytes();
        assert!(r == 255 && g < 128 && b < 128, "red, brought to 255");
        assert_eq!(
            cover_colours(vec![argb(0, 0, 0); 4]),
            CoverColours {
                dark: 0x5A_5A_5A,
                bright: 0xFF_FF_FF
            },
            "all black still gives colours, gray ones"
        );
        assert_eq!(preset_name("Dancer/Lasers/A.milk".into()), "A");
        assert_eq!(
            preset_category("Dancer/Lasers/A.milk".into()).as_deref(),
            Some("Dancer › Lasers")
        );
    }
}
