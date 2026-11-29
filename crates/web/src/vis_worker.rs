// SPDX-License-Identifier: GPL-3.0-only
//! The visualizer worker: the visualizer in a worker of its own, so that rendering never holds up
//! the audio worker, and a preset that brings the renderer down takes nothing else with it (a
//! panic ends a WebAssembly program). It renders with WebGPU into the canvas the page hands over,
//! a frame per `requestAnimationFrame` while the page shows it, from the audio the audio worker
//! sends over a port: what it gave the worklet, and how long until that is heard.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use infrasonic_engine::output::OutputSpec;
use infrasonic_engine::scope::Scope;
use infrasonic_visualizer::{Collections, Limits, Visualizer, cover_colours};
use js_sys::{Float32Array, Reflect};
use wasm_bindgen::JsCast;
use wasm_bindgen::prelude::*;
use wasm_bindgen_futures::JsFuture;
use web_sys::{Blob, DedicatedWorkerGlobalScope, File, MessageEvent, MessagePort, OffscreenCanvas};

use crate::archives;
use crate::js::err as js_err;
use crate::protocol::{FromVisualizer, Storing, ToVisualizer, parse};
/// Side of the picture the cover's colours are taken from.
const COVER_SIDE: u32 = 48;

type Handler = Closure<dyn FnMut(MessageEvent)>;

struct State {
    vis: Rc<Visualizer>,
    scope: Arc<Scope>,
    spec: Option<OutputSpec>,
    visible: bool,
    scheduled: bool,
    /// What the page was told last.
    reported: (Option<String>, bool, Option<String>),
    /// Bumped by every `Collections`, so that a slow load does not win over a newer one.
    loading: u32,
    /// Keeps the audio port and its handler.
    _audio: Option<(MessagePort, Handler)>,
}

thread_local! {
    static STATE: RefCell<Option<State>> = const { RefCell::new(None) };
    static FRAME: RefCell<Option<Closure<dyn FnMut()>>> = const { RefCell::new(None) };
}

fn scope() -> DedicatedWorkerGlobalScope {
    js_sys::global().unchecked_into()
}

fn post(m: &FromVisualizer) {
    let _ = scope().post_message(&JsValue::from_str(&m.to_json()));
}

/// Tell the page how a download or import goes.
fn tell(step: Storing) {
    post(&FromVisualizer::Storing { step });
}

fn with_state<R>(f: impl FnOnce(&mut State) -> R) -> Option<R> {
    STATE.with(|s| s.borrow_mut().as_mut().map(f))
}

/// Entry point of the worker program.
pub fn start() {
    console_error_panic_hook::set_once();
    let scope_ = Scope::new();
    let vis = Visualizer::new(Arc::clone(&scope_));
    vis.set_limits(Limits::phone());
    STATE.with(|s| {
        *s.borrow_mut() = Some(State {
            vis: Rc::new(vis),
            scope: scope_,
            spec: None,
            visible: false,
            scheduled: false,
            reported: (None, false, None),
            loading: 0,
            _audio: None,
        })
    });
    FRAME.with(|f| *f.borrow_mut() = Some(Closure::new(frame)));
    let on_message = Closure::<dyn FnMut(MessageEvent)>::new(|e: MessageEvent| {
        let data = e.data();
        // `{ msg: "<json>", canvas, port }` for Attach, `{ msg, file }` for Import, a JSON
        // string otherwise.
        let (text, extra) = match data.as_string() {
            Some(s) => (s, Extra::default()),
            None => {
                let get = |k: &str| Reflect::get(&data, &k.into()).ok();
                (
                    get("msg").and_then(|v| v.as_string()).unwrap_or_default(),
                    Extra {
                        canvas: get("canvas").and_then(|c| c.dyn_into().ok()),
                        port: get("port").and_then(|p| p.dyn_into().ok()),
                        file: get("file").and_then(|f| f.dyn_into().ok()),
                    },
                )
            }
        };
        if let Some(m) = parse::<ToVisualizer>(&text) {
            handle(m, extra);
        }
    });
    scope().set_onmessage(Some(on_message.as_ref().unchecked_ref()));
    on_message.forget();
}

/// What comes along with a message.
#[derive(Default)]
struct Extra {
    canvas: Option<OffscreenCanvas>,
    port: Option<MessagePort>,
    file: Option<File>,
}

fn handle(m: ToVisualizer, extra: Extra) {
    let Some(vis) = with_state(|s| Rc::clone(&s.vis)) else {
        return;
    };
    match m {
        ToVisualizer::Attach { width, height } => {
            if let Some(port) = extra.port {
                listen_to_audio(port);
            }
            if let Some(canvas) = extra.canvas {
                wasm_bindgen_futures::spawn_local(async move {
                    vis.attach_canvas(canvas, width, height).await;
                    report();
                });
            }
        }
        ToVisualizer::Resize { width, height } => vis.resize(width, height),
        ToVisualizer::Visible { on } => {
            with_state(|s| s.visible = on);
            schedule();
        }
        ToVisualizer::Collections { sources } => {
            let Some(n) = with_state(|s| {
                s.loading += 1;
                s.loading
            }) else {
                return;
            };
            wasm_bindgen_futures::spawn_local(async move {
                let (opened, failed) = archives::open_all(&sources).await;
                if with_state(|s| s.loading) != Some(n) {
                    return;
                }
                vis.set_collections(Collections::new(&[], opened));
                post(&FromVisualizer::Presets {
                    ids: vis.presets(),
                    failed,
                });
            });
        }
        ToVisualizer::Settings { settings } => vis.set_settings(settings),
        ToVisualizer::Order { order } => vis.set_order(order),
        ToVisualizer::Next => vis.next(),
        ToVisualizer::Previous => vis.previous(),
        ToVisualizer::Show { id } => vis.show(&id),
        ToVisualizer::Hold { on } => {
            vis.hold(on);
            report();
        }
        ToVisualizer::Cover { url } => wasm_bindgen_futures::spawn_local(async move {
            let colours = match url {
                Some(u) => cover(&u).await.ok(),
                None => None,
            };
            post(&FromVisualizer::Cover { colours });
        }),
        ToVisualizer::Install {
            url,
            version,
            sha256,
            bytes,
        } => wasm_bindgen_futures::spawn_local(async move {
            tell(
                match archives::install(&url, version, &sha256, bytes, &tell).await {
                    Ok(presets) => Storing::Installed { version, presets },
                    Err((problem, detail)) => Storing::Failed { problem, detail },
                },
            );
        }),
        ToVisualizer::Import { name } => {
            let Some(file) = extra.file else { return };
            wasm_bindgen_futures::spawn_local(async move {
                tell(match archives::import(file, &tell).await {
                    Ok((stored, presets)) => Storing::Imported {
                        name,
                        stored,
                        presets,
                    },
                    Err((problem, detail)) => Storing::Failed { problem, detail },
                });
            });
        }
        ToVisualizer::Remove { name } => {
            wasm_bindgen_futures::spawn_local(async move { archives::remove(&name).await })
        }
    }
}

/// Take the audio the audio worker sends: `{t: "pcm", data, rate, latency}` (interleaved
/// stereo, and milliseconds until its end is heard) and `{t: "flush"}` when it was dropped.
fn listen_to_audio(port: MessagePort) {
    let on_audio = Closure::<dyn FnMut(MessageEvent)>::new(|e: MessageEvent| {
        let d = e.data();
        let get = |k: &str| Reflect::get(&d, &k.into()).ok();
        let kind = get("t").and_then(|t| t.as_string()).unwrap_or_default();
        with_state(|s| match kind.as_str() {
            "pcm" => {
                let Some(data) = get("data").and_then(|v| v.dyn_into::<Float32Array>().ok()) else {
                    return;
                };
                let num = |k: &str| get(k).and_then(|v| v.as_f64()).unwrap_or(0.0);
                let spec = OutputSpec {
                    sample_rate: num("rate") as u32,
                    channels: 2,
                };
                if spec.sample_rate == 0 {
                    return;
                }
                if s.spec != Some(spec) {
                    s.spec = Some(spec);
                    s.scope.set_format(spec);
                }
                s.vis.set_latency(num("latency").max(0.0) as u32);
                s.scope.feed(&data.to_vec());
            }
            "flush" => s.vis.flush(),
            _ => {}
        });
    });
    port.set_onmessage(Some(on_audio.as_ref().unchecked_ref()));
    port.start();
    with_state(|s| s._audio = Some((port, on_audio)));
}

/// Ask for the next frame while the page shows the canvas.
fn schedule() {
    let go = with_state(|s| {
        let go = s.visible && !s.scheduled;
        s.scheduled |= go;
        go
    });
    if go == Some(true) {
        FRAME.with(|f| {
            if let Some(cb) = f.borrow().as_ref() {
                let _ = scope().request_animation_frame(cb.as_ref().unchecked_ref());
            }
        });
    }
}

fn frame() {
    let vis = with_state(|s| {
        s.scheduled = false;
        s.visible.then(|| Rc::clone(&s.vis))
    })
    .flatten();
    if let Some(vis) = vis {
        vis.frame();
        report();
        schedule();
    }
}

/// Tell the page about a new preset, holding or error.
fn report() {
    let changed = with_state(|s| {
        let now = (s.vis.current_preset(), s.vis.held(), s.vis.error());
        (now != s.reported).then(|| {
            s.reported = now.clone();
            now
        })
    })
    .flatten();
    if let Some((current, held, error)) = changed {
        post(&FromVisualizer::State {
            current,
            held,
            error,
        });
    }
}

/// The two colours of the cover at `url`, from a small copy the browser decodes.
async fn cover(url: &str) -> Result<([u8; 3], [u8; 3]), String> {
    let resp = archives::get(url).await?;
    let blob: Blob = JsFuture::from(resp.blob().map_err(js_err)?)
        .await
        .map_err(js_err)?
        .unchecked_into();
    let bitmap: web_sys::ImageBitmap = JsFuture::from(
        scope()
            .create_image_bitmap_with_blob(&blob)
            .map_err(js_err)?,
    )
    .await
    .map_err(js_err)?
    .unchecked_into();
    let canvas = OffscreenCanvas::new(COVER_SIDE, COVER_SIDE).map_err(js_err)?;
    let ctx: web_sys::OffscreenCanvasRenderingContext2d = canvas
        .get_context("2d")
        .map_err(js_err)?
        .ok_or("no 2d context")?
        .unchecked_into();
    let side = f64::from(COVER_SIDE);
    ctx.draw_image_with_image_bitmap_and_dw_and_dh(&bitmap, 0.0, 0.0, side, side)
        .map_err(js_err)?;
    bitmap.close();
    let data = ctx
        .get_image_data(0.0, 0.0, side, side)
        .map_err(js_err)?
        .data();
    Ok(cover_colours(&data))
}
