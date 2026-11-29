// SPDX-License-Identifier: GPL-3.0-only
//! Where the visualizer worker gets its archives: the player's site, and the browser's storage
//! (the origin private file system), which keeps the full collection, downloaded from the site
//! and checked, and the ZIP files the user picks. A worker may read files synchronously, so
//! stored archives are read at any offset without holding them in memory.

// The archives here are read on the worker's one thread, so they need not be `Send`.
#![allow(clippy::arc_with_non_send_sync)]

use std::sync::Arc;

use infrasonic_visualizer::bundle::{Failure, MAX_ARCHIVE, Problem, check, hex};
use infrasonic_visualizer::{Archive, ReadAt};
use js_sys::Uint8Array;
use sha2::{Digest, Sha256};
use wasm_bindgen::JsCast;
use wasm_bindgen_futures::JsFuture;
use web_sys::{
    Blob, DedicatedWorkerGlobalScope, File, FileReaderSync, FileSystemDirectoryHandle,
    FileSystemFileHandle, FileSystemSyncAccessHandle, Response,
};

use crate::js::{err as js_err, read_body};
use crate::protocol::{Source, Storing};
use crate::store::bundle_file;

/// The directory of the browser's storage (origin private file system) that holds the archives.
const STORE_DIR: &str = "visualizer";
/// The largest archive fetched into memory (the starter presets have 70 kB).
const MAX_FETCHED: usize = 8 << 20;
/// How much is copied at a time, and how often a download reports.
const CHUNK: u64 = 1 << 20;

fn scope() -> DedicatedWorkerGlobalScope {
    js_sys::global().unchecked_into()
}

fn damaged(e: String) -> Failure {
    (Problem::Damaged, e)
}

fn storage(e: String) -> Failure {
    (Problem::Storage, e)
}

/// The archives of `sources`, and the names of those that could not be read.
pub async fn open_all(sources: &[Source]) -> (Vec<Arc<Archive>>, Vec<String>) {
    let mut opened = Vec::new();
    let mut failed = Vec::new();
    for source in sources {
        let (name, data) = match source {
            Source::Url { url } => (url, fetched(url).await),
            Source::Stored { name } => (name, stored(name).await),
        };
        match data.and_then(Archive::open) {
            Ok(a) => opened.push(Arc::new(a)),
            Err(e) => {
                web_sys::console::warn_1(&format!("presets {name}: {e}").into());
                failed.push(name.clone());
            }
        }
    }
    (opened, failed)
}

/// The response to `url`, if the site answered it.
pub async fn get(url: &str) -> Result<Response, String> {
    let resp: Response = JsFuture::from(scope().fetch_with_str(url))
        .await
        .map_err(js_err)?
        .dyn_into()
        .map_err(js_err)?;
    if !resp.ok() {
        return Err(format!("HTTP {}", resp.status()));
    }
    Ok(resp)
}

/// An archive on the site, read into memory.
async fn fetched(url: &str) -> Result<Box<dyn ReadAt>, String> {
    let resp = get(url).await?;
    let buf = JsFuture::from(resp.array_buffer().map_err(js_err)?)
        .await
        .map_err(js_err)?;
    let bytes = Uint8Array::new(&buf);
    if bytes.length() as usize > MAX_FETCHED {
        return Err("too large".into());
    }
    Ok(Box::new(bytes.to_vec()))
}

/// An archive kept in the browser's storage.
async fn stored(name: &str) -> Result<Box<dyn ReadAt>, String> {
    let dir = store_dir(false).await?;
    let handle = file_handle(&dir, name, false).await?;
    Ok(Box::new(file_bytes(&handle).await?))
}

/// Delete an archive from the browser's storage.
pub async fn remove(name: &str) {
    if let Ok(dir) = store_dir(false).await {
        let _ = JsFuture::from(dir.remove_entry(name)).await;
    }
}

/// Download the full collection into the browser's storage and check it, telling `progress` how
/// it goes; its presets.
pub async fn install(
    url: &str,
    version: u32,
    sha256: &str,
    bytes: u64,
    progress: &dyn Fn(Storing),
) -> Result<usize, Failure> {
    let name = bundle_file(version);
    let result = async {
        let dir = store_dir(true).await.map_err(storage)?;
        let handle = file_handle(&dir, &name, true).await.map_err(storage)?;
        download(&handle, url, sha256, bytes, progress).await?;
        progress(Storing::Checking);
        let file = file_bytes(&handle).await.map_err(storage)?;
        let archive = Arc::new(Archive::open(Box::new(file)).map_err(damaged)?);
        check(&archive, Some(version))
    }
    .await;
    if result.is_err() {
        remove(&name).await;
    }
    result
}

/// Stream `url` into the file of `handle`: exactly `bytes` with SHA-256 `sha256`.
async fn download(
    handle: &FileSystemFileHandle,
    url: &str,
    sha256: &str,
    bytes: u64,
    progress: &dyn Fn(Storing),
) -> Result<(), Failure> {
    let unreachable = |e: String| (Problem::Unreachable, e);
    let resp = get(url).await.map_err(unreachable)?;
    let mut out = Writer::new(handle).await.map_err(storage)?;
    let mut hash = Sha256::new();
    let mut reported = 0;
    read_body(&resp, unreachable, |part| {
        let part = part.to_vec();
        if out.at + part.len() as u64 > bytes {
            return Err(damaged(
                "the collection is larger than its index says".into(),
            ));
        }
        hash.update(&part);
        out.write(&part).map_err(storage)?;
        if out.at - reported >= CHUNK {
            reported = out.at;
            progress(Storing::Loading {
                done: out.at,
                of: bytes,
            });
        }
        Ok(())
    })
    .await?;
    if out.at != bytes || hex(hash) != sha256 {
        return Err(damaged("the collection does not match its index".into()));
    }
    Ok(())
}

/// Keep the archive `file` the user picked, if it holds presets, telling `progress` how it goes:
/// its name in the storage and its presets.
pub async fn import(file: File, progress: &dyn Fn(Storing)) -> Result<(String, usize), Failure> {
    if file.size() as u64 > MAX_ARCHIVE {
        return Err((Problem::TooLarge, "the archive is too large".into()));
    }
    let source = FileBytes::new(file.clone()).map_err(damaged)?;
    let archive = FileBytes::new(file).map_err(damaged)?;
    let archive = Arc::new(Archive::open(Box::new(archive)).map_err(damaged)?);
    progress(Storing::Checking);
    let presets = check(&archive, None)?;
    let name = format!("own-{:x}.zip", js_sys::Date::now() as u64);
    let copied = async {
        let dir = store_dir(true).await.map_err(storage)?;
        let handle = file_handle(&dir, &name, true).await.map_err(storage)?;
        let mut out = Writer::new(&handle).await.map_err(storage)?;
        let mut buf = vec![0; CHUNK as usize];
        while out.at < source.size() {
            let n = (source.size() - out.at).min(CHUNK) as usize;
            source.read_at(out.at, &mut buf[..n]).map_err(damaged)?;
            out.write(&buf[..n]).map_err(storage)?;
        }
        Ok(())
    }
    .await;
    match copied {
        Ok(()) => Ok((name, presets)),
        Err(e) => {
            remove(&name).await;
            Err(e)
        }
    }
}

/// The directory in the browser's storage that holds the archives.
async fn store_dir(create: bool) -> Result<FileSystemDirectoryHandle, String> {
    let root: FileSystemDirectoryHandle =
        JsFuture::from(scope().navigator().storage().get_directory())
            .await
            .map_err(js_err)?
            .unchecked_into();
    let opts = web_sys::FileSystemGetDirectoryOptions::new();
    opts.set_create(create);
    Ok(
        JsFuture::from(root.get_directory_handle_with_options(STORE_DIR, &opts))
            .await
            .map_err(js_err)?
            .unchecked_into(),
    )
}

async fn file_handle(
    dir: &FileSystemDirectoryHandle,
    name: &str,
    create: bool,
) -> Result<FileSystemFileHandle, String> {
    let opts = web_sys::FileSystemGetFileOptions::new();
    opts.set_create(create);
    Ok(
        JsFuture::from(dir.get_file_handle_with_options(name, &opts))
            .await
            .map_err(js_err)?
            .unchecked_into(),
    )
}

/// The file behind `handle`, read synchronously (a worker may).
async fn file_bytes(handle: &FileSystemFileHandle) -> Result<FileBytes, String> {
    let file: File = JsFuture::from(handle.get_file())
        .await
        .map_err(js_err)?
        .unchecked_into();
    FileBytes::new(file)
}

/// A file of the browser's storage being written, closed when dropped.
struct Writer {
    access: FileSystemSyncAccessHandle,
    at: u64,
}

impl Writer {
    async fn new(handle: &FileSystemFileHandle) -> Result<Self, String> {
        let access: FileSystemSyncAccessHandle = JsFuture::from(handle.create_sync_access_handle())
            .await
            .map_err(js_err)?
            .unchecked_into();
        access.truncate_with_f64(0.0).map_err(js_err)?;
        Ok(Self { access, at: 0 })
    }

    fn write(&mut self, bytes: &[u8]) -> Result<(), String> {
        let opts = web_sys::FileSystemReadWriteOptions::new();
        opts.set_at(self.at as f64);
        let n = self
            .access
            .write_with_u8_array_and_options(bytes, &opts)
            .map_err(js_err)?;
        if n as usize != bytes.len() {
            return Err("the browser's storage is full".into());
        }
        self.at += bytes.len() as u64;
        Ok(())
    }
}

impl Drop for Writer {
    fn drop(&mut self) {
        let _ = self.access.flush();
        self.access.close();
    }
}

/// A browser `File`, read at any offset.
struct FileBytes {
    file: File,
    reader: FileReaderSync,
}

impl FileBytes {
    fn new(file: File) -> Result<Self, String> {
        Ok(Self {
            file,
            reader: FileReaderSync::new().map_err(js_err)?,
        })
    }
}

impl ReadAt for FileBytes {
    fn size(&self) -> u64 {
        self.file.size() as u64
    }

    fn read_at(&self, offset: u64, buf: &mut [u8]) -> Result<(), String> {
        let end = offset + buf.len() as u64;
        let blob: Blob = self
            .file
            .slice_with_f64_and_f64(offset as f64, end as f64)
            .map_err(js_err)?;
        let read = self.reader.read_as_array_buffer(&blob).map_err(js_err)?;
        let bytes = Uint8Array::new(&read);
        if bytes.length() as usize != buf.len() {
            return Err("read past the end of the archive".into());
        }
        bytes.copy_to(buf);
        Ok(())
    }
}
