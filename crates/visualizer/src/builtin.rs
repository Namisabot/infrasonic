// SPDX-License-Identifier: GPL-3.0-only
//! The visualizer's own scenes beside the MilkDrop presets: an oscilloscope and a spectrum waterfall.
//!
//! Both draw a brightness into a texture of their own (the oscilloscope's lines with their afterglow, the waterfall's
//! levels over time), which a last pass colours through the scheme's colour table onto the window. They stand in the
//! playlist under the names [`OSCILLOSCOPE`] and [`WATERFALL`].

use web_time::Instant;

use infrasonic_engine::output::OutputSpec;
use infrasonic_engine::spectrum::Spectrum;

use crate::render::Target;
use crate::{Afterglow, OscilloscopeSettings, Scheme, ScopeView, Settings};

/// Ids of the scenes, as an [`crate::Order`] names them.
pub const OSCILLOSCOPE: &str = "builtin:oscilloscope";
pub const WATERFALL: &str = "builtin:waterfall";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Scene {
    Oscilloscope,
    Waterfall,
}

impl Scene {
    pub(crate) fn from_name(name: &str) -> Option<Self> {
        match name {
            OSCILLOSCOPE => Some(Self::Oscilloscope),
            WATERFALL => Some(Self::Waterfall),
            _ => None,
        }
    }
}

/// Stereo frames the oscilloscope keeps, and the frames one trace shows (43 ms at 48 kHz: two periods of 50 Hz).
const HISTORY: usize = 8192;
const WINDOW: usize = 2048;
/// Points of one trace at most.
const POINTS: usize = 1024;
/// Frequency bands (columns) and rows of the waterfall.
const BANDS: u32 = 512;
const ROWS: u32 = 512;
/// The waterfall's range: −90 dB is dark, 0 dB brightest.
const FLOOR_DB: f32 = -90.0;

/// A colour table of 256 entries from quiet to loud, as RGBA bytes.
pub(crate) fn colours(scheme: Scheme) -> Vec<u8> {
    let stops: Vec<(f32, [u8; 3])> = match scheme {
        Scheme::Phosphor => vec![
            (0.0, [0, 0, 0]),
            (0.45, [16, 120, 52]),
            (0.85, [70, 255, 130]),
            (1.0, [215, 255, 225]),
        ],
        Scheme::Amber => vec![
            (0.0, [0, 0, 0]),
            (0.45, [140, 64, 0]),
            (0.85, [255, 176, 0]),
            (1.0, [255, 236, 180]),
        ],
        Scheme::Ice => vec![
            (0.0, [0, 0, 0]),
            (0.35, [10, 40, 120]),
            (0.75, [60, 150, 255]),
            (1.0, [235, 248, 255]),
        ],
        Scheme::Fire => vec![
            (0.0, [0, 0, 0]),
            (0.35, [170, 0, 0]),
            (0.65, [255, 130, 0]),
            (0.85, [255, 230, 60]),
            (1.0, [255, 255, 235]),
        ],
        // matplotlib's magma and viridis, every eighth of the way
        Scheme::Magma => vec![
            (0.0, [0, 0, 4]),
            (0.125, [28, 16, 68]),
            (0.25, [79, 18, 123]),
            (0.375, [129, 37, 129]),
            (0.5, [181, 54, 122]),
            (0.625, [229, 80, 100]),
            (0.75, [251, 135, 97]),
            (0.875, [254, 194, 135]),
            (1.0, [252, 253, 191]),
        ],
        Scheme::Viridis => vec![
            (0.0, [68, 1, 84]),
            (0.125, [72, 40, 120]),
            (0.25, [62, 73, 137]),
            (0.375, [49, 104, 142]),
            (0.5, [38, 130, 142]),
            (0.625, [31, 158, 137]),
            (0.75, [53, 183, 121]),
            (0.875, [110, 206, 88]),
            (1.0, [253, 231, 37]),
        ],
        Scheme::Rainbow => vec![
            (0.0, [0, 0, 0]),
            (0.12, [80, 0, 160]),
            (0.3, [0, 60, 255]),
            (0.45, [0, 220, 255]),
            (0.6, [0, 230, 60]),
            (0.75, [255, 230, 0]),
            (0.9, [255, 120, 0]),
            (1.0, [255, 30, 30]),
        ],
        Scheme::Gray => vec![(0.0, [0, 0, 0]), (1.0, [255, 255, 255])],
        Scheme::Cover { dark, bright } => vec![
            (0.0, [0, 0, 0]),
            (0.45, dark),
            (0.85, bright),
            (1.0, bright.map(|c| ((u16::from(c) + 255) / 2) as u8)),
        ],
    };
    let mut table = Vec::with_capacity(256 * 4);
    for i in 0..256 {
        let t = i as f32 / 255.0;
        let upper = stops
            .iter()
            .position(|s| s.0 >= t)
            .unwrap_or(stops.len() - 1);
        let (b, cb) = stops[upper];
        let (a, ca) = stops[upper.saturating_sub(1)];
        let k = if b > a { (t - a) / (b - a) } else { 1.0 };
        for c in 0..3 {
            table
                .push((f32::from(ca[c]) + (f32::from(cb[c]) - f32::from(ca[c])) * k).round() as u8);
        }
        table.push(255);
    }
    table
}

/// Where the trace starts in `mono`: at the last rising zero crossing that still leaves a whole [`WINDOW`] after it,
/// so that a steady tone stands still; the newest window if there is none.
pub(crate) fn trigger(mono: &[f32]) -> usize {
    let last = mono.len().saturating_sub(WINDOW);
    (1..=last)
        .rev()
        .take(WINDOW)
        .find(|&i| mono[i - 1] < 0.0 && mono[i] >= 0.0)
        .unwrap_or(last)
}

/// A triangle over the whole target, with texture coordinates (0, 0) at the top left.
const FULL: &str = r#"
struct Full {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vs_full(@builtin(vertex_index) i: u32) -> Full {
    let p = vec2<f32>(f32((i << 1u) & 2u), f32(i & 2u));
    var o: Full;
    o.pos = vec4<f32>(p * 2.0 - 1.0, 0.0, 1.0);
    o.uv = vec2<f32>(p.x, 1.0 - p.y);
    return o;
}
"#;

/// The afterglow: last frame's brightness, faded (`fade.x` times, less `fade.y`).
const FADE: &str = r#"
@group(0) @binding(0) var previous: texture_2d<f32>;
@group(0) @binding(1) var<uniform> fade: vec4<f32>;

@fragment
fn fs_fade(in: Full) -> @location(0) vec4<f32> {
    let v = textureLoad(previous, vec2<i32>(in.pos.xy), 0).r;
    return vec4<f32>(max(v * fade.x - fade.y, 0.0), 0.0, 0.0, 1.0);
}
"#;

/// A trace: quads along it, `edge` -1 to 1 across; a bright core (`line.x` of the half width) and a fainter glow
/// (`line.y`) around it.
const LINE: &str = r#"
struct Line {
    @builtin(position) pos: vec4<f32>,
    @location(0) edge: f32,
};

@group(0) @binding(0) var<uniform> line: vec4<f32>;

@vertex
fn vs_line(@location(0) pos: vec2<f32>, @location(1) edge: f32) -> Line {
    var o: Line;
    o.pos = vec4<f32>(pos, 0.0, 1.0);
    o.edge = edge;
    return o;
}

@fragment
fn fs_line(in: Line) -> @location(0) vec4<f32> {
    let e = abs(in.edge);
    let core = 1.0 - smoothstep(line.x * 0.5, line.x, e);
    let glow = line.y * (1.0 - e) * (1.0 - e);
    return vec4<f32>(max(core, glow), 0.0, 0.0, 1.0);
}
"#;

/// The picture: brightness through the colour table. `view.x`: 0 the oscilloscope, 1 the waterfall upright, 2 the
/// waterfall across; `view.y`: the waterfall's newest row (texture coordinate); `view.z`: 1 with a grid.
const COLOUR: &str = r#"
@group(0) @binding(0) var value: texture_2d<f32>;
@group(0) @binding(1) var table: texture_2d<f32>;
@group(0) @binding(2) var filtered: sampler;
@group(0) @binding(3) var<uniform> view: vec4<f32>;

@fragment
fn fs_colour(in: Full) -> @location(0) vec4<f32> {
    var v = 0.0;
    if (view.x < 0.5) {
        v = textureLoad(value, vec2<i32>(in.pos.xy), 0).r;
    } else {
        var freq = in.uv.x;
        var age = in.uv.y;
        if (view.x > 1.5) {
            freq = 1.0 - in.uv.y;
            age = 1.0 - in.uv.x;
        }
        // The loudest band under the pixel, also where a pixel spans several bands.
        let step = fwidth(freq) * 0.25;
        for (var i = -1.5; i < 2.0; i += 1.0) {
            v = max(v, textureSampleLevel(value, filtered, vec2<f32>(freq + i * step, view.y - age), 0.0).r);
        }
    }
    var c = textureSampleLevel(table, filtered, vec2<f32>(v, 0.5), 0.0).rgb;
    if (view.z > 0.5) {
        let cells = in.uv * vec2<f32>(10.0, 8.0);
        let d = abs(fract(cells - 0.5) - 0.5) / fwidth(cells);
        let on = 1.0 - min(min(d.x, d.y), 1.0);
        let grid = textureSampleLevel(table, filtered, vec2<f32>(0.55, 0.5), 0.0).rgb;
        c = max(c, grid * on * 0.35);
    }
    return vec4<f32>(c, 1.0);
}
"#;

/// The scenes' GPU state, made when one is first shown.
pub(crate) struct Scenes {
    table: wgpu::Texture,
    scheme: Option<Scheme>,
    smooth: wgpu::Sampler,
    colour: wgpu::RenderPipeline,
    view: wgpu::Buffer,
    fade: wgpu::RenderPipeline,
    fade_uniform: wgpu::Buffer,
    line: wgpu::RenderPipeline,
    line_uniform: wgpu::Buffer,
    vertices: wgpu::Buffer,
    /// Two brightness textures in turn: last frame's and this one's.
    glow: [wgpu::Texture; 2],
    current: usize,
    /// The oscilloscope's audio: the last stereo frames, and the gain that keeps quiet music visible.
    history: Vec<f32>,
    gain: f32,
    /// The waterfall: levels by band (columns) over time (rows, `head` is the next one written).
    fall: wgpu::Texture,
    head: u32,
    spectrum: Spectrum,
    rate: u32,
    rows_due: f64,
    levels: Vec<f32>,
    row: Vec<u8>,
    last: Instant,
}

fn glow_texture(device: &wgpu::Device, width: u32, height: u32) -> wgpu::Texture {
    device.create_texture(&wgpu::TextureDescriptor {
        label: Some("oscilloscope"),
        size: wgpu::Extent3d {
            width: width.max(1),
            height: height.max(1),
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
        view_formats: &[],
    })
}

fn uniform(device: &wgpu::Device, label: &str) -> wgpu::Buffer {
    device.create_buffer(&wgpu::BufferDescriptor {
        label: Some(label),
        size: 16,
        usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    })
}

fn bytes(v: [f32; 4]) -> Vec<u8> {
    v.iter().flat_map(|f| f.to_le_bytes()).collect()
}

impl Scenes {
    pub(crate) fn new(target: &Target<'_>) -> Self {
        let device = target.device;
        let module = |label: &str, code: String| {
            device.create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some(label),
                source: wgpu::ShaderSource::Wgsl(code.into()),
            })
        };
        let fade = module("fade", format!("{FULL}{FADE}"));
        let line = module("line", LINE.into());
        let colour = module("colour", format!("{FULL}{COLOUR}"));
        let pipeline = |module: &wgpu::ShaderModule,
                        label: &str,
                        vs: &str,
                        fs: &str,
                        format: wgpu::TextureFormat,
                        blend: Option<wgpu::BlendState>,
                        buffers: &[Option<wgpu::VertexBufferLayout<'_>>]| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: None,
                vertex: wgpu::VertexState {
                    module,
                    entry_point: Some(vs),
                    compilation_options: Default::default(),
                    buffers,
                },
                primitive: wgpu::PrimitiveState::default(),
                depth_stencil: None,
                multisample: wgpu::MultisampleState::default(),
                fragment: Some(wgpu::FragmentState {
                    module,
                    entry_point: Some(fs),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format,
                        blend,
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                multiview_mask: None,
                cache: None,
            })
        };
        let max = wgpu::BlendComponent {
            src_factor: wgpu::BlendFactor::One,
            dst_factor: wgpu::BlendFactor::One,
            operation: wgpu::BlendOperation::Max,
        };
        let line_layout = wgpu::VertexBufferLayout {
            array_stride: 12,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &wgpu::vertex_attr_array![0 => Float32x2, 1 => Float32],
        };
        let glow_format = wgpu::TextureFormat::Rgba8Unorm;
        let table = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("colour table"),
            size: wgpu::Extent3d {
                width: 256,
                height: 1,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let fall = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("waterfall"),
            size: wgpu::Extent3d {
                width: BANDS,
                height: ROWS,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::R8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let rate = 48_000;
        Self {
            colour: pipeline(
                &colour,
                "colour",
                "vs_full",
                "fs_colour",
                target.format,
                None,
                &[],
            ),
            fade: pipeline(&fade, "fade", "vs_full", "fs_fade", glow_format, None, &[]),
            line: pipeline(
                &line,
                "line",
                "vs_line",
                "fs_line",
                glow_format,
                Some(wgpu::BlendState {
                    color: max,
                    alpha: max,
                }),
                &[Some(line_layout)],
            ),
            table,
            scheme: None,
            smooth: device.create_sampler(&wgpu::SamplerDescriptor {
                label: Some("scenes"),
                address_mode_u: wgpu::AddressMode::ClampToEdge,
                address_mode_v: wgpu::AddressMode::Repeat,
                mag_filter: wgpu::FilterMode::Linear,
                min_filter: wgpu::FilterMode::Linear,
                ..Default::default()
            }),
            view: uniform(device, "view"),
            fade_uniform: uniform(device, "fade"),
            line_uniform: uniform(device, "line"),
            vertices: device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("traces"),
                size: (2 * (POINTS - 1) * 6 * 12) as u64,
                usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }),
            glow: [
                glow_texture(device, target.width, target.height),
                glow_texture(device, target.width, target.height),
            ],
            current: 0,
            history: Vec::with_capacity(HISTORY * 2),
            gain: 1.0,
            fall,
            head: 0,
            spectrum: Spectrum::new(rate, BANDS as usize),
            rate,
            rows_due: 0.0,
            levels: Vec::new(),
            row: vec![0; BANDS as usize],
            last: Instant::now(),
        }
    }

    pub(crate) fn resize(&mut self, target: &Target<'_>) {
        self.glow = [
            glow_texture(target.device, target.width, target.height),
            glow_texture(target.device, target.width, target.height),
        ];
    }

    /// Take the audio played since the last frame (interleaved in `spec`).
    pub(crate) fn push(
        &mut self,
        scene: Scene,
        target: &Target<'_>,
        pcm: &[f32],
        spec: OutputSpec,
        settings: &Settings,
    ) {
        let channels = spec.channels.max(1);
        match scene {
            Scene::Oscilloscope => {
                for frame in pcm.chunks_exact(channels) {
                    let left = frame[0];
                    let right = frame.get(1).copied().unwrap_or(left);
                    self.history.extend([left, right]);
                }
                let extra = self.history.len().saturating_sub(HISTORY * 2);
                self.history.drain(..extra);
            }
            Scene::Waterfall => {
                let seconds = f64::from(settings.waterfall.seconds.clamp(1.0, 60.0));
                self.push_rows(target, pcm, spec, seconds)
            }
        }
    }

    /// Write the rows that are due since the last frame, each from its share of `pcm`.
    fn push_rows(&mut self, target: &Target<'_>, pcm: &[f32], spec: OutputSpec, on_screen: f64) {
        let channels = spec.channels.max(1);
        if spec.sample_rate != self.rate {
            self.rate = spec.sample_rate;
            self.spectrum = Spectrum::new(spec.sample_rate, BANDS as usize);
        }
        let now = Instant::now();
        let seconds = now.duration_since(self.last).as_secs_f64();
        self.last = now;
        // Not more than a screen's worth after a pause.
        self.rows_due =
            (self.rows_due + seconds * f64::from(ROWS) / on_screen).min(f64::from(ROWS));
        let rows = self.rows_due as usize;
        self.rows_due -= rows as f64;
        if rows == 0 {
            self.spectrum.push(pcm, channels);
            return;
        }
        let frames = pcm.len() / channels;
        for r in 0..rows {
            let (from, to) = (frames * r / rows, frames * (r + 1) / rows);
            self.spectrum
                .push(&pcm[from * channels..to * channels], channels);
            self.spectrum.analyze(&mut self.levels);
            for (b, &db) in self.row.iter_mut().zip(&self.levels) {
                *b = ((db - FLOOR_DB) / -FLOOR_DB * 255.0).clamp(0.0, 255.0) as u8;
            }
            target.queue.write_texture(
                wgpu::TexelCopyTextureInfo {
                    texture: &self.fall,
                    mip_level: 0,
                    origin: wgpu::Origin3d {
                        x: 0,
                        y: self.head,
                        z: 0,
                    },
                    aspect: wgpu::TextureAspect::All,
                },
                &self.row,
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(BANDS),
                    rows_per_image: None,
                },
                wgpu::Extent3d {
                    width: BANDS,
                    height: 1,
                    depth_or_array_layers: 1,
                },
            );
            self.head = (self.head + 1) % ROWS;
        }
    }

    pub(crate) fn render(
        &mut self,
        scene: Scene,
        target: &Target<'_>,
        enc: &mut wgpu::CommandEncoder,
        out: &wgpu::TextureView,
        settings: &Settings,
    ) {
        let scheme = match scene {
            Scene::Oscilloscope => settings.oscilloscope.scheme,
            Scene::Waterfall => settings.waterfall.scheme,
        };
        if self.scheme != Some(scheme) {
            self.scheme = Some(scheme);
            target.queue.write_texture(
                self.table.as_image_copy(),
                &colours(scheme),
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(256 * 4),
                    rows_per_image: None,
                },
                self.table.size(),
            );
        }
        let (value, view) = match scene {
            Scene::Oscilloscope => {
                self.trace(target, enc, &settings.oscilloscope);
                let grid = if settings.oscilloscope.grid { 1.0 } else { 0.0 };
                (
                    self.glow[self.current].create_view(&Default::default()),
                    [0.0, 0.0, grid, 0.0],
                )
            }
            Scene::Waterfall => {
                let across = if target.width > target.height {
                    2.0
                } else {
                    1.0
                };
                let newest = (self.head as f32 - 0.5) / ROWS as f32;
                (
                    self.fall.create_view(&Default::default()),
                    [across, newest, 0.0, 0.0],
                )
            }
        };
        target.queue.write_buffer(&self.view, 0, &bytes(view));
        let table = self.table.create_view(&Default::default());
        let group = target.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("colour"),
            layout: &self.colour.get_bind_group_layout(0),
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&value),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&table),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::Sampler(&self.smooth),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: self.view.as_entire_binding(),
                },
            ],
        });
        let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("colour"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: out,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                    store: wgpu::StoreOp::Store,
                },
            })],
            ..Default::default()
        });
        pass.set_pipeline(&self.colour);
        pass.set_bind_group(0, &group, &[]);
        pass.draw(0..3, 0..1);
    }

    /// Draw this frame's traces over the faded last frame into the other brightness texture.
    fn trace(
        &mut self,
        target: &Target<'_>,
        enc: &mut wgpu::CommandEncoder,
        s: &OscilloscopeSettings,
    ) {
        let (width, height) = (target.width.max(1) as f32, target.height.max(1) as f32);
        let points = self.points(s.view, width, height);
        // Line width in pixels, for a picture 720 pixels high; the glow reaches four times as far.
        let scale = width.min(height) / 720.0;
        let core = (if s.bold { 3.0 } else { 1.6 } * scale).max(1.0);
        let half = core * 2.0;
        let mut data: Vec<f32> = Vec::with_capacity(points.iter().map(|p| p.len() * 18).sum());
        for trace in &points {
            for w in trace.windows(2) {
                let ([x0, y0], [x1, y1]) = (w[0], w[1]);
                let (dx, dy) = (x1 - x0, y1 - y0);
                let len = (dx * dx + dy * dy).sqrt().max(1e-3);
                let (ux, uy) = (dx / len * half, dy / len * half);
                // Across (normal) and a little beyond both ends, so that the segments join.
                let (nx, ny) = (-uy, ux);
                let a = [x0 - ux + nx, y0 - uy + ny, 1.0];
                let b = [x0 - ux - nx, y0 - uy - ny, -1.0];
                let c = [x1 + ux + nx, y1 + uy + ny, 1.0];
                let d = [x1 + ux - nx, y1 + uy - ny, -1.0];
                for v in [a, b, c, c, b, d] {
                    data.extend([v[0] / width * 2.0 - 1.0, 1.0 - v[1] / height * 2.0, v[2]]);
                }
            }
        }
        let fade = match s.afterglow {
            Afterglow::Off => [0.0, 1.0, 0.0, 0.0],
            Afterglow::Short => [0.72, 0.01, 0.0, 0.0],
            Afterglow::Long => [0.9, 0.004, 0.0, 0.0],
        };
        target
            .queue
            .write_buffer(&self.fade_uniform, 0, &bytes(fade));
        target
            .queue
            .write_buffer(&self.line_uniform, 0, &bytes([0.5, 0.42, 0.0, 0.0]));
        let vertices: Vec<u8> = data.iter().flat_map(|f| f.to_le_bytes()).collect();
        target.queue.write_buffer(&self.vertices, 0, &vertices);

        let previous = self.glow[self.current].create_view(&Default::default());
        self.current = 1 - self.current;
        let next = self.glow[self.current].create_view(&Default::default());
        let fade_group = target.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("fade"),
            layout: &self.fade.get_bind_group_layout(0),
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&previous),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: self.fade_uniform.as_entire_binding(),
                },
            ],
        });
        let line_group = target.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("line"),
            layout: &self.line.get_bind_group_layout(0),
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: self.line_uniform.as_entire_binding(),
            }],
        });
        let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("trace"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &next,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                    store: wgpu::StoreOp::Store,
                },
            })],
            ..Default::default()
        });
        pass.set_pipeline(&self.fade);
        pass.set_bind_group(0, &fade_group, &[]);
        pass.draw(0..3, 0..1);
        if !data.is_empty() {
            pass.set_pipeline(&self.line);
            pass.set_bind_group(0, &line_group, &[]);
            pass.set_vertex_buffer(0, self.vertices.slice(..vertices.len() as u64));
            pass.draw(0..(data.len() / 3) as u32, 0..1);
        }
    }

    /// The traces of `view`, in pixels.
    fn points(&mut self, view: ScopeView, width: f32, height: f32) -> Vec<Vec<[f32; 2]>> {
        let frames = self.history.len() / 2;
        if frames < 2 {
            return Vec::new();
        }
        // A gain that rises slowly and falls fast, so that the loudest moments reach 80 % of the room.
        let peak = self.history.iter().fold(0.0f32, |m, s| m.max(s.abs()));
        let want = (0.8 / peak.max(1e-4)).clamp(1.0, 6.0);
        self.gain = if want < self.gain {
            want
        } else {
            self.gain + (want - self.gain) * 0.02
        };
        let g = self.gain;
        let mono: Vec<f32> = self
            .history
            .chunks_exact(2)
            .map(|f| (f[0] + f[1]) * 0.5)
            .collect();
        let step = |n: usize| n.div_ceil(POINTS).max(1);
        match view {
            ScopeView::Wave | ScopeView::Stereo => {
                let start = trigger(&mono);
                let n = WINDOW.min(frames - start);
                let x = |i: usize| i as f32 / (n - 1).max(1) as f32 * width;
                let channel = |c: Option<usize>, middle: f32, room: f32| -> Vec<[f32; 2]> {
                    (0..n)
                        .step_by(step(n))
                        .map(|i| {
                            let s = match c {
                                Some(c) => self.history[(start + i) * 2 + c],
                                None => mono[start + i],
                            };
                            [x(i), middle - (s * g).clamp(-1.0, 1.0) * room]
                        })
                        .collect()
                };
                if view == ScopeView::Wave {
                    vec![channel(None, height * 0.5, height * 0.45)]
                } else {
                    vec![
                        channel(Some(0), height * 0.25, height * 0.22),
                        channel(Some(1), height * 0.75, height * 0.22),
                    ]
                }
            }
            ScopeView::Xy => {
                // Mono is a vertical line, the sides spread it out; the newest window.
                let n = WINDOW.min(frames);
                let room = width.min(height) * 0.45;
                let from = frames - n;
                vec![
                    (from..frames)
                        .step_by(step(n))
                        .map(|i| {
                            let (l, r) = (self.history[i * 2] * g, self.history[i * 2 + 1] * g);
                            let side = ((l - r) * std::f32::consts::FRAC_1_SQRT_2).clamp(-1.0, 1.0);
                            let mid = ((l + r) * std::f32::consts::FRAC_1_SQRT_2).clamp(-1.0, 1.0);
                            [width * 0.5 + side * room, height * 0.5 - mid * room]
                        })
                        .collect(),
                ]
            }
        }
    }
}

/// Two colours of a cover for [`Scheme::Cover`] from its RGBA `pixels`: a dark one from the darker half and a bright
/// one from the most colourful quarter of the lighter half, each brought to a fixed brightness so
/// that the scheme runs from dark to bright on any cover.
pub fn cover_colours(pixels: &[u8]) -> ([u8; 3], [u8; 3]) {
    let mut px: Vec<[u8; 3]> = pixels.chunks_exact(4).map(|p| [p[0], p[1], p[2]]).collect();
    let lum = |c: &[u8; 3]| 30 * u32::from(c[0]) + 59 * u32::from(c[1]) + 11 * u32::from(c[2]);
    let chroma = |c: &[u8; 3]| c.iter().max().unwrap_or(&0) - c.iter().min().unwrap_or(&0);
    px.sort_by_key(lum);
    let half = px.len() / 2;
    let mut light = px[half..].to_vec();
    light.sort_by_key(|c| std::cmp::Reverse(chroma(c)));
    (
        mean(&px[..half.max(1).min(px.len())], 90),
        mean(&light[..(light.len() / 4).max(1).min(light.len())], 255),
    )
}

/// The mean colour of `pixels`, scaled so that its strongest channel is `top`; gray if there are
/// none or all are black.
fn mean(pixels: &[[u8; 3]], top: u8) -> [u8; 3] {
    let mut sums = [0u64; 3];
    for c in pixels {
        for (s, v) in sums.iter_mut().zip(c) {
            *s += u64::from(*v);
        }
    }
    let strongest = sums.iter().copied().max().unwrap_or(0);
    if strongest == 0 {
        return [top; 3];
    }
    sums.map(|s| (s as f64 / strongest as f64 * f64::from(top)).round() as u8)
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;
    use crate::testing::{device, picture, pixels};

    const RATE: u32 = 48_000;
    const SPEC: OutputSpec = OutputSpec {
        sample_rate: RATE,
        channels: 2,
    };

    fn sine(freq: f32, amplitude: f32, frames: usize, phase: usize) -> Vec<f32> {
        (phase..phase + frames)
            .flat_map(|i| {
                let s = amplitude * (std::f32::consts::TAU * freq * i as f32 / RATE as f32).sin();
                [s, s]
            })
            .collect()
    }

    /// Render `scene` after `pcm` into a picture of `w` x `h` and give its pixels.
    fn render(
        scene: Scene,
        settings: &Settings,
        pcm: &[f32],
        w: u32,
        h: u32,
    ) -> Option<Vec<[u8; 4]>> {
        let Some((device, queue)) = device() else {
            eprintln!("SKIP: no wgpu adapter");
            return None;
        };
        let texture = picture(&device, w, h);
        let target = Target {
            device: &device,
            queue: &queue,
            width: w,
            height: h,
            format: wgpu::TextureFormat::Rgba8Unorm,
        };
        let mut scenes = Scenes::new(&target);
        // A second of rows is due for the waterfall.
        scenes.last = Instant::now() - Duration::from_secs(1);
        scenes.push(scene, &target, pcm, SPEC, settings);
        let mut enc = device.create_command_encoder(&Default::default());
        scenes.render(
            scene,
            &target,
            &mut enc,
            &texture.create_view(&Default::default()),
            settings,
        );
        queue.submit(Some(enc.finish()));
        Some(pixels(&device, &queue, &texture))
    }

    fn bright(px: [u8; 4]) -> bool {
        u32::from(px[0]) + u32::from(px[1]) + u32::from(px[2]) > 300
    }

    #[test]
    fn the_oscilloscope_draws_a_steady_tone_across_the_middle() {
        let (w, h) = (160, 90);
        let Some(px) = render(
            Scene::Oscilloscope,
            &Settings::default(),
            &sine(440.0, 0.5, 4096, 0),
            w,
            h,
        ) else {
            return;
        };
        let at = |x: u32, y: u32| px[(y * w + x) as usize];
        // Every column has the trace somewhere between a quarter and three quarters of the height.
        for x in (2..w - 2).step_by(4) {
            assert!(
                (h / 5..h * 4 / 5).any(|y| bright(at(x, y))),
                "column {x} has no trace"
            );
        }
        assert!(
            (0..w).all(|x| !bright(at(x, 2)) && !bright(at(x, h - 3))),
            "the trace stays in the middle"
        );
        // Phosphor: green.
        let lit = px
            .iter()
            .copied()
            .filter(|&p| bright(p))
            .collect::<Vec<_>>();
        assert!(
            lit.iter().all(|p| p[1] >= p[0] && p[1] >= p[2]),
            "{:?}",
            lit.first()
        );
    }

    #[test]
    fn the_waterfall_shows_a_tone_at_its_frequency_newest_first() {
        let settings = Settings::default();
        let pcm = sine(1000.0, 0.5, RATE as usize, 0);
        // Where 1 kHz and 100 Hz are across the picture, from 20 Hz to 20 kHz.
        let at = |f: f32| (f / 20.0).ln() / 1000f32.ln();
        // Upright: frequency across, the newest row at the top.
        let (w, h) = (90, 160);
        let Some(px) = render(Scene::Waterfall, &settings, &pcm, w, h) else {
            return;
        };
        // A steady tone is a line one or two pixels wide; look for it next to where it should be.
        let pixel = |x: f32, y: u32| {
            let x = (x * w as f32) as u32;
            (x - 2..=x + 2)
                .map(|x| px[(y * w + x) as usize])
                .max_by_key(|p| u32::from(p[0]) + u32::from(p[1]) + u32::from(p[2]))
                .unwrap_or_default()
        };
        assert!(
            bright(pixel(at(1000.0), 1)),
            "1 kHz at the top: {:?}",
            pixel(at(1000.0), 1)
        );
        assert!(!bright(pixel(at(100.0), 1)), "nothing at 100 Hz");
        // A second of rows is a tenth of the ten seconds the picture holds; below them nothing was played yet.
        assert!(!bright(pixel(at(1000.0), h / 2)), "the older half is empty");
        // Across: frequency up, the newest column at the right.
        let (w, h) = (160, 90);
        let Some(px) = render(Scene::Waterfall, &settings, &pcm, w, h) else {
            return;
        };
        let pixel = |x: u32, f: f32| {
            let y = ((1.0 - f) * h as f32) as u32;
            (y - 2..=y + 2)
                .map(|y| px[(y * w + x) as usize])
                .max_by_key(|p| u32::from(p[0]) + u32::from(p[1]) + u32::from(p[2]))
                .unwrap_or_default()
        };
        assert!(bright(pixel(w - 2, at(1000.0))), "1 kHz at the right");
        assert!(!bright(pixel(w - 2, at(100.0))));
        assert!(!bright(pixel(w / 2, at(1000.0))));
    }

    #[test]
    fn a_steady_tone_triggers_at_the_same_phase() {
        let mono = |phase: usize| -> Vec<f32> {
            sine(440.0, 0.5, HISTORY, phase)
                .iter()
                .step_by(2)
                .copied()
                .collect()
        };
        for phase in [0, 17, 50, 99] {
            let m = mono(phase);
            let start = trigger(&m);
            assert!(start + WINDOW <= m.len());
            assert!(
                m[start - 1] < 0.0 && m[start] >= 0.0,
                "a rising zero crossing at {start}"
            );
            assert!(m[start] < 0.03, "{}", m[start]);
        }
        // Without a crossing: the newest window.
        assert_eq!(trigger(&[0.5; 4096]), 4096 - WINDOW);
    }

    #[test]
    fn colour_tables_run_from_dark_to_bright() {
        let lum = |t: &[u8], i: usize| {
            0.2126 * f32::from(t[i * 4])
                + 0.7152 * f32::from(t[i * 4 + 1])
                + 0.0722 * f32::from(t[i * 4 + 2])
        };
        for scheme in [
            Scheme::Phosphor,
            Scheme::Amber,
            Scheme::Ice,
            Scheme::Fire,
            Scheme::Magma,
            Scheme::Viridis,
            Scheme::Rainbow,
            Scheme::Gray,
            Scheme::Cover {
                dark: [40, 10, 60],
                bright: [250, 120, 40],
            },
        ] {
            let t = colours(scheme);
            assert_eq!(t.len(), 1024);
            assert!(lum(&t, 0) < 40.0, "{scheme:?} starts dark");
            assert!(
                lum(&t, 200) > lum(&t, 20) + 60.0,
                "{scheme:?} gets brighter"
            );
        }
        let gray = colours(Scheme::Gray);
        assert_eq!(&gray[128 * 4..128 * 4 + 4], &[128, 128, 128, 255]);
    }

    #[test]
    fn cover_colours_come_from_its_shadows_and_its_brightest_colours() {
        // half black-blue, half bright red and some white
        let mut px = Vec::new();
        for _ in 0..50 {
            px.extend([0, 0, 40, 255]);
        }
        for i in 0..50 {
            px.extend(if i < 20 {
                [250, 10, 10, 255]
            } else {
                [240, 240, 240, 255]
            });
        }
        let (dark, bright) = cover_colours(&px);
        assert_eq!(dark, [0, 0, 90]);
        assert_eq!(bright, [255, 10, 10]);
        assert_eq!(cover_colours(&[]), ([90; 3], [255; 3]));
        assert_eq!(cover_colours(&[0, 0, 0, 255]), ([90; 3], [255; 3]));
    }
}
