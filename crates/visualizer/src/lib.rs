// SPDX-License-Identifier: GPL-3.0-only
//! Music visualizer: MilkDrop presets rendered by the [Lactea](https://github.com/FionaPreroll/lactea) engine from
//! the audio infrasonic plays.
//!
//! The samples come from the playback engine's [`Scope`] (no microphone, no screen capture), so the picture follows
//! exactly what is heard. A [`Visualizer`] renders on a thread of its own into a window the host hands over with
//! [`Visualizer::attach`] (an Android `Surface`), and stops when it is detached. In the browser it renders with
//! WebGPU into a canvas ([`Visualizer::attach_canvas`]), a frame whenever the host calls [`Visualizer::frame`].
//! Presets are read from collections ([`Visualizer::set_collections`]): directories or ZIP archives with the starter
//! presets, the full collection and the user's own.
//!
//! Beside the presets stand two scenes of the visualizer's own: an oscilloscope and a spectrum waterfall
//! ([`OscilloscopeSettings`], [`WaterfallSettings`]). Which of them all it plays, in which order, and which ones it
//! leaves out, the host says with an [`Order`].
//!
//! Presets are code. The Lactea fork bounds what one can do (nesting depth, expression loops and memory, shader
//! loops, image decodes); [`Limits::phone`] tightens those bounds for phones, and a preset that fails to load or
//! exceeds them is skipped.

pub mod archive;
mod builtin;
pub mod bundle;
pub mod library;
mod order;
mod playlist;
mod render;

use std::path::PathBuf;
use std::sync::Arc;

pub use archive::{Archive, ReadAt};
pub use builtin::{OSCILLOSCOPE, WATERFALL, cover_colours};
use crossbeam_channel::Sender;
use infrasonic_engine::scope::Scope;
pub use order::Order;
use parking_lot::Mutex;
pub use playlist::{Collections, preset_name};

/// How the visualizer renders.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Settings {
    /// Frames per second; the display's own rate caps it.
    pub fps: u32,
    /// Seconds a preset stays before the next one blends in; 0 = until changed by hand.
    pub preset_seconds: f32,
    /// Seconds the blend into the next preset takes; 0 cuts.
    pub transition_seconds: f32,
    /// Milliseconds the picture waits for the sound, up to [`MAX_DELAY_MS`]: over Bluetooth it is heard 150 to 300
    /// ms after it is played.
    pub delay_ms: u32,
    pub oscilloscope: OscilloscopeSettings,
    pub waterfall: WaterfallSettings,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            fps: 30,
            preset_seconds: 30.0,
            transition_seconds: 2.5,
            delay_ms: 0,
            oscilloscope: OscilloscopeSettings::default(),
            waterfall: WaterfallSettings::default(),
        }
    }
}

/// The longest [`Settings::delay_ms`].
pub const MAX_DELAY_MS: u32 = 1000;

/// The longest latency a host can report ([`Visualizer::set_latency`]).
pub const MAX_LATENCY_MS: u32 = 2000;

/// Colours of the oscilloscope and the waterfall, from quiet (dark) to loud (bright).
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Scheme {
    /// Green, like a cathode-ray oscilloscope.
    Phosphor,
    Amber,
    /// Black over blue to white.
    Ice,
    /// Black over red and yellow to white.
    Fire,
    Magma,
    /// Readable with colour blindness too.
    Viridis,
    Rainbow,
    Gray,
    /// From two colours of the cover that plays.
    Cover {
        dark: [u8; 3],
        bright: [u8; 3],
    },
}

/// What the oscilloscope shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum ScopeView {
    /// The middle of both channels.
    Wave,
    /// The left channel above the right one.
    Stereo,
    /// Left against right (Lissajous): mono is an upright line, the wider the stereo the rounder.
    Xy,
}

/// How long the oscilloscope's trace glows after.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Afterglow {
    Off,
    Short,
    Long,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct OscilloscopeSettings {
    pub view: ScopeView,
    pub afterglow: Afterglow,
    pub grid: bool,
    /// A thicker trace.
    pub bold: bool,
    pub scheme: Scheme,
}

impl Default for OscilloscopeSettings {
    fn default() -> Self {
        Self {
            view: ScopeView::Wave,
            afterglow: Afterglow::Short,
            grid: false,
            bold: false,
            scheme: Scheme::Phosphor,
        }
    }
}

/// The spectrum waterfall: frequency across, time running down (on a wide window, from right to left).
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct WaterfallSettings {
    /// Seconds the window shows (1–60).
    pub seconds: f32,
    pub scheme: Scheme,
}

impl Default for WaterfallSettings {
    fn default() -> Self {
        Self {
            seconds: 10.0,
            scheme: Scheme::Magma,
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
    pub(crate) sequence: order::Sequence,
    /// Bumped on every change of the fields above; the render thread picks changes up between frames.
    pub(crate) generation: u64,
    /// No change of preset after [`Settings::preset_seconds`].
    pub(crate) held: bool,
    /// Id of the preset on screen.
    pub(crate) current: Option<String>,
    /// Frames presented per second, over the last second; 0 while nothing renders.
    pub(crate) fps: f32,
    /// Why the last attach could not render, if it could not.
    pub(crate) error: Option<String>,
    /// How much later than the scope gets it the audio is heard ([`Visualizer::set_latency`]).
    pub(crate) latency_ms: u32,
    /// Bumped on every attach and detach: only the render thread of the current attach reports here, not one that
    /// outlived its detach (see [`DETACH_WAIT`]).
    pub(crate) session: u64,
}

/// Requests to the render thread.
#[derive(Debug)]
pub(crate) enum Request {
    Resize(u32, u32),
    Next,
    Previous,
    Show(String),
    /// The audio the scope holds will not be heard.
    Flush,
    /// Ends the render thread (in the browser, the host drops the renderer instead).
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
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
    #[cfg(not(target_arch = "wasm32"))]
    thread: std::thread::JoinHandle<()>,
    /// Disconnects when the render thread ends (its sender is dropped, on a panic too).
    #[cfg(not(target_arch = "wasm32"))]
    done: crossbeam_channel::Receiver<()>,
    /// The renderer the host drives frame by frame, once its device is open.
    #[cfg(target_arch = "wasm32")]
    runner: Option<render::Runner>,
}

#[cfg(not(target_arch = "wasm32"))]
impl Running {
    /// Stop the render thread; wait for it at most [`DETACH_WAIT`].
    fn stop(self) {
        use crossbeam_channel::RecvTimeoutError;
        let _ = self.requests.send(Request::Stop);
        match self.done.recv_timeout(DETACH_WAIT) {
            Err(RecvTimeoutError::Disconnected) | Ok(()) => {
                if self.thread.join().is_err() {
                    tracing::error!("visualizer thread panicked");
                }
            }
            // Left to stop on its own: it holds its own window reference and no longer reports.
            Err(RecvTimeoutError::Timeout) => {
                tracing::warn!(
                    "visualizer thread still busy after {DETACH_WAIT:?}; it stops on its own"
                )
            }
        }
    }
}

/// Stack of the render thread. Lactea's limits keep preset loading and evaluation within 1 MiB; the rest is margin
/// for the GPU driver.
#[cfg(not(target_arch = "wasm32"))]
const RENDER_STACK: usize = 8 << 20;

/// How long [`Visualizer::detach`] waits for the render thread. Android calls it on the main thread right before the
/// Surface goes away, and a thread blocked in the driver (waiting for a buffer of that very Surface) only comes free
/// once it has gone: waiting longer would freeze the app. A thread that is still running afterwards keeps its own
/// reference to the window, finds the Surface abandoned (an error, not undefined behaviour) and stops at its next
/// frame.
#[cfg(not(target_arch = "wasm32"))]
const DETACH_WAIT: std::time::Duration = std::time::Duration::from_secs(1);

impl Visualizer {
    /// A visualizer fed from `scope` (see [`infrasonic_engine::scope::ScopedOutputFactory`]).
    pub fn new(scope: Arc<Scope>) -> Self {
        Self {
            scope,
            shared: Arc::default(),
            running: Mutex::new(None),
        }
    }

    /// Read presets (and their textures) from these collections.
    pub fn set_collections(&self, collections: Collections) {
        let mut guard = self.shared.lock();
        let s = &mut *guard;
        s.collections = collections;
        s.sequence.update(&s.collections);
        s.generation += 1;
    }

    /// Play the presets of `order`. A preset on screen that it skips makes way for the next one.
    pub fn set_order(&self, order: Order) {
        let mut guard = self.shared.lock();
        let s = &mut *guard;
        let shown = s.sequence.current().is_some();
        s.sequence.set_order(order, &s.collections);
        if shown && s.sequence.current().is_none() {
            s.held = false;
        }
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

    /// How much later than the scope gets it the audio is heard, in milliseconds (up to [`MAX_LATENCY_MS`]): the
    /// web player's worker takes the audio ahead of the browser playing it. The picture waits for it, besides
    /// [`Settings::delay_ms`].
    pub fn set_latency(&self, ms: u32) {
        self.shared.lock().latency_ms = ms.min(MAX_LATENCY_MS);
    }

    /// The audio the scope got so far will not be heard (the host dropped it, for a seek): the picture forgets it.
    pub fn flush(&self) {
        self.request(Request::Flush);
    }

    /// Start rendering into `window`, `width` x `height` pixels; a window attached before is detached first.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn attach<W>(&self, window: W, width: u32, height: u32)
    where
        W: wgpu::rwh::HasWindowHandle
            + wgpu::rwh::HasDisplayHandle
            + std::fmt::Debug
            + Send
            + Sync
            + 'static,
    {
        self.detach();
        let (tx, rx) = crossbeam_channel::unbounded();
        let (done_tx, done) = crossbeam_channel::bounded::<()>(0);
        let shared = Arc::clone(&self.shared);
        let scope = Arc::clone(&self.scope);
        let session = {
            let mut s = shared.lock();
            s.session += 1;
            s.session
        };
        let spawned = std::thread::Builder::new()
            .name("infrasonic-visualizer".into())
            .stack_size(RENDER_STACK)
            .spawn(move || {
                let _done = done_tx;
                let report = Arc::clone(&shared);
                // wgpu panics on some driver and handle failures; that must end in an error the app shows, not in a
                // thread that is silently gone.
                let run = std::panic::AssertUnwindSafe(|| {
                    render::run(window, width, height, scope, shared, session, rx)
                });
                if let Err(panic) = std::panic::catch_unwind(run) {
                    let why = panic
                        .downcast_ref::<&str>()
                        .map(|s| (*s).to_owned())
                        .or_else(|| panic.downcast_ref::<String>().cloned())
                        .unwrap_or_default();
                    let mut s = report.lock();
                    if s.session == session {
                        s.current = None;
                        s.error = Some(format!("the renderer failed: {why}"));
                    }
                }
            });
        match spawned {
            Ok(thread) => {
                *self.running.lock() = Some(Running {
                    requests: tx,
                    thread,
                    done,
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

    /// Start rendering into `canvas`, an `OffscreenCanvas` the page handed to the worker this runs in, `width` x
    /// `height` pixels; a canvas attached before is detached first. Rendering starts once the graphics device is open;
    /// [`Self::error`] says why if it does not.
    #[cfg(target_arch = "wasm32")]
    pub async fn attach_canvas(&self, canvas: web_sys::OffscreenCanvas, width: u32, height: u32) {
        self.detach();
        let (tx, rx) = crossbeam_channel::unbounded();
        let session = {
            let mut s = self.shared.lock();
            s.session += 1;
            s.session
        };
        *self.running.lock() = Some(Running {
            requests: tx,
            runner: None,
        });
        render::starting(&self.shared, session);
        let opened = render::Gpu::canvas(canvas, width, height)
            .await
            .and_then(|gpu| render::Runner::new(gpu, &self.scope, &self.shared, session, rx));
        // Detached (or attached again) while the device opened: this one is no longer wanted.
        if self.shared.lock().session != session {
            return;
        }
        match opened {
            Ok(runner) => {
                if let Some(r) = self.running.lock().as_mut() {
                    r.runner = Some(runner);
                }
            }
            Err(e) => {
                *self.running.lock() = None;
                render::stopped(&self.shared, session, Err(e));
            }
        }
    }

    /// Render a frame into the attached canvas if one is due: the host calls it for every frame of the display
    /// (`requestAnimationFrame`).
    #[cfg(target_arch = "wasm32")]
    pub fn frame(&self) {
        let mut running = self.running.lock();
        let Some(runner) = running.as_mut().and_then(|r| r.runner.as_mut()) else {
            return;
        };
        let outcome = runner.turn(&self.shared);
        if !matches!(outcome, Ok(true)) {
            *running = None;
            let session = self.shared.lock().session;
            render::stopped(&self.shared, session, outcome.map(|_| ()));
        }
    }

    /// Stop rendering and let go of the window (natively, after waiting for the render thread a moment).
    pub fn detach(&self) {
        let running = self.running.lock().take();
        let Some(r) = running else { return };
        {
            // The renderer no longer reports, even if it ends only later.
            let mut s = self.shared.lock();
            s.session += 1;
            s.current = None;
            s.fps = 0.0;
        }
        #[cfg(not(target_arch = "wasm32"))]
        r.stop();
        // In the browser the renderer and its surface go with it.
        #[cfg(target_arch = "wasm32")]
        drop(r);
    }

    /// Blend to the next preset of the [`Order`].
    pub fn next(&self) {
        self.choose(Request::Next);
    }

    /// Back to the preset before.
    pub fn previous(&self) {
        self.choose(Request::Previous);
    }

    /// Blend to preset `id`, whether the order holds it or not; the order goes on after it. Before an attach, the
    /// next attach starts with it.
    pub fn show(&self, id: &str) {
        if self.running.lock().is_some() {
            self.choose(Request::Show(id.to_owned()));
            return;
        }
        let mut guard = self.shared.lock();
        let s = &mut *guard;
        s.held = false;
        s.sequence.show(id, &s.collections);
    }

    /// Keep the preset on screen, or no longer: held, it stays until another one is chosen ([`Self::next`],
    /// [`Self::previous`], [`Self::show`]).
    pub fn hold(&self, on: bool) {
        self.shared.lock().held = on;
    }

    pub fn held(&self) -> bool {
        self.shared.lock().held
    }

    /// Id of the preset on screen (see [`Order`]).
    pub fn current_preset(&self) -> Option<String> {
        self.shared.lock().current.clone()
    }

    /// Ids of all presets: those of the collections, sorted, and the scenes.
    pub fn presets(&self) -> Vec<String> {
        let s = self.shared.lock();
        s.collections
            .ids()
            .chain([builtin::OSCILLOSCOPE, builtin::WATERFALL])
            .map(str::to_owned)
            .collect()
    }

    /// Frames presented per second, over the last second; 0 while nothing renders.
    pub fn fps(&self) -> f32 {
        self.shared.lock().fps
    }

    /// Why rendering stopped or could not start, if it did.
    pub fn error(&self) -> Option<String> {
        self.shared.lock().error.clone()
    }

    /// A preset chosen ends holding.
    fn choose(&self, r: Request) {
        self.shared.lock().held = false;
        self.request(r);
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

/// The colour table of `scheme`: 256 RGBA colours from quiet to loud, for showing the scheme.
pub fn scheme_colours(scheme: Scheme) -> Vec<u8> {
    builtin::colours(scheme)
}

/// A collection directory: `presets/` with `.milk` files (in subfolders too) and an optional `textures/`.
pub fn collection_dirs(root: impl Into<PathBuf>) -> (PathBuf, PathBuf) {
    let root = root.into();
    (root.join("presets"), root.join("textures"))
}

/// Rendering without a window, for the tests: on lavapipe on Linux, skipped where there is no adapter.
#[cfg(test)]
pub(crate) mod testing {
    /// A headless device, or `None` (no adapter: the test is skipped).
    pub(crate) fn device() -> Option<(wgpu::Device, wgpu::Queue)> {
        let instance = wgpu::Instance::default();
        let adapter =
            pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default()))
                .ok()?;
        pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor::default())).ok()
    }

    /// A picture of `width` x `height` pixels to render into.
    pub(crate) fn picture(device: &wgpu::Device, width: u32, height: u32) -> wgpu::Texture {
        device.create_texture(&wgpu::TextureDescriptor {
            label: None,
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        })
    }

    /// The pixels of `texture` (from [`picture`]), RGBA by rows.
    pub(crate) fn pixels(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        texture: &wgpu::Texture,
    ) -> Vec<[u8; 4]> {
        let (w, h) = (texture.width(), texture.height());
        let row = (w * 4).div_ceil(256) * 256;
        let buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: u64::from(row * h),
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut enc = device.create_command_encoder(&Default::default());
        enc.copy_texture_to_buffer(
            texture.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &buf,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(row),
                    rows_per_image: None,
                },
            },
            texture.size(),
        );
        queue.submit(Some(enc.finish()));
        buf.slice(..).map_async(wgpu::MapMode::Read, |_| {});
        let _ = device.poll(wgpu::PollType::wait_indefinitely());
        let data = buf.slice(..).get_mapped_range().expect("mapped");
        data.chunks(row as usize)
            .flat_map(|r| {
                r[..(w * 4) as usize]
                    .chunks(4)
                    .map(|p| [p[0], p[1], p[2], p[3]])
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::time::Instant;

    use std::time::Duration;

    use crossbeam_channel::Receiver;
    use wgpu::rwh::{DisplayHandle, HandleError, HasDisplayHandle, HasWindowHandle, WindowHandle};

    use super::*;

    /// A window whose first handle request blocks until the test lets it go, like a driver waiting for a buffer,
    /// and then fails. `gone` tells when the render thread has dropped it, that is, ended.
    #[derive(Debug)]
    struct Stuck {
        release: Receiver<()>,
        blocked: AtomicBool,
        gone: Arc<AtomicBool>,
    }

    impl Stuck {
        /// The window, the sender that lets it go (dropping it does) and its `gone` flag.
        fn new() -> (Self, Sender<()>, Arc<AtomicBool>) {
            let (tx, release) = crossbeam_channel::bounded(0);
            let gone = Arc::new(AtomicBool::new(false));
            let window = Self {
                release,
                blocked: AtomicBool::new(false),
                gone: Arc::clone(&gone),
            };
            (window, tx, gone)
        }

        fn block(&self) -> HandleError {
            if !self.blocked.swap(true, Ordering::AcqRel) {
                let _ = self.release.recv();
            }
            HandleError::Unavailable
        }
    }

    impl Drop for Stuck {
        fn drop(&mut self) {
            self.gone.store(true, Ordering::Release);
        }
    }

    impl HasWindowHandle for Stuck {
        fn window_handle(&self) -> Result<WindowHandle<'_>, HandleError> {
            Err(self.block())
        }
    }

    impl HasDisplayHandle for Stuck {
        fn display_handle(&self) -> Result<DisplayHandle<'_>, HandleError> {
            Err(self.block())
        }
    }

    fn wait_until(what: &str, mut done: impl FnMut() -> bool) {
        let deadline = Instant::now() + Duration::from_secs(30);
        while !done() {
            assert!(Instant::now() < deadline, "timed out waiting for {what}");
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    #[test]
    fn holding_ends_when_a_preset_is_chosen_or_the_held_one_is_skipped() {
        let v = Visualizer::new(Scope::new());
        v.set_collections(Collections::of(&["A/1.milk", "A/2.milk"]));
        assert_eq!(v.presets().len(), 4);
        v.hold(true);
        v.next();
        assert!(!v.held());
        let shown = v.shared.lock().sequence.next().expect("a preset");
        v.hold(true);
        v.set_order(Order {
            skipped: vec!["A/1.milk".into()],
            ..Order::default()
        });
        assert_eq!(v.held(), shown != "A/1.milk");
    }

    #[test]
    fn a_preset_shown_before_the_attach_is_the_first_one() {
        let v = Visualizer::new(Scope::new());
        v.set_collections(Collections::of(&["A/1.milk", "A/2.milk"]));
        v.hold(true);
        v.show("A/2.milk");
        assert!(!v.held());
        assert_eq!(v.shared.lock().sequence.current(), Some("A/2.milk"));
    }

    #[test]
    fn detach_does_not_wait_for_a_stuck_render_thread() {
        let v = Visualizer::new(Scope::new());
        let (window, release, gone) = Stuck::new();
        v.attach(window, 64, 64);
        v.detach();
        assert!(
            !gone.load(Ordering::Acquire),
            "detach returned only after the render thread ended"
        );
        // Once free, the thread fails, after its detach: that is no error of the visualizer.
        drop(release);
        wait_until("the render thread to end", || gone.load(Ordering::Acquire));
        assert_eq!(v.error(), None);
        // A window that fails at once is reported (as a failed surface, or as wgpu's panic about the missing display
        // handle, depending on the platform).
        let (window, release, _) = Stuck::new();
        drop(release);
        v.attach(window, 64, 64);
        wait_until("the error", || v.error().is_some());
        v.detach();
    }
}
