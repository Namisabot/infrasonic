// SPDX-License-Identifier: GPL-3.0-only
//! Preset collections in ZIP archives, for hosts without a file system for them: the web player keeps the starter
//! presets, the full collection and the user's own archives in the browser's storage.
//!
//! Only what preset collections use is read: stored and deflated entries, no ZIP64, no encryption, no archives
//! spread over several files. Archives are outside input, so their directory, names and entries are bounded, and an
//! entry is only given out with the size and CRC-32 the directory lists. The module stands on its own, for the fuzz
//! target (`fuzz/fuzz_targets/archive.rs`).

use std::fmt;

/// `Send + Sync` where there are threads; nothing on the web, where a browser `File` is neither.
#[cfg(not(target_arch = "wasm32"))]
pub trait MaybeSendSync: Send + Sync {}
#[cfg(not(target_arch = "wasm32"))]
impl<T: Send + Sync + ?Sized> MaybeSendSync for T {}
#[cfg(target_arch = "wasm32")]
pub trait MaybeSendSync {}
#[cfg(target_arch = "wasm32")]
impl<T: ?Sized> MaybeSendSync for T {}

/// Bytes of an archive, read at any offset. The web player implements it for a browser `File` (read synchronously
/// in its worker); `Vec<u8>` holds an archive in memory.
pub trait ReadAt: MaybeSendSync {
    fn size(&self) -> u64;
    /// Fill `buf` with the bytes at `offset`.
    fn read_at(&self, offset: u64, buf: &mut [u8]) -> Result<(), String>;
}

impl ReadAt for Vec<u8> {
    fn size(&self) -> u64 {
        self.len() as u64
    }

    fn read_at(&self, offset: u64, buf: &mut [u8]) -> Result<(), String> {
        let start = usize::try_from(offset).map_err(|_| "offset out of range")?;
        let bytes = start
            .checked_add(buf.len())
            .and_then(|end| self.get(start..end))
            .ok_or("read past the end of the archive")?;
        buf.copy_from_slice(bytes);
        Ok(())
    }
}

/// An archive file, read at any offset.
#[cfg(not(target_arch = "wasm32"))]
struct FileAt {
    file: std::sync::Mutex<std::fs::File>,
    size: u64,
}

#[cfg(not(target_arch = "wasm32"))]
impl ReadAt for FileAt {
    fn size(&self) -> u64 {
        self.size
    }

    fn read_at(&self, offset: u64, buf: &mut [u8]) -> Result<(), String> {
        use std::io::{Read, Seek, SeekFrom};
        let mut f = self
            .file
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        f.seek(SeekFrom::Start(offset))
            .and_then(|_| f.read_exact(buf))
            .map_err(|e| e.to_string())
    }
}

/// Entries one archive may hold: the full collection has about 9,300.
pub const MAX_ENTRIES: usize = 60_000;
/// The largest central directory read.
const MAX_DIRECTORY: u64 = 16 << 20;
/// The longest entry name.
const MAX_NAME: usize = 1024;
/// End of central directory record, and the longest comment after it.
const END_LEN: usize = 22;
const MAX_COMMENT: usize = 0xffff;

/// An archive and the entries of its central directory.
pub struct Archive {
    data: Box<dyn ReadAt>,
    entries: Vec<Entry>,
}

impl fmt::Debug for Archive {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Archive")
            .field("bytes", &self.data.size())
            .field("entries", &self.entries.len())
            .finish()
    }
}

#[derive(Debug, Clone)]
struct Entry {
    name: String,
    method: u16,
    crc: u32,
    packed: u64,
    size: u64,
    /// Offset of the entry's local header.
    header: u64,
}

fn u16_at(b: &[u8], at: usize) -> u16 {
    u16::from_le_bytes([b[at], b[at + 1]])
}

fn u32_at(b: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]])
}

impl Archive {
    /// Read the central directory of the archive file at `path`; its entries are read from the
    /// file when they are needed.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn open_file(path: &std::path::Path) -> Result<Self, String> {
        let file = std::fs::File::open(path).map_err(|e| e.to_string())?;
        let size = file.metadata().map_err(|e| e.to_string())?.len();
        Self::open(Box::new(FileAt {
            file: std::sync::Mutex::new(file),
            size,
        }))
    }

    /// Read the central directory of the archive in `data`.
    pub fn open(data: Box<dyn ReadAt>) -> Result<Self, String> {
        let len = data.size();
        let tail_len = len.min((END_LEN + MAX_COMMENT) as u64) as usize;
        if tail_len < END_LEN {
            return Err("not a ZIP archive".into());
        }
        let mut tail = vec![0; tail_len];
        data.read_at(len - tail_len as u64, &mut tail)?;
        let end = (0..=tail_len - END_LEN)
            .rev()
            .find(|&i| {
                u32_at(&tail, i) == 0x0605_4b50
                    && i + END_LEN + usize::from(u16_at(&tail, i + 20)) == tail_len
            })
            .ok_or("not a ZIP archive")?;
        let e = &tail[end..];
        let count = usize::from(u16_at(e, 10));
        let (dir_len, dir_at) = (u64::from(u32_at(e, 12)), u64::from(u32_at(e, 16)));
        if u16_at(e, 4) != 0 || u16_at(e, 6) != 0 || usize::from(u16_at(e, 8)) != count {
            return Err("archives in several parts are not supported".into());
        }
        if count == 0xffff || dir_len == 0xffff_ffff || dir_at == 0xffff_ffff {
            return Err("ZIP64 archives are not supported".into());
        }
        if count > MAX_ENTRIES || dir_len > MAX_DIRECTORY {
            return Err("too many entries".into());
        }
        if dir_at + dir_len > len - tail_len as u64 + end as u64 {
            return Err("damaged ZIP archive".into());
        }
        let mut dir = vec![0; dir_len as usize];
        data.read_at(dir_at, &mut dir)?;
        let mut entries = Vec::with_capacity(count);
        let mut at = 0;
        for _ in 0..count {
            let fixed = dir.get(at..at + 46).ok_or("damaged ZIP directory")?;
            if u32_at(fixed, 0) != 0x0201_4b50 {
                return Err("damaged ZIP directory".into());
            }
            let flags = u16_at(fixed, 8);
            let (name_len, extra_len, comment_len) = (
                usize::from(u16_at(fixed, 28)),
                usize::from(u16_at(fixed, 30)),
                usize::from(u16_at(fixed, 32)),
            );
            let name = dir
                .get(at + 46..at + 46 + name_len)
                .ok_or("damaged ZIP directory")?;
            if name_len > MAX_NAME {
                return Err("entry name too long".into());
            }
            let entry = Entry {
                name: String::from_utf8_lossy(name).into_owned(),
                method: u16_at(fixed, 10),
                crc: u32_at(fixed, 16),
                packed: u64::from(u32_at(fixed, 20)),
                size: u64::from(u32_at(fixed, 24)),
                header: u64::from(u32_at(fixed, 42)),
            };
            if flags & 1 != 0 {
                return Err(format!("{} is encrypted", entry.name));
            }
            if entry.packed == 0xffff_ffff
                || entry.size == 0xffff_ffff
                || entry.header == 0xffff_ffff
            {
                return Err("ZIP64 archives are not supported".into());
            }
            at += 46 + name_len + extra_len + comment_len;
            entries.push(entry);
        }
        Ok(Self { data, entries })
    }

    /// Names of the entries, in the order of the directory (folders end with `/`).
    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.entries.iter().map(|e| e.name.as_str())
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// The size entry `index` unpacks to, as the directory lists it.
    pub fn size(&self, index: usize) -> Option<u64> {
        self.entries.get(index).map(|e| e.size)
    }

    /// Unpack entry `index`, if it is at most `max` bytes.
    pub fn read(&self, index: usize, max: u64) -> Result<Vec<u8>, String> {
        let e = self.entries.get(index).ok_or("no such entry")?;
        if e.size > max {
            return Err(format!("{} is too large", e.name));
        }
        let mut local = [0; 30];
        self.data.read_at(e.header, &mut local)?;
        if u32_at(&local, 0) != 0x0403_4b50 {
            return Err(format!("damaged entry {}", e.name));
        }
        let skip = 30 + u64::from(u16_at(&local, 26)) + u64::from(u16_at(&local, 28));
        let start = e.header + skip;
        if start + e.packed > self.data.size() {
            return Err(format!("damaged entry {}", e.name));
        }
        let bytes = match e.method {
            0 if e.packed == e.size => {
                let mut b = vec![0; e.size as usize];
                self.data.read_at(start, &mut b)?;
                b
            }
            8 if e.packed <= e.size.saturating_mul(2).saturating_add(64) => {
                let mut packed = vec![0; e.packed as usize];
                self.data.read_at(start, &mut packed)?;
                miniz_oxide::inflate::decompress_to_vec_with_limit(&packed, e.size as usize)
                    .map_err(|_| format!("damaged entry {}", e.name))?
            }
            0 | 8 => return Err(format!("damaged entry {}", e.name)),
            m => {
                return Err(format!(
                    "{}: compression method {m} is not supported",
                    e.name
                ));
            }
        };
        if bytes.len() as u64 != e.size || crc32fast::hash(&bytes) != e.crc {
            return Err(format!("damaged entry {}", e.name));
        }
        Ok(bytes)
    }
}

/// The bytes of a ZIP archive of `files`, the first one stored, the others deflated: for the
/// tests here and in the hosts that read archives.
pub fn write(files: &[(&str, &[u8])]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut dir = Vec::new();
    for (i, (name, data)) in files.iter().enumerate() {
        let (method, packed) = if i == 0 {
            (0u16, data.to_vec())
        } else {
            (8, miniz_oxide::deflate::compress_to_vec(data, 6))
        };
        let crc = crc32fast::hash(data);
        let header = out.len() as u32;
        let common = |sig: u32, out: &mut Vec<u8>, central: bool| {
            out.extend(sig.to_le_bytes());
            if central {
                out.extend(20u16.to_le_bytes());
            }
            out.extend(20u16.to_le_bytes());
            out.extend(0u16.to_le_bytes());
            out.extend(method.to_le_bytes());
            out.extend([0; 4]);
            out.extend(crc.to_le_bytes());
            out.extend((packed.len() as u32).to_le_bytes());
            out.extend((data.len() as u32).to_le_bytes());
            out.extend((name.len() as u16).to_le_bytes());
            out.extend(0u16.to_le_bytes());
        };
        common(0x0403_4b50, &mut out, false);
        out.extend(name.as_bytes());
        out.extend(&packed);
        common(0x0201_4b50, &mut dir, true);
        dir.extend([0; 10]);
        dir.extend(header.to_le_bytes());
        dir.extend(name.as_bytes());
    }
    let at = out.len() as u32;
    let n = files.len() as u16;
    out.extend(&dir);
    out.extend(0x0605_4b50u32.to_le_bytes());
    out.extend([0; 4]);
    out.extend(n.to_le_bytes());
    out.extend(n.to_le_bytes());
    out.extend((dir.len() as u32).to_le_bytes());
    out.extend(at.to_le_bytes());
    out.extend(0u16.to_le_bytes());
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_an_archive_file_where_it_lies() {
        let dir = tempfile::tempdir().expect("tmp");
        let path = dir.path().join("presets.zip");
        std::fs::write(&path, write(&[("a.milk", b"one"), ("b.milk", b"two")])).expect("write");
        let a = Archive::open_file(&path).expect("open");
        assert_eq!(a.names().collect::<Vec<_>>(), ["a.milk", "b.milk"]);
        assert_eq!(a.read(1, 10).expect("read"), b"two");
        assert!(Archive::open_file(&dir.path().join("none.zip")).is_err());
    }

    #[test]
    fn reads_stored_and_deflated_entries() {
        let milk = b"[preset00]\nzoom=1.01\n".repeat(50);
        let a = Archive::open(Box::new(write(&[
            ("NOTICE.md", b"notes"),
            ("presets/A/one.milk", &milk),
        ])))
        .expect("archive");
        assert_eq!(
            a.names().collect::<Vec<_>>(),
            ["NOTICE.md", "presets/A/one.milk"]
        );
        assert_eq!(a.read(0, 100).expect("stored"), b"notes");
        assert_eq!(a.read(1, 1 << 20).expect("deflated"), milk);
        assert_eq!(a.size(1), Some(milk.len() as u64));
        assert!(a.read(1, 10).is_err(), "larger than allowed");
        assert!(a.read(2, 10).is_err());
    }

    #[test]
    fn damage_is_an_error_and_no_panic() {
        let good = write(&[("a.milk", b"x"), ("b.milk", b"[preset00]\nzoom=1\n")]);
        assert!(Archive::open(Box::new(Vec::new())).is_err());
        assert!(Archive::open(Box::new(b"not a zip at all, but long enough".to_vec())).is_err());
        // A changed byte in the data fails the CRC check; anywhere else it may fail to open.
        for i in 0..good.len() {
            let mut bad = good.clone();
            bad[i] ^= 0x55;
            if let Ok(a) = Archive::open(Box::new(bad)) {
                for e in 0..a.len() {
                    let _ = a.read(e, 1 << 20);
                }
            }
        }
        let mut bad = good.clone();
        let data = good.iter().position(|&b| b == b'x').expect("stored byte");
        bad[data] = b'y';
        let a = Archive::open(Box::new(bad)).expect("directory intact");
        assert!(a.read(0, 10).is_err());
        // Every shorter archive is refused or reads as damaged.
        for n in 0..good.len() {
            if let Ok(a) = Archive::open(Box::new(good[..n].to_vec())) {
                assert!((0..a.len()).any(|e| a.read(e, 1 << 20).is_err()));
            }
        }
    }
}
