// SPDX-License-Identifier: GPL-3.0-only
//! The presets of the collections the visualizer reads, and their textures.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use lactea::{Image, TextureProvider};

use crate::archive::Archive;

/// Preset collections: directories with `presets/` (`.milk` files, subfolders too) and `textures/`, or ZIP archives
/// laid out the same way (or holding just `.milk` files). A preset is known by its path below `presets/`, such as
/// `Fractal/Name.milk`, so that favourites and lists outlast an update of the collection. Later collections win when
/// two hold a preset or a texture of the same name.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Collections {
    roots: Vec<Root>,
    /// Preset ids and where they are, sorted by id.
    presets: Vec<(String, Location)>,
}

#[derive(Debug, Clone)]
enum Root {
    Dir(PathBuf),
    Archive(Arc<Archive>),
}

impl PartialEq for Root {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Dir(a), Self::Dir(b)) => a == b,
            (Self::Archive(a), Self::Archive(b)) => Arc::ptr_eq(a, b),
            _ => false,
        }
    }
}

impl Eq for Root {}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Location {
    File(PathBuf),
    /// Entry `.1` of the archive `roots[.0]`.
    Entry(usize, usize),
}

/// Presets one collection may hold: the bundles hold about 9,000.
const MAX_PRESETS: usize = 50_000;
/// Directory levels searched below `presets/` (the bundles use one level of categories).
const MAX_DEPTH: usize = 4;
/// Largest preset file read; the largest of the Cream of the Crop collection has 120 KB.
pub(crate) const MAX_PRESET_BYTES: u64 = 1 << 20;

impl Collections {
    /// The presets of the directories `dirs` and then of the archives `archives` (see
    /// [`Archive::open`]), found now; directories that do not exist are skipped.
    pub fn new(dirs: &[PathBuf], archives: Vec<Arc<Archive>>) -> Self {
        let roots: Vec<Root> = (dirs.iter().cloned().map(Root::Dir))
            .chain(archives.into_iter().map(Root::Archive))
            .collect();
        let mut presets = Vec::new();
        for (i, root) in roots.iter().enumerate().rev() {
            match root {
                Root::Dir(dir) => find_presets(&dir.join("presets"), "", 0, &mut presets),
                Root::Archive(a) => {
                    for (entry, name) in a.names().enumerate() {
                        if let Some(id) = archive_preset_id(name) {
                            presets.push((id.to_owned(), Location::Entry(i, entry)));
                        }
                    }
                }
            }
            if presets.len() >= MAX_PRESETS {
                break;
            }
        }
        // stable: of two with the same id, the one of the later collection stays
        presets.sort_by(|a, b| a.0.cmp(&b.0));
        presets.dedup_by(|a, b| a.0 == b.0);
        presets.truncate(MAX_PRESETS);
        Self { roots, presets }
    }

    /// Ids of the presets, sorted.
    pub fn ids(&self) -> impl Iterator<Item = &str> {
        self.presets.iter().map(|(id, _)| id.as_str())
    }

    pub fn len(&self) -> usize {
        self.presets.len()
    }

    pub fn is_empty(&self) -> bool {
        self.presets.is_empty()
    }

    pub fn contains(&self, id: &str) -> bool {
        self.find(id).is_some()
    }

    fn find(&self, id: &str) -> Option<&Location> {
        let i = self
            .presets
            .binary_search_by(|(p, _)| p.as_str().cmp(id))
            .ok()?;
        Some(&self.presets[i].1)
    }

    /// The text of preset `id`.
    pub(crate) fn read(&self, id: &str) -> Result<Vec<u8>, String> {
        match self.find(id).ok_or("no such preset")? {
            Location::File(path) => read_preset(path),
            Location::Entry(root, entry) => match &self.roots[*root] {
                Root::Archive(a) => a.read(*entry, MAX_PRESET_BYTES),
                Root::Dir(_) => Err("no such preset".into()),
            },
        }
    }

    /// Collections that hold presets of these ids, for the tests.
    #[cfg(test)]
    pub(crate) fn of(ids: &[&str]) -> Self {
        let mut presets: Vec<_> = ids
            .iter()
            .map(|id| ((*id).to_owned(), Location::File(PathBuf::from(id))))
            .collect();
        presets.sort_by(|a, b| a.0.cmp(&b.0));
        Self {
            roots: Vec::new(),
            presets,
        }
    }

    /// The textures of the collections, for the engine; none decodes to more than `limit` bytes.
    pub(crate) fn textures(&self, limit: u64) -> Box<dyn TextureProvider> {
        let dirs: Vec<PathBuf> = self
            .roots
            .iter()
            .rev()
            .filter_map(|r| match r {
                Root::Dir(d) => Some(d.join("textures")).filter(|d| d.is_dir()),
                Root::Archive(_) => None,
            })
            .collect();
        let mut files = Vec::new();
        for root in self.roots.iter().rev() {
            if let Root::Archive(a) = root {
                for (entry, name) in a.names().enumerate() {
                    if let Some(key) = texture_key(name) {
                        files.push((key, Arc::clone(a), entry));
                    }
                }
            }
        }
        let mut pool: Vec<String> = files.iter().map(|f| f.0.clone()).collect();
        let dirs = lactea_host::DirTextures::new(&dirs).with_decode_limit(limit);
        pool.extend(dirs.random_pool());
        pool.sort();
        Box::new(Textures {
            files,
            dirs,
            pool,
            limit,
        })
    }
}

/// Textures of archives by name, before those of directories.
struct Textures {
    /// (lowercase name without extension, archive, entry), the later collection first.
    files: Vec<(String, Arc<Archive>, usize)>,
    dirs: lactea_host::DirTextures,
    pool: Vec<String>,
    limit: u64,
}

impl TextureProvider for Textures {
    fn load(&mut self, name: &str) -> Option<Image> {
        let base = name.rsplit(['/', '\\']).next().unwrap_or(name);
        let key = texture_key(base).unwrap_or_else(|| base.to_ascii_lowercase());
        self.files
            .iter()
            .filter(|(n, _, _)| *n == key)
            .find_map(|(_, a, entry)| {
                let bytes = a.read(*entry, self.limit).ok()?;
                lactea_host::decode_image_with_limit(&bytes, self.limit).ok()
            })
            .or_else(|| self.dirs.load(name))
    }

    fn random_pool(&self) -> Vec<String> {
        self.pool.clone()
    }
}

/// The id of an archive entry that is a preset: its path less a leading `presets/`.
fn archive_preset_id(name: &str) -> Option<&str> {
    let id = name.strip_prefix("presets/").unwrap_or(name);
    let ok = id
        .rsplit_once('.')
        .is_some_and(|(_, x)| x.eq_ignore_ascii_case("milk"))
        && id.split('/').count() <= MAX_DEPTH + 1
        && !id.split('/').any(|p| p.is_empty() || p == "." || p == "..");
    ok.then_some(id)
}

/// The name presets know an archive's texture by: the file name, lowercase, without its extension.
fn texture_key(name: &str) -> Option<String> {
    let base = name.rsplit(['/', '\\']).next()?.to_ascii_lowercase();
    let (stem, ext) = base.rsplit_once('.')?;
    lactea_host::TEXTURE_EXTENSIONS
        .contains(&ext)
        .then(|| stem.to_owned())
        .filter(|s| !s.is_empty())
}

/// Add the presets in `dir` to `out`, with ids that start with `prefix`.
fn find_presets(dir: &Path, prefix: &str, depth: usize, out: &mut Vec<(String, Location)>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for e in entries.flatten() {
        if out.len() >= MAX_PRESETS {
            return;
        }
        // no symlinks: a collection is a plain directory tree the app wrote itself
        let Ok(kind) = e.file_type() else { continue };
        let path = e.path();
        let id = format!("{prefix}{}", e.file_name().to_string_lossy());
        if kind.is_dir() && depth < MAX_DEPTH {
            find_presets(&path, &format!("{id}/"), depth + 1, out);
        } else if kind.is_file()
            && path
                .extension()
                .is_some_and(|x| x.eq_ignore_ascii_case("milk"))
            && e.metadata().is_ok_and(|m| m.len() <= MAX_PRESET_BYTES)
        {
            out.push((id, Location::File(path)));
        }
    }
}

fn read_preset(path: &Path) -> Result<Vec<u8>, String> {
    use std::io::Read;
    let file = std::fs::File::open(path).map_err(|e| e.to_string())?;
    let mut bytes = Vec::new();
    file.take(MAX_PRESET_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    if bytes.len() as u64 > MAX_PRESET_BYTES {
        return Err("preset file too large".into());
    }
    Ok(bytes)
}

/// The name of preset `id`: its file name without `.milk`; the scenes' ids as they are.
pub fn preset_name(id: &str) -> &str {
    let base = id.rsplit('/').next().unwrap_or(id);
    match base.len().checked_sub(5) {
        Some(n) if base.is_char_boundary(n) && base[n..].eq_ignore_ascii_case(".milk") => {
            &base[..n]
        }
        _ => base,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::archive::write as zip;

    fn touch(p: &Path, bytes: usize) {
        std::fs::create_dir_all(p.parent().expect("parent")).expect("mkdir");
        std::fs::write(p, vec![b'x'; bytes]).expect("write");
    }

    #[test]
    fn finds_presets_in_category_folders_of_every_collection() {
        let a = tempfile::tempdir().expect("tmp");
        let b = tempfile::tempdir().expect("tmp");
        touch(&a.path().join("presets/one.milk"), 10);
        touch(&a.path().join("presets/Fractal/two.MILK"), 10);
        touch(&a.path().join("presets/Dancer/three.milk"), 10);
        touch(&a.path().join("presets/notes.txt"), 10);
        touch(&b.path().join("presets/Dancer/three.milk"), 20);
        touch(
            &b.path().join("presets/huge.milk"),
            MAX_PRESET_BYTES as usize + 1,
        );
        let c = Collections::new(
            &[a.path().into(), b.path().into(), "/nonexistent".into()],
            Vec::new(),
        );
        let ids: Vec<&str> = c.ids().collect();
        assert_eq!(ids, ["Dancer/three.milk", "Fractal/two.MILK", "one.milk"]);
        // the later collection wins
        assert_eq!(c.read("Dancer/three.milk").expect("read").len(), 20);
        assert!(!c.contains("Dancer/four.milk"));
        assert_eq!(preset_name("Dancer/three.milk"), "three");
        assert_eq!(preset_name("loose.MILK"), "loose");
        assert_eq!(preset_name(crate::OSCILLOSCOPE), crate::OSCILLOSCOPE);
    }

    #[test]
    fn archives_hold_presets_with_or_without_the_presets_folder() {
        let bundle = Archive::open(Box::new(zip(&[
            ("NOTICE.md", b"notes"),
            ("presets/", b""),
            ("presets/Dancer/one.milk", b"[preset00]\n"),
            ("presets/Dancer/two.milk", b"[preset00]\nzoom=1\n"),
            ("textures/Clouds.JPG", b"not decoded here"),
        ])))
        .expect("bundle");
        let own = Archive::open(Box::new(zip(&[
            ("Dancer/two.milk", b"mine"),
            ("loose.milk", b"loose"),
            ("../evil.milk", b"no"),
        ])))
        .expect("own");
        let c = Collections::new(&[], vec![Arc::new(bundle), Arc::new(own)]);
        let ids: Vec<&str> = c.ids().collect();
        assert_eq!(ids, ["Dancer/one.milk", "Dancer/two.milk", "loose.milk"]);
        assert_eq!(c.read("Dancer/two.milk").expect("read"), b"mine");
        assert_eq!(c.read("Dancer/one.milk").expect("read"), b"[preset00]\n");
        assert_eq!(c.textures(1 << 20).random_pool(), ["clouds"]);
        assert_eq!(c, c.clone());
        assert_ne!(c, Collections::default());
    }
}
