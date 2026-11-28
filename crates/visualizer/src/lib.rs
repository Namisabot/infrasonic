// SPDX-License-Identifier: GPL-3.0-only
//! Music visualizer: MilkDrop presets rendered by the [Lactea](https://github.com/FionaPreroll/lactea) engine from
//! the audio infrasonic plays.
//!
//! The samples come from the playback engine's [`Scope`] (no microphone, no screen capture), so the picture follows
//! exactly what is heard. A [`Visualizer`] renders on a thread of its own into a window the host hands over with
//! [`Visualizer::attach`] (an Android `Surface`), and stops when it is detached. Presets are read from collection
//! directories ([`Visualizer::set_collections`]): the starter presets the app ships and an optional downloaded
//! bundle.
//!
//! Presets are code. The Lactea fork bounds what one can do (nesting depth, expression loops and memory, shader
//! loops, image decodes); [`Limits::phone`] tightens those bounds for phones, and a preset that fails to load or
//! exceeds them is skipped.

mod playlist;
mod render;

use std::path::PathBuf;
use std::sync::Arc;
use std::thread::JoinHandle;

use crossbeam_channel::Sender;
use infrasonic_engine::scope::Scope;
use parking_lot::Mutex;
pub use playlist::Collections;
use wgpu::rwh::{HasDisplayHandle, HasWindowHandle};

/// How the visualizer renders.
#[derive(Debug, Clone, PartialEq)]
pub struct Settings {
    /// Frames per second; the display's own rate caps it.
    pub fps: u32,
    /// Seconds a preset stays before the next one blends in; 0 = until changed by hand.
    pub preset_seconds: f32,
    /// Seconds the blend into the next preset takes; 0 cuts.
    pub transition_seconds: f32,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            fps: 30,
            preset_seconds: 30.0,
            transition_seconds: 2.5,
        }
    }
}

/// Bounds on what a preset may use; see the Lactea fork's `docs/security.md`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    /// `loop()` / `while()` iterations per frame.
    pub loop_budget: u64,
    /// Expression memory per preset, in bytes.
    pub memory_budget: usize,
    /// Loop iterations per shader invocation (one pixel).
    pub shader_loop_budget: u32,
    /// Bytes one texture decode may allocate.
    pub texture_bytes: u64,
}

impl Limits {
    /// For phones: about 70 times what the busiest preset of the Cream of the Crop collection runs in a frame, four
    /// times the most expression memory one holds, and textures up to 4096 x 4096 (the collection's are far
    /// smaller). The preset bundles are curated against the same loop and memory limits.
    pub const fn phone() -> Self {
        Self {
            loop_budget: 1 << 20,
            memory_budget: 32 << 20,
            shader_loop_budget: 4096,
            texture_bytes: 64 << 20,
        }
    }
}

impl Default for Limits {
    fn default() -> Self {
        Self::phone()
    }
}

/// What the render thread and the host share.
#[derive(Debug, Default)]
pub(crate) struct Shared {
    pub(crate) collections: Collections,
    pub(crate) settings: Settings,
    pub(crate) limits: Limits,
    /// Bumped on every change of the fields above; the render thread picks changes up between frames.
    pub(crate) generation: u64,
    /// Name of the preset on screen.
    pub(crate) current: Option<String>,
    /// Presets the collections hold.
    pub(crate) preset_count: usize,
    /// Why the last attach could not render, if it could not.
    pub(crate) error: Option<String>,
}

/// Requests to the render thread.
#[derive(Debug)]
pub(crate) enum Request {
    Resize(u32, u32),
    Next,
    Previous,
    Stop,
}

/// The visualizer of one playback engine. Cheap to share; methods return at once.
#[derive(Debug)]
pub struct Visualizer {
    scope: Arc<Scope>,
    shared: Arc<Mutex<Shared>>,
    running: Mutex<Option<Running>>,
}

#[derive(Debug)]
struct Running {
    requests: Sender<Request>,
    thread: JoinHandle<()>,
}

/// Stack of the render thread. Lactea's limits keep preset loading and evaluation within 1 MiB; the rest is margin
/// for the GPU driver.
const RENDER_STACK: usize = 8 << 20;

impl Visualizer {
    /// A visualizer fed from `scope` (see [`infrasonic_engine::scope::ScopedOutputFactory`]).
    pub fn new(scope: Arc<Scope>) -> Self {
        Self {
            scope,
            shared: Arc::default(),
            running: Mutex::new(None),
        }
    }

    /// Read presets (and their textures) from these collections. Takes effect with the next preset.
    pub fn set_collections(&self, collections: Collections) {
        let mut s = self.shared.lock();
        s.preset_count = collections.presets().len();
        s.collections = collections;
        s.generation += 1;
    }

    pub fn set_settings(&self, settings: Settings) {
        let mut s = self.shared.lock();
        s.settings = settings;
        s.generation += 1;
    }

    pub fn set_limits(&self, limits: Limits) {
        let mut s = self.shared.lock();
        s.limits = limits;
        s.generation += 1;
    }

    /// Start rendering into `window`, `width` x `height` pixels; a window attached before is detached first.
    pub fn attach<W>(&self, window: W, width: u32, height: u32)
    where
        W: HasWindowHandle + HasDisplayHandle + std::fmt::Debug + Send + Sync + 'static,
    {
        self.detach();
        let (tx, rx) = crossbeam_channel::unbounded();
        let shared = Arc::clone(&self.shared);
        let scope = Arc::clone(&self.scope);
        let spawned = std::thread::Builder::new()
            .name("infrasonic-visualizer".into())
            .stack_size(RENDER_STACK)
            .spawn(move || render::run(window, width, height, scope, shared, rx));
        match spawned {
            Ok(thread) => {
                *self.running.lock() = Some(Running {
                    requests: tx,
                    thread,
                })
            }
            Err(e) => {
                self.shared.lock().error = Some(format!("cannot start the render thread: {e}"))
            }
        }
    }

    /// The window changed its size.
    pub fn resize(&self, width: u32, height: u32) {
        self.request(Request::Resize(width, height));
    }

    /// Stop rendering and let go of the window; returns once the render thread no longer uses it.
    pub fn detach(&self) {
        let running = self.running.lock().take();
        if let Some(r) = running {
            let _ = r.requests.send(Request::Stop);
            if r.thread.join().is_err() {
                tracing::error!("visualizer thread panicked");
            }
        }
    }

    /// Blend to the next preset (a random one, unless it was gone back to before).
    pub fn next(&self) {
        self.request(Request::Next);
    }

    /// Back to the preset shown before.
    pub fn previous(&self) {
        self.request(Request::Previous);
    }

    /// Name of the preset on screen (its file name without extension).
    pub fn current_preset(&self) -> Option<String> {
        self.shared.lock().current.clone()
    }

    /// Presets in the collections.
    pub fn preset_count(&self) -> usize {
        self.shared.lock().preset_count
    }

    /// Why rendering stopped or could not start, if it did.
    pub fn error(&self) -> Option<String> {
        self.shared.lock().error.clone()
    }

    fn request(&self, r: Request) {
        if let Some(running) = self.running.lock().as_ref() {
            let _ = running.requests.send(r);
        }
    }
}

impl Drop for Visualizer {
    fn drop(&mut self) {
        self.detach();
    }
}

/// A collection directory: `presets/` with `.milk` files (in subfolders too) and an optional `textures/`.
pub fn collection_dirs(root: impl Into<PathBuf>) -> (PathBuf, PathBuf) {
    let root = root.into();
    (root.join("presets"), root.join("textures"))
}
