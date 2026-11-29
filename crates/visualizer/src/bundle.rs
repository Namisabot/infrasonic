// SPDX-License-Identifier: GPL-3.0-only
//! The full preset collection of the Lactea fork's releases, as its index `lactea-presets.json`
//! names it, and the checks an archive passes before a player keeps it: the size and SHA-256 the
//! index gives (checked while it downloads), and every file in it against the collection's own
//! `manifest.json`. An archive the user picks without a manifest only has to hold presets.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::{Archive, Collections};

/// The largest archive kept, and the most its files may unpack to.
pub const MAX_ARCHIVE: u64 = 128 << 20;
const MAX_EXPANDED: u64 = 512 << 20;
/// The largest manifest read.
const MAX_MANIFEST: u64 = 16 << 20;

/// Why a collection could not be kept.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Problem {
    /// The site did not deliver it.
    Unreachable,
    /// It cannot be read, or is not what its index or manifest says.
    Damaged,
    /// It is larger than a collection may be.
    TooLarge,
    /// It holds no presets.
    NoPresets,
    /// The storage refused it.
    Storage,
}

/// A [`Problem`] with what went wrong in detail.
pub type Failure = (Problem, String);

/// The collection's index, `lactea-presets.json`, as the Lactea fork's release has it.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct BundleIndex {
    pub version: u32,
    pub archive: String,
    pub sha256: String,
    pub bytes: u64,
    pub presets: u32,
}

fn is_sha256(s: &str) -> bool {
    s.len() == 64
        && s.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

impl BundleIndex {
    /// The index in `json`, if it is one of schema 1 that names its own archive.
    pub fn parse(json: &str) -> Option<Self> {
        #[derive(Deserialize)]
        struct Raw {
            schema: u32,
            #[serde(flatten)]
            index: BundleIndex,
        }
        let raw: Raw = serde_json::from_str(json).ok()?;
        let i = raw.index;
        (raw.schema == 1
            && i.version > 0
            && is_sha256(&i.sha256)
            && (1..=MAX_ARCHIVE).contains(&i.bytes)
            && i.archive == format!("lactea-presets-{}.zip", i.version))
        .then_some(i)
    }

    /// Its size in megabytes, with one decimal.
    pub fn megabytes(&self) -> String {
        format!("{:.1}", self.bytes as f64 / (1024.0 * 1024.0))
    }
}

/// SHA-256 of what was fed, as lower-case hex.
pub fn hex(hash: Sha256) -> String {
    hash.finalize().iter().map(|b| format!("{b:02x}")).collect()
}

/// A path that stays inside a collection: `presets/…`, `textures/…` or `NOTICE.md`.
fn safe(path: &str) -> bool {
    let parts: Vec<&str> = path.split('/').collect();
    path.len() <= 1024
        && !path.starts_with('/')
        && !path.contains('\\')
        && !path.chars().any(char::is_control)
        && parts
            .iter()
            .all(|p| !p.is_empty() && *p != "." && *p != "..")
        && (matches!(parts[0], "presets" | "textures") && parts.len() >= 2 || path == "NOTICE.md")
}

#[derive(Deserialize)]
struct Manifest {
    schema: u32,
    version: u32,
    presets: Vec<Listed>,
    textures: Vec<Listed>,
    notice: Listed,
}

#[derive(Deserialize)]
struct Listed {
    path: String,
    bytes: u64,
    sha256: String,
}

/// Check `archive` and say how many presets it holds. With a `manifest.json` (a collection of
/// the Lactea fork, of `version` if given) every file must be listed there with its size and
/// SHA-256 and nothing else may be in it; without one it only has to hold presets.
pub fn check(archive: &Arc<Archive>, version: Option<u32>) -> Result<usize, Failure> {
    let damaged = |e: String| (Problem::Damaged, e);
    let names: Vec<&str> = archive.names().collect();
    let Some(at) = names.iter().position(|n| *n == "manifest.json") else {
        if version.is_some() {
            return Err(damaged("no manifest".into()));
        }
        return presets(archive);
    };
    let text = archive.read(at, MAX_MANIFEST).map_err(damaged)?;
    let m: Manifest =
        serde_json::from_slice(&text).map_err(|e| damaged(format!("manifest: {e}")))?;
    if m.schema != 1 || version.is_some_and(|v| v != m.version) {
        return Err(damaged("manifest of another collection".into()));
    }
    let mut expected = HashMap::new();
    for l in m.presets.iter().chain(&m.textures).chain([&m.notice]) {
        if !safe(&l.path) || !is_sha256(&l.sha256) || expected.insert(l.path.as_str(), l).is_some()
        {
            return Err(damaged(format!("invalid manifest entry {}", l.path)));
        }
    }
    if expected.len() > crate::archive::MAX_ENTRIES {
        return Err((Problem::TooLarge, "too many files".into()));
    }
    let mut total = 0u64;
    let mut seen = HashSet::new();
    for (i, name) in names.iter().enumerate() {
        if name.ends_with('/') || *name == "manifest.json" {
            continue;
        }
        let l = expected
            .get(name)
            .ok_or_else(|| damaged(format!("unexpected file {name}")))?;
        if !seen.insert(*name) {
            return Err(damaged(format!("{name} is in it twice")));
        }
        total += l.bytes;
        if total > MAX_EXPANDED {
            return Err((Problem::TooLarge, "collection larger than allowed".into()));
        }
        let bytes = archive.read(i, l.bytes).map_err(damaged)?;
        let mut h = Sha256::new();
        h.update(&bytes);
        if bytes.len() as u64 != l.bytes || hex(h) != l.sha256 {
            return Err(damaged(format!("{name} does not match the manifest")));
        }
    }
    if seen.len() != expected.len() {
        return Err(damaged("files missing from the collection".into()));
    }
    presets(archive)
}

fn presets(archive: &Arc<Archive>) -> Result<usize, Failure> {
    match Collections::new(&[], vec![Arc::clone(archive)]).len() {
        0 => Err((Problem::NoPresets, "no presets in the archive".into())),
        n => Ok(n),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sha(b: &[u8]) -> String {
        let mut h = Sha256::new();
        h.update(b);
        hex(h)
    }

    fn manifest(files: &[(&str, &[u8])], version: u32) -> String {
        let entry = |(p, b): &(&str, &[u8])| {
            format!(
                "{{\"path\":\"{p}\",\"bytes\":{},\"sha256\":\"{}\"}}",
                b.len(),
                sha(b)
            )
        };
        let pick = |prefix: &str| {
            files
                .iter()
                .filter(|(p, _)| p.starts_with(prefix))
                .map(entry)
                .collect::<Vec<_>>()
                .join(",")
        };
        let notice = files
            .iter()
            .find(|(p, _)| *p == "NOTICE.md")
            .map(entry)
            .unwrap_or_default();
        format!(
            "{{\"schema\":1,\"version\":{version},\"presets\":[{}],\"textures\":[{}],\"notice\":{notice}}}",
            pick("presets/"),
            pick("textures/")
        )
    }

    fn open(files: &[(&str, &[u8])]) -> Arc<Archive> {
        Arc::new(Archive::open(Box::new(crate::archive::write(files))).expect("archive"))
    }

    #[test]
    fn the_index_names_its_own_archive() {
        let ok = r#"{"archive":"lactea-presets-1.zip","bytes":31454222,"expanded_bytes":112416346,"presets":9192,
            "schema":1,"sha256":"70363295b2bb2d50fa40f0e526bd3120c80718acd5d1d333520c447f476b0b22","textures":43,
            "url":"https://github.com/FionaPreroll/lactea/releases/download/presets-v1/lactea-presets-1.zip","version":1}"#;
        let i = BundleIndex::parse(ok).expect("index");
        assert_eq!(
            (i.archive.as_str(), i.megabytes()),
            ("lactea-presets-1.zip", "30.0".into())
        );
        for bad in [
            ok.replace("\"schema\":1", "\"schema\":2"),
            ok.replace("lactea-presets-1.zip\",\"bytes", "../x.zip\",\"bytes"),
            ok.replace("70363295", "XX363295"),
            ok.replace("31454222", "0"),
        ] {
            assert_eq!(BundleIndex::parse(&bad), None, "{bad}");
        }
    }

    #[test]
    fn a_collection_matches_its_manifest_file_by_file() {
        let files: Vec<(&str, &[u8])> = vec![
            ("NOTICE.md", b"notes"),
            ("presets/A/one.milk", b"[preset00]\n"),
            ("presets/B/two.milk", b"[preset00]\nzoom=1\n"),
            ("textures/x.png", b"png"),
        ];
        let m = manifest(&files, 3);
        let mut all = files.clone();
        all.push(("manifest.json", m.as_bytes()));
        assert_eq!(check(&open(&all), Some(3)), Ok(2));
        assert_eq!(check(&open(&all), None), Ok(2));
        let kind = |files: &[(&str, &[u8])], version| check(&open(files), version).map_err(|e| e.0);
        assert_eq!(
            kind(&all, Some(4)),
            Err(Problem::Damaged),
            "another version"
        );
        // a changed, an extra and a missing file
        let mut changed = all.clone();
        changed[1].1 = b"[preset00]\nzoom=2";
        assert!(check(&open(&changed), None).is_err());
        let mut extra = all.clone();
        extra.push(("presets/C/three.milk", b"x"));
        assert!(check(&open(&extra), None).is_err());
        let missing: Vec<_> = all
            .iter()
            .filter(|f| f.0 != "textures/x.png")
            .cloned()
            .collect();
        assert!(check(&open(&missing), None).is_err());
        // a file twice in place of a missing one
        let mut twice = missing.clone();
        twice.push(("NOTICE.md", b"notes"));
        assert_eq!(kind(&twice, Some(3)), Err(Problem::Damaged));
        let evil = manifest(&[("presets/../../x.milk", b"x")], 3);
        assert!(check(&open(&[("manifest.json", evil.as_bytes())]), None).is_err());
    }

    #[test]
    fn an_archive_of_its_own_needs_presets_only() {
        assert_eq!(
            check(&open(&[("mine.milk", b"x"), ("readme.txt", b"y")]), None),
            Ok(1)
        );
        assert_eq!(
            check(&open(&[("readme.txt", b"y")]), None).map_err(|e| e.0),
            Err(Problem::NoPresets)
        );
        assert!(
            check(&open(&[("mine.milk", b"x")]), Some(1)).is_err(),
            "the full collection needs its manifest"
        );
    }
}
