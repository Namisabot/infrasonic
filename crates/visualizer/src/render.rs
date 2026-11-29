// SPDX-License-Identifier: GPL-3.0-only
//! Rendering: a wgpu device on the attached window (or, in the browser, canvas), the Lactea engine, the presets of
//! the order and the audio from the scope.
//!
//! A [`Runner`] renders one frame per [`Runner::turn`]: natively a thread of its own calls it and sleeps between
//! frames ([`run`]), in the browser the host calls it for every frame of the display.

use std::collections::VecDeque;
use std::sync::Arc;
use std::time::Duration;

use crossbeam_channel::Receiver;
use infrasonic_engine::output::OutputSpec;
use infrasonic_engine::scope::{Scope, ScopeReader};
use lactea::{Engine, EngineConfig, FrameClock, Transition};
use parking_lot::Mutex;
use web_time::Instant;

use crate::builtin::{Scene, Scenes};
use crate::playlist::preset_name;
use crate::{Collections, Limits, MAX_DELAY_MS, Request, Settings, Shared};

/// Audio kept for the next frame at most; anything older is dropped (the reader fell behind, e.g. after a stall).
const MAX_PCM_SECONDS: f64 = 0.25;
/// Ring between the output callback and the renderer.
const SCOPE_SECONDS: f64 = 1.0;
/// Sample rate assumed until the first output stream is opened.
const DEFAULT_RATE: u32 = 48_000;
/// Presets tried in a row before a switch gives up (projectM's default is 3; broken presets are rare in the curated
/// collections).
const LOAD_RETRIES: u32 = 8;

/// Run the visualizer on the attached `window` until it is stopped: on the render thread.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn run<W>(
    window: W,
    width: u32,
    height: u32,
    scope: Arc<Scope>,
    shared: Arc<Mutex<Shared>>,
    session: u64,
    requests: Receiver<Request>,
) where
    W: wgpu::rwh::HasWindowHandle
        + wgpu::rwh::HasDisplayHandle
        + std::fmt::Debug
        + Send
        + Sync
        + 'static,
{
    starting(&shared, session);
    let result = Gpu::new(Arc::new(window), width, height)
        .and_then(|gpu| Runner::new(gpu, &scope, &shared, session, requests));
    let outcome = result.and_then(|mut r| {
        while r.turn(&shared)? {
            let now = Instant::now();
            if r.next > now {
                std::thread::sleep(r.next - now);
            }
        }
        Ok(())
    });
    stopped(&shared, session, outcome);
}

/// A new attach renders: no error from before stands.
pub(crate) fn starting(shared: &Mutex<Shared>, session: u64) {
    if let Some(mut s) = current(shared, session) {
        s.error = None;
    }
}

/// The renderer of `session` stopped, for `outcome`'s reason.
pub(crate) fn stopped(shared: &Mutex<Shared>, session: u64, outcome: Result<(), String>) {
    if let Err(e) = &outcome {
        tracing::warn!("visualizer stopped: {e}");
    }
    let Some(mut s) = current(shared, session) else {
        return;
    };
    s.current = None;
    if let Err(e) = outcome {
        s.error = Some(e);
    }
}

/// The shared state, if `session` is still the latest attach (an older renderer no longer reports).
fn current(shared: &Mutex<Shared>, session: u64) -> Option<parking_lot::MutexGuard<'_, Shared>> {
    let s = shared.lock();
    (s.session == session).then_some(s)
}

pub(crate) struct Gpu {
    device: wgpu::Device,
    queue: wgpu::Queue,
    surface: wgpu::Surface<'static>,
    config: wgpu::SurfaceConfiguration,
    /// Why the device was lost, once it is.
    lost: Arc<Mutex<Option<String>>>,
}

/// The display handle of the window, for the instance (GLES needs it to present).
#[cfg(not(target_arch = "wasm32"))]
#[derive(Debug)]
struct DisplayOf<W>(Arc<W>);

#[cfg(not(target_arch = "wasm32"))]
impl<W: wgpu::rwh::HasDisplayHandle> wgpu::rwh::HasDisplayHandle for DisplayOf<W> {
    fn display_handle(&self) -> Result<wgpu::rwh::DisplayHandle<'_>, wgpu::rwh::HandleError> {
        self.0.display_handle()
    }
}

impl Gpu {
    #[cfg(not(target_arch = "wasm32"))]
    fn new<W>(window: Arc<W>, width: u32, height: u32) -> Result<Self, String>
    where
        W: wgpu::rwh::HasWindowHandle
            + wgpu::rwh::HasDisplayHandle
            + std::fmt::Debug
            + Send
            + Sync
            + 'static,
    {
        let mut desc = wgpu::InstanceDescriptor::new_with_display_handle(Box::new(DisplayOf(
            Arc::clone(&window),
        )));
        desc.backends = wgpu::Backends::VULKAN | wgpu::Backends::GL;
        // No shader debug info in any build, as in release builds: with it, naga puts the WGSL source into every
        // SPIR-V module (OpSource language 10), which the Android emulator's SwiftShader crashed on.
        let mut flags = wgpu::InstanceFlags::from_build_config().with_env();
        flags.remove(wgpu::InstanceFlags::DEBUG);
        desc.flags = flags;
        let instance = wgpu::Instance::new(desc);
        let surface = instance
            .create_surface(window)
            .map_err(|e| format!("cannot create the surface: {e}"))?;
        pollster::block_on(Self::open(instance, surface, width, height))
    }

    /// WebGPU on `canvas`, a canvas the page handed over to the worker this runs in.
    #[cfg(target_arch = "wasm32")]
    pub(crate) async fn canvas(
        canvas: web_sys::OffscreenCanvas,
        width: u32,
        height: u32,
    ) -> Result<Self, String> {
        let mut desc = wgpu::InstanceDescriptor::new_without_display_handle();
        desc.backends = wgpu::Backends::BROWSER_WEBGPU;
        let instance = wgpu::Instance::new(desc);
        let surface = instance
            .create_surface(wgpu::SurfaceTarget::OffscreenCanvas(canvas))
            .map_err(|e| format!("cannot create the surface: {e}"))?;
        Self::open(instance, surface, width, height).await
    }

    async fn open(
        instance: wgpu::Instance,
        surface: wgpu::Surface<'static>,
        width: u32,
        height: u32,
    ) -> Result<Self, String> {
        let adapter = instance
            .request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::LowPower,
                compatible_surface: Some(&surface),
                ..Default::default()
            })
            .await
            .map_err(|e| format!("no graphics adapter: {e}"))?;
        let info = adapter.get_info();
        tracing::info!("visualizer: {} ({:?})", info.name, info.backend);
        // What the adapter has: GLES devices do not reach WebGPU's default limits, and the engine checks sizes
        // against these.
        let (device, queue) = adapter
            .request_device(&wgpu::DeviceDescriptor {
                label: Some("infrasonic visualizer"),
                required_limits: adapter.limits(),
                ..Default::default()
            })
            .await
            .map_err(|e| format!("cannot open the graphics device: {e}"))?;
        // A validation error must not abort the app; the engine checks presets with error scopes of its own.
        device.on_uncaptured_error(Arc::new(|e| tracing::error!("wgpu: {e}")));
        let lost = Arc::new(Mutex::new(None));
        let why = Arc::clone(&lost);
        device.set_device_lost_callback(move |reason, msg| {
            *why.lock() = Some(format!("{reason:?}: {msg}"));
        });
        let caps = surface.get_capabilities(&adapter);
        let mut config = surface
            .get_default_config(&adapter, width.max(1), height.max(1))
            .ok_or("the surface does not work with this adapter")?;
        // The engine writes its gamma-free image as is: an sRGB surface would brighten it.
        use wgpu::TextureFormat as F;
        if let Some(f) = [F::Rgba8Unorm, F::Bgra8Unorm]
            .into_iter()
            .find(|f| caps.formats.contains(f))
        {
            config.format = f;
        }
        config.present_mode = wgpu::PresentMode::Fifo;
        config.desired_maximum_frame_latency = 2;
        if caps.alpha_modes.contains(&wgpu::CompositeAlphaMode::Opaque) {
            config.alpha_mode = wgpu::CompositeAlphaMode::Opaque;
        }
        surface.configure(&device, &config);
        Ok(Self {
            device,
            queue,
            surface,
            config,
            lost,
        })
    }

    fn resize(&mut self, width: u32, height: u32) -> bool {
        if width == 0 || height == 0 || (width, height) == (self.config.width, self.config.height) {
            return false;
        }
        self.config.width = width;
        self.config.height = height;
        self.surface.configure(&self.device, &self.config);
        true
    }

    fn acquire(&mut self) -> Option<wgpu::SurfaceTexture> {
        use wgpu::CurrentSurfaceTexture as C;
        match self.surface.get_current_texture() {
            C::Success(t) => Some(t),
            C::Suboptimal(t) => {
                self.surface.configure(&self.device, &self.config);
                Some(t)
            }
            C::Timeout | C::Occluded => None,
            C::Outdated | C::Lost | C::Validation => {
                self.surface.configure(&self.device, &self.config);
                None
            }
        }
    }

    fn target(&self) -> Target<'_> {
        Target {
            device: &self.device,
            queue: &self.queue,
            width: self.config.width,
            height: self.config.height,
            format: self.config.format,
        }
    }
}

/// A session and the requests of its host, rendering when a frame is due.
pub(crate) struct Runner {
    session: Session,
    requests: Receiver<Request>,
    /// When the next frame is due.
    pub(crate) next: Instant,
}

impl std::fmt::Debug for Runner {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Runner")
            .field("on_screen", &self.session.on_screen)
            .finish_non_exhaustive()
    }
}

impl Runner {
    pub(crate) fn new(
        gpu: Gpu,
        scope: &Arc<Scope>,
        shared: &Mutex<Shared>,
        session: u64,
        requests: Receiver<Request>,
    ) -> Result<Self, String> {
        Ok(Self {
            session: Session::new(gpu, scope, shared, session)?,
            requests,
            next: Instant::now(),
        })
    }

    /// Take up the host's requests and render a frame if one is due; `Ok(false)` once stopped.
    pub(crate) fn turn(&mut self, shared: &Mutex<Shared>) -> Result<bool, String> {
        while let Ok(r) = self.requests.try_recv() {
            if !self.session.handle(r, shared)? {
                return Ok(false);
            }
        }
        let now = Instant::now();
        let period =
            Duration::from_secs_f64(1.0 / f64::from(self.session.settings.fps.clamp(1, 120)));
        // Due a quarter of a frame early: the display's frames come with some jitter.
        if now + period / 4 < self.next {
            return Ok(true);
        }
        self.session.frame(shared)?;
        // Fifo presents at the display's rate; a lower `fps` waits for its own frame time.
        self.next = (self.next + period).max(now);
        Ok(true)
    }
}

struct Session {
    gpu: Gpu,
    engine: Engine,
    spec: OutputSpec,
    reader: ScopeReader,
    pcm: Vec<f32>,
    /// Audio on its way to the picture.
    pacer: Pacer,
    /// How much later than the scope gets it the audio is heard ([`Shared::latency_ms`]).
    latency: Duration,
    /// Id of the preset on screen.
    on_screen: Option<String>,
    held: bool,
    generation: u64,
    settings: Settings,
    limits: Limits,
    collections: Collections,
    start: Instant,
    frame: u32,
    rate: FrameRate,
    shown_since: Instant,
    /// The attach this session renders for ([`Shared::session`]).
    session: u64,
    /// A scene of the visualizer's own on screen instead of the engine's preset, and their GPU state.
    scene: Option<Scene>,
    scenes: Option<Scenes>,
}

impl Session {
    fn new(
        gpu: Gpu,
        scope: &Arc<Scope>,
        shared: &Mutex<Shared>,
        session: u64,
    ) -> Result<Self, String> {
        let (collections, settings, limits, generation) = {
            let s = shared.lock();
            (
                s.collections.clone(),
                s.settings.clone(),
                s.limits,
                s.generation,
            )
        };
        let spec = scope.format().unwrap_or(OutputSpec {
            sample_rate: DEFAULT_RATE,
            channels: 2,
        });
        let capacity =
            (f64::from(spec.sample_rate) * SCOPE_SECONDS) as usize * spec.channels.max(1);
        let reader = scope.open(capacity);
        let engine = new_engine(gpu.target(), spec, &settings, &limits, &collections)?;
        let now = Instant::now();
        let mut session = Self {
            gpu,
            engine,
            spec,
            reader,
            pcm: Vec::new(),
            pacer: Pacer::new(spec),
            latency: Duration::ZERO,
            on_screen: None,
            held: false,
            generation,
            settings,
            limits,
            collections,
            start: now,
            frame: 0,
            rate: FrameRate::new(now),
            shown_since: now,
            session,
            scene: None,
            scenes: None,
        };
        session.resume(shared);
        Ok(session)
    }

    /// Do what the host asks; `Ok(false)` to stop.
    fn handle(&mut self, r: Request, shared: &Mutex<Shared>) -> Result<bool, String> {
        match r {
            Request::Stop => return Ok(false),
            Request::Resize(w, h) => {
                if self.gpu.resize(w, h) {
                    self.engine
                        .resize(w, h)
                        .map_err(|e| format!("cannot resize: {e}"))?;
                    if let Some(scenes) = &mut self.scenes {
                        scenes.resize(&self.gpu.target());
                    }
                }
            }
            Request::Next => self.switch(Switch::Next, false, shared),
            Request::Previous => self.switch(Switch::Previous, false, shared),
            Request::Show(id) => self.switch(Switch::Show(id), false, shared),
            Request::Flush => {
                self.pcm.clear();
                self.reader.read(&mut self.pcm);
                self.pcm.clear();
                self.pacer.clear();
            }
        }
        Ok(true)
    }

    fn frame(&mut self, shared: &Mutex<Shared>) -> Result<(), String> {
        if let Some(why) = self.gpu.lost.lock().clone() {
            return Err(format!("the graphics device was lost ({why})"));
        }
        self.follow_shared(shared)?;
        let preset_seconds = f64::from(self.settings.preset_seconds);
        if preset_seconds > 0.0
            && !self.held
            && self.shown_since.elapsed().as_secs_f64() >= preset_seconds
        {
            self.switch(Switch::Next, false, shared);
        }
        self.feed_audio(shared)?;
        let Some(frame) = self.gpu.acquire() else {
            return Ok(());
        };
        let view = frame.texture.create_view(&Default::default());
        let mut enc = self.gpu.device.create_command_encoder(&Default::default());
        let clock = FrameClock {
            time: self.start.elapsed().as_secs_f64(),
            frame: self.frame,
        };
        match self.scene {
            Some(scene) => {
                let target = self.gpu.target();
                scenes(&mut self.scenes, &target).render(
                    scene,
                    &target,
                    &mut enc,
                    &view,
                    &self.settings,
                );
            }
            None => self.engine.render(&mut enc, &view, clock),
        }
        self.gpu.queue.submit(Some(enc.finish()));
        self.gpu.queue.present(frame);
        self.frame = self.frame.wrapping_add(1);
        if let Some(fps) = self.rate.frame(Instant::now())
            && let Some(mut s) = current(shared, self.session)
        {
            s.fps = fps;
        }
        Ok(())
    }

    /// Take up changes the host made: collections and limits rebuild the engine, settings apply at once, and a
    /// preset the order no longer plays makes way for the next.
    fn follow_shared(&mut self, shared: &Mutex<Shared>) -> Result<(), String> {
        let (collections, settings, limits, generation, standing) = {
            let s = shared.lock();
            self.held = s.held;
            self.latency = Duration::from_millis(u64::from(s.latency_ms));
            if s.generation == self.generation {
                return Ok(());
            }
            (
                s.collections.clone(),
                s.settings.clone(),
                s.limits,
                s.generation,
                s.sequence.current().is_some(),
            )
        };
        self.generation = generation;
        let rebuild = collections != self.collections || limits != self.limits;
        self.settings = settings;
        if rebuild {
            self.collections = collections;
            self.limits = limits;
            self.engine = new_engine(
                self.gpu.target(),
                self.spec,
                &self.settings,
                &self.limits,
                &self.collections,
            )?;
            self.resume(shared);
        } else if !standing {
            self.switch(Switch::Next, false, shared);
        }
        Ok(())
    }

    /// Hand the audio that is heard by now, less the delay, to the engine; a new stream format rebuilds it (the
    /// analysis depends on the sample rate).
    fn feed_audio(&mut self, shared: &Mutex<Shared>) -> Result<(), String> {
        self.pcm.clear();
        self.reader.read(&mut self.pcm);
        if let Some(spec) = self.reader.format()
            && spec != self.spec
            && spec.channels > 0
        {
            self.spec = spec;
            self.pcm.clear();
            self.pacer = Pacer::new(spec);
            self.engine = new_engine(
                self.gpu.target(),
                spec,
                &self.settings,
                &self.limits,
                &self.collections,
            )?;
            self.resume(shared);
            return Ok(());
        }
        let now = Instant::now();
        self.pacer.push(&self.pcm, now, self.latency);
        self.pcm.clear();
        let delay = Duration::from_millis(u64::from(self.settings.delay_ms.min(MAX_DELAY_MS)));
        self.pacer.take(now, delay, &mut self.pcm);
        let channels = self.spec.channels.max(1);
        let keep = (f64::from(self.spec.sample_rate) * MAX_PCM_SECONDS) as usize * channels;
        let frames_start = self.pcm.len().saturating_sub(keep) / channels * channels;
        if self.pcm.len() > frames_start {
            self.engine
                .push_pcm_f32(&self.pcm[frames_start..], channels);
        }
        if let Some(scene) = self.scene {
            let target = self.gpu.target();
            scenes(&mut self.scenes, &target).push(
                scene,
                &target,
                &self.pcm[frames_start..],
                self.spec,
                &self.settings,
            );
        }
        Ok(())
    }

    /// Show the preset the order stands at again (on a new engine), or the next one.
    fn resume(&mut self, shared: &Mutex<Shared>) {
        self.on_screen = None;
        let standing = shared.lock().sequence.current().map(str::to_owned);
        self.switch(standing.map_or(Switch::Next, Switch::Show), true, shared);
    }

    /// Move the order and show the preset it moves to; one that fails to load is passed over.
    fn switch(&mut self, mut to: Switch, cut: bool, shared: &Mutex<Shared>) {
        let transition = if cut || self.settings.transition_seconds <= 0.0 {
            Transition::Cut
        } else {
            Transition::Soft {
                seconds: f64::from(self.settings.transition_seconds),
            }
        };
        for _ in 0..LOAD_RETRIES {
            let next = {
                let Some(mut guard) = current(shared, self.session) else {
                    return;
                };
                let s = &mut *guard;
                match &to {
                    Switch::Next => s.sequence.next(),
                    Switch::Previous => s.sequence.previous(),
                    Switch::Show(id) => s.sequence.show(id, &s.collections),
                }
            };
            let Some(id) = next else { return };
            self.shown_since = Instant::now();
            if self.on_screen.as_ref() == Some(&id) {
                return;
            }
            match load_item(
                &mut self.engine,
                &mut self.scene,
                &self.collections,
                &id,
                transition,
            ) {
                Ok(()) => {
                    if let Some(mut s) = current(shared, self.session) {
                        s.current = Some(id.clone());
                    }
                    self.on_screen = Some(id);
                    return;
                }
                Err(e) => {
                    tracing::warn!("cannot show preset {id}: {e}");
                    if let Some(mut s) = current(shared, self.session) {
                        s.sequence.failed(&id);
                    }
                    if matches!(to, Switch::Show(_)) {
                        to = Switch::Next;
                    }
                }
            }
        }
    }
}

/// Counts the frames presented, for the rate the host shows: once a second, the frames per second since the last time.
#[derive(Debug)]
struct FrameRate {
    since: Instant,
    frames: u32,
}

impl FrameRate {
    fn new(now: Instant) -> Self {
        Self {
            since: now,
            frames: 0,
        }
    }

    /// A frame was presented `now`; a second after the last rate, the new one.
    fn frame(&mut self, now: Instant) -> Option<f32> {
        self.frames += 1;
        let elapsed = now.duration_since(self.since);
        if elapsed < Duration::from_secs(1) {
            return None;
        }
        let fps = self.frames as f32 / elapsed.as_secs_f32();
        *self = Self::new(now);
        Some(fps)
    }
}

enum Switch {
    Next,
    Previous,
    Show(String),
}

/// Audio on its way to the picture. Every sample is stamped with when it is heard: what the scope gives is heard
/// up to the moment it is read, plus the host's latency. It is given out once that moment, plus the delay, has come.
/// So the picture moves evenly even where the audio arrives in large blocks (the web player's worker sends 43 ms at
/// a time) and follows the sound where it is heard later than played.
#[derive(Debug)]
struct Pacer {
    pending: VecDeque<f32>,
    /// When the first pending frame is heard, or (nothing pending) the frame after the last one given out.
    first: Option<Instant>,
    rate: u64,
    channels: usize,
}

/// Audio held back at most: the longest delay and latency, with room.
const MAX_PENDING_SECONDS: u64 = 3;
/// Stamps may be this far from when the audio is heard before they are corrected: more than the jitter of the
/// blocks, less than one notices.
const SLACK: Duration = Duration::from_millis(40);

impl Pacer {
    fn new(spec: OutputSpec) -> Self {
        Self {
            pending: VecDeque::new(),
            first: None,
            rate: u64::from(spec.sample_rate.max(1)),
            channels: spec.channels.max(1),
        }
    }

    fn time(&self, frames: usize) -> Duration {
        Duration::from_nanos(frames as u64 * 1_000_000_000 / self.rate)
    }

    fn clear(&mut self) {
        self.pending.clear();
        self.first = None;
    }

    /// Take `pcm`, read from the scope at `now`, heard `latency` later.
    fn push(&mut self, pcm: &[f32], now: Instant, latency: Duration) {
        let frames = pcm.len() / self.channels;
        if frames == 0 {
            return;
        }
        let start = (now + latency)
            .checked_sub(self.time(frames))
            .unwrap_or(now);
        let first = match self.first {
            None => start,
            // never before what was given out
            Some(f) if self.pending.is_empty() => f.max(start),
            // after what is pending, unless that drifted away from the clock
            Some(f) => {
                let end = f + self.time(self.pending.len() / self.channels);
                if end > start + SLACK {
                    f.checked_sub(end - start).unwrap_or(f)
                } else if start > end + SLACK {
                    f + (start - end)
                } else {
                    f
                }
            }
        };
        self.first = Some(first);
        self.pending.extend(&pcm[..frames * self.channels]);
        let max = (self.rate * MAX_PENDING_SECONDS) as usize * self.channels;
        if self.pending.len() > max {
            let drop = (self.pending.len() - max) / self.channels;
            self.pending.drain(..drop * self.channels);
            self.first = Some(first + self.time(drop));
        }
    }

    /// Move to `out` the audio heard by `now` less `delay`.
    fn take(&mut self, now: Instant, delay: Duration, out: &mut Vec<f32>) {
        let (Some(first), Some(due)) = (self.first, now.checked_sub(delay)) else {
            return;
        };
        if due <= first {
            return;
        }
        let frames = ((due - first).as_secs_f64() * self.rate as f64).round() as usize;
        let frames = frames.min(self.pending.len() / self.channels);
        out.extend(self.pending.drain(..frames * self.channels));
        self.first = Some(first + self.time(frames));
    }
}

/// The GPU state of the scenes, made the first time one is shown.
fn scenes<'a>(scenes: &'a mut Option<Scenes>, target: &Target<'_>) -> &'a mut Scenes {
    scenes.get_or_insert_with(|| Scenes::new(target))
}

/// Show preset `id`: a scene of the visualizer's own, or a preset of the collections loaded into the engine.
fn load_item(
    engine: &mut Engine,
    scene: &mut Option<Scene>,
    collections: &Collections,
    id: &str,
    transition: Transition,
) -> Result<(), String> {
    if let Some(s) = Scene::from_name(id) {
        *scene = Some(s);
        return Ok(());
    }
    // After a scene, a blend would start from a preset that is no longer on screen.
    let transition = if scene.is_some() {
        Transition::Cut
    } else {
        transition
    };
    load(engine, collections, id, transition)?;
    *scene = None;
    Ok(())
}

pub(crate) fn load(
    engine: &mut Engine,
    collections: &Collections,
    id: &str,
    transition: Transition,
) -> Result<(), String> {
    let bytes = collections.read(id)?;
    engine
        .load_preset(&bytes, preset_name(id), transition)
        .map(|_| ())
        .map_err(|e| e.to_string())
}

/// The target an engine renders into: device, queue, size and format.
pub(crate) struct Target<'a> {
    pub(crate) device: &'a wgpu::Device,
    pub(crate) queue: &'a wgpu::Queue,
    pub(crate) width: u32,
    pub(crate) height: u32,
    pub(crate) format: wgpu::TextureFormat,
}

pub(crate) fn new_engine(
    target: Target<'_>,
    spec: OutputSpec,
    settings: &Settings,
    limits: &Limits,
    collections: &Collections,
) -> Result<Engine, String> {
    let cfg = EngineConfig {
        width: target.width,
        height: target.height,
        output_format: target.format,
        sample_rate: spec.sample_rate,
        fps: settings.fps.clamp(1, 120),
        auto_compat: true,
        // the host decides when to change presets
        preset_duration: 1e9,
        loop_budget: Some(limits.loop_budget),
        memory_budget: Some(limits.memory_budget),
        shader_loop_budget: Some(limits.shader_loop_budget),
        ..EngineConfig::default()
    };
    let mut engine = Engine::new(target.device, target.queue, cfg)
        .map_err(|e| format!("cannot start the engine: {e}"))?;
    engine.set_texture_provider(collections.textures(limits.texture_bytes));
    Ok(engine)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{device, picture, pixels};

    const PRESET: &str = "[preset00]\nMILKDROP_PRESET_VERSION=201\nPSVERSION=2\nPSVERSION_WARP=2\nPSVERSION_COMP=2\n\
        zoom=1.01\nwave_r=1\nwave_g=0.5\nwave_b=0.2\nwave_a=1\nper_frame_1=wave_r = 0.5 + 0.5*sin(time);\n\
        comp_1=`shader_body { ret = tex2D(sampler_main, uv).xyz + float3(0.2, 0.1, 0.3); }\n";

    fn ms(n: u64) -> Duration {
        Duration::from_millis(n)
    }

    #[test]
    fn the_frame_rate_counts_the_frames_of_each_second() {
        let start = Instant::now();
        let mut rate = FrameRate::new(start);
        let at = |n: u32| start + Duration::from_secs_f64(f64::from(n) / 60.0);
        assert_eq!((1..60).filter_map(|n| rate.frame(at(n))).count(), 0);
        let fps = rate.frame(at(60)).expect("a rate after a second");
        assert!((fps - 60.0).abs() < 0.1, "{fps}");
        // the next second at half the rate
        assert_eq!(
            (1..30).filter_map(|n| rate.frame(at(60 + 2 * n))).count(),
            0
        );
        let fps = rate.frame(at(120)).expect("a rate after the next second");
        assert!((fps - 30.0).abs() < 0.1, "{fps}");
    }

    #[test]
    fn audio_is_given_out_when_it_is_heard_less_the_delay() {
        // mono at 1 kHz: a frame a millisecond
        let mut p = Pacer::new(OutputSpec {
            sample_rate: 1000,
            channels: 1,
        });
        let t = Instant::now();
        let block = |from: usize| (from..from + 100).map(|i| i as f32).collect::<Vec<_>>();
        let mut out = Vec::new();
        // Read as it is heard, no delay: all of it at once, as before there was a pacer.
        p.push(&block(0), t, Duration::ZERO);
        p.take(t, Duration::ZERO, &mut out);
        assert_eq!(out, block(0));
        // A delay of 50 ms gives out half of the next block now, the rest 50 ms later.
        out.clear();
        p.push(&block(100), t + ms(100), Duration::ZERO);
        p.take(t + ms(100), ms(50), &mut out);
        assert_eq!(out, block(100)[..50]);
        out.clear();
        p.take(t + ms(150), ms(50), &mut out);
        assert_eq!(out, block(100)[50..]);
        // A block heard 300 ms after it arrives comes out evenly over those 300 ms.
        let mut p = Pacer::new(OutputSpec {
            sample_rate: 1000,
            channels: 1,
        });
        let big: Vec<f32> = (0..300).map(|i| i as f32).collect();
        p.push(&big, t, ms(300));
        for (at, until) in [(0, 0), (100, 100), (250, 250), (400, 300)] {
            out.clear();
            p.take(t + ms(at), Duration::ZERO, &mut out);
            let given = out.last().map_or(0, |s| *s as usize + 1);
            assert_eq!(given, until, "at {at} ms");
        }
    }

    #[test]
    fn stamps_that_drift_from_the_clock_are_corrected() {
        let spec = OutputSpec {
            sample_rate: 1000,
            channels: 2,
        };
        let t = Instant::now();
        let mut out = Vec::new();
        // 300 ms pending, heard from t on. The next block is heard 420 ms later than they end: all of it moves.
        let mut p = Pacer::new(spec);
        p.push(&[0.0; 600], t, ms(300));
        p.push(&[1.0; 200], t + ms(10), ms(810));
        p.take(t + ms(400), Duration::ZERO, &mut out);
        assert!(out.is_empty());
        p.take(t + ms(720), Duration::ZERO, &mut out);
        assert_eq!(out, [0.0; 600]);
        out.clear();
        p.take(t + ms(820), Duration::ZERO, &mut out);
        assert_eq!(out, [1.0; 200]);
        // Heard earlier than they end: what is pending moves forward.
        let mut p = Pacer::new(spec);
        p.push(&[0.0; 600], t, ms(300));
        p.push(&[1.0; 200], t, ms(200));
        out.clear();
        p.take(t, Duration::ZERO, &mut out);
        assert_eq!(out, [0.0; 400]);
        // Within the slack nothing moves.
        let mut p = Pacer::new(spec);
        p.push(&[0.0; 600], t, ms(300));
        p.push(&[1.0; 200], t, ms(420));
        out.clear();
        p.take(t + ms(300), Duration::ZERO, &mut out);
        assert_eq!(out, [0.0; 600]);
        // After a flush nothing old comes out.
        p.clear();
        out.clear();
        p.take(t + ms(2000), Duration::ZERO, &mut out);
        assert!(out.is_empty());
    }

    #[test]
    fn renders_a_collection_preset_within_the_phone_limits() {
        let Some((device, queue)) = device() else {
            eprintln!("SKIP: no wgpu adapter");
            return;
        };
        let dir = tempfile::tempdir().expect("tmp");
        std::fs::create_dir_all(dir.path().join("presets/Test")).expect("mkdir");
        std::fs::write(dir.path().join("presets/Test/glow.milk"), PRESET).expect("write");
        let collections = Collections::new(&[dir.path().into()], Vec::new());
        assert!(collections.contains("Test/glow.milk"));
        let (w, h) = (64, 36);
        let texture = picture(&device, w, h);
        let view = texture.create_view(&Default::default());
        let target = Target {
            device: &device,
            queue: &queue,
            width: w,
            height: h,
            format: wgpu::TextureFormat::Rgba8Unorm,
        };
        let spec = OutputSpec {
            sample_rate: 48_000,
            channels: 2,
        };
        let mut engine = new_engine(
            target,
            spec,
            &Settings::default(),
            &Limits::phone(),
            &collections,
        )
        .expect("engine");
        load(&mut engine, &collections, "Test/glow.milk", Transition::Cut).expect("load");
        let pcm: Vec<f32> = (0..1600 * 2)
            .map(|i| ((i as f32) * 0.03).sin() * 0.5)
            .collect();
        for frame in 0..10 {
            engine.push_pcm_f32(&pcm, 2);
            let mut enc = device.create_command_encoder(&Default::default());
            engine.render(
                &mut enc,
                &view,
                FrameClock {
                    time: f64::from(frame) / 30.0,
                    frame,
                },
            );
            queue.submit(Some(enc.finish()));
        }
        // read the last frame back: the composite shader adds a colour, so it is not black
        assert!(
            pixels(&device, &queue, &texture)
                .iter()
                .any(|px| px[0] > 30 && px[2] > 50),
            "the frame is black"
        );
        let usage = engine.expression_usage().expect("usage");
        assert!(!usage.loops_cut && !usage.memory_refused);
    }
}
