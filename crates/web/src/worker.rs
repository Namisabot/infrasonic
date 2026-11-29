// SPDX-License-Identifier: GPL-3.0-only
//! The audio worker: runs the engine in pump mode, downloads songs and feeds the AudioWorklet
//! through a `MessagePort`. Reports from the worklet (about every 20 ms) drive the pump, so
//! playback keeps going in background tabs where timers are throttled. While the page shows the
//! visualizer, what goes to the worklet also goes to the visualizer worker, with how long until
//! it is heard.

use std::cell::RefCell;
use std::sync::Arc;

use infrasonic_engine::output::{OutputSpec, PullHandle, PullOutputFactory};
use infrasonic_engine::scope::{Scope, ScopeReader, ScopedOutputFactory};
use infrasonic_engine::source::MAX_STREAM_BYTES;
use infrasonic_engine::{Engine, EngineConfig, Event, PlayState, Pump};
use js_sys::{Array, Float32Array, Object, Reflect};
use wasm_bindgen::JsCast;
use wasm_bindgen::prelude::*;
use wasm_bindgen_futures::JsFuture;
use web_sys::{DedicatedWorkerGlobalScope, MessageEvent, MessagePort, Response};

use crate::protocol::{FromWorker, ToWorker, parse};
use crate::sources::Sources;

/// Audio the worklet should hold, in seconds: enough to bridge a busy main thread.
const AHEAD: f64 = 0.3;
/// Samples per message to the worklet (stereo frames × 2).
const BLOCK: usize = 2048 * 2;

struct State {
    engine: Engine,
    pump: Pump,
    out: PullHandle,
    sources: Arc<Sources>,
    worklet: MessagePort,
    rate: u32,
    /// Frames sent to the worklet and frames it reported as played, since the last flush.
    posted: u64,
    heard: u64,
    /// Flush generation; reports from before a flush are ignored.
    generation: u32,
    paused: bool,
    scheduled: bool,
    last_status: f64,
    buf: Vec<f32>,
    /// What the worklet gets, for the visualizer: its port, and a reader while it shows.
    scope: Arc<Scope>,
    vis_port: Option<MessagePort>,
    vis_reader: Option<ScopeReader>,
    /// Milliseconds from the worklet to the speakers.
    output_latency_ms: u32,
    vis_buf: Vec<f32>,
}

thread_local! {
    static STATE: RefCell<Option<State>> = const { RefCell::new(None) };
    static PENDING: RefCell<Vec<ToWorker>> = const { RefCell::new(Vec::new()) };
    /// The visualizer's port, if it came before the engine started.
    static VIS_PORT: RefCell<Option<MessagePort>> = const { RefCell::new(None) };
}

fn scope() -> DedicatedWorkerGlobalScope {
    js_sys::global().unchecked_into()
}

fn post(m: &FromWorker) {
    let _ = scope().post_message(&JsValue::from_str(&m.to_json()));
}

fn now_ms() -> f64 {
    js_sys::Date::now()
}

/// Entry point of the worker program.
pub fn start() {
    console_error_panic_hook::set_once();
    let on_message = Closure::<dyn FnMut(MessageEvent)>::new(|e: MessageEvent| {
        let data = e.data();
        // `{ msg: "<json>", port }` for Init, a JSON string otherwise.
        let (text, port) = if let Some(s) = data.as_string() {
            (s, None)
        } else {
            let msg = Reflect::get(&data, &"msg".into())
                .ok()
                .and_then(|v| v.as_string());
            let port = Reflect::get(&data, &"port".into())
                .ok()
                .and_then(|p| p.dyn_into::<MessagePort>().ok());
            (msg.unwrap_or_default(), port)
        };
        let Some(msg) = parse::<ToWorker>(&text) else {
            return;
        };
        match (msg, port) {
            (
                ToWorker::Init {
                    sample_rate,
                    volume,
                    replay_gain,
                },
                Some(port),
            ) => init(sample_rate, volume, replay_gain, port),
            (ToWorker::VisualizerPort, Some(port)) => {
                if with_state(|s| s.vis_port = Some(port.clone())).is_none() {
                    VIS_PORT.with(|p| *p.borrow_mut() = Some(port));
                }
            }
            (m, _) => handle(m),
        }
    });
    scope().set_onmessage(Some(on_message.as_ref().unchecked_ref()));
    on_message.forget();
}

fn init(
    rate: u32,
    volume: u8,
    replay_gain: infrasonic_engine::ReplayGainConfig,
    worklet: MessagePort,
) {
    let (factory, out) = PullOutputFactory::new(OutputSpec {
        sample_rate: rate,
        channels: 2,
    });
    let scope = Scope::new();
    let factory = ScopedOutputFactory::new(factory, Arc::clone(&scope));
    let sources = Arc::new(Sources::default());
    let config = EngineConfig {
        volume,
        replay_gain,
        ..EngineConfig::default()
    };
    let (engine, pump) = Engine::new_pump(config, sources.clone(), Box::new(factory));
    let on_report = Closure::<dyn FnMut(MessageEvent)>::new(|e: MessageEvent| {
        let d = e.data();
        let num = |k: &str| {
            Reflect::get(&d, &k.into())
                .ok()
                .and_then(|v| v.as_f64())
                .unwrap_or(0.0)
        };
        with_state(|s| {
            if num("gen") as u32 == s.generation {
                s.heard = num("heard") as u64;
                if num("starved") > 0.0 {
                    s.out.note_underrun();
                }
            }
        });
        tick();
    });
    worklet.set_onmessage(Some(on_report.as_ref().unchecked_ref()));
    on_report.forget();
    worklet.start();
    STATE.with(|st| {
        *st.borrow_mut() = Some(State {
            engine,
            pump,
            out,
            sources,
            worklet,
            rate,
            posted: 0,
            heard: 0,
            generation: 0,
            paused: false,
            scheduled: false,
            last_status: 0.0,
            buf: vec![0.0; BLOCK],
            scope,
            vis_port: VIS_PORT.with(|p| p.borrow_mut().take()),
            vis_reader: None,
            output_latency_ms: 0,
            vis_buf: Vec::new(),
        })
    });
    for m in PENDING.with(|p| std::mem::take(&mut *p.borrow_mut())) {
        handle(m);
    }
    tick();
}

fn with_state<R>(f: impl FnOnce(&mut State) -> R) -> Option<R> {
    STATE.with(|st| st.borrow_mut().as_mut().map(f))
}

fn handle(m: ToWorker) {
    let handled = with_state(|s| match m.clone() {
        ToWorker::Init { .. } | ToWorker::VisualizerPort => {}
        ToWorker::Urls { urls } => s.sources.set_urls(urls),
        ToWorker::Command { cmd } => s.engine.send(cmd),
        ToWorker::Visualize {
            on,
            output_latency_ms,
        } => {
            s.output_latency_ms = output_latency_ms;
            if !on {
                s.vis_reader = None;
            } else if s.vis_reader.is_none() {
                // A second of stereo: more than a tick ever takes.
                s.vis_reader = Some(s.scope.open(s.rate as usize * 2));
            }
        }
    });
    if handled.is_none() {
        PENDING.with(|p| p.borrow_mut().push(m));
        return;
    }
    tick();
}

/// One pump turn, feeding the worklet and reporting to the page. Schedules itself while
/// there is work.
fn tick() {
    let again = with_state(|s| {
        s.scheduled = false;
        s.pump.turn();
        feed(s);
        start_downloads(s);
        report(s);
        s.pump.busy() || s.pump.waiting() > 0
    });
    if again == Some(true) {
        schedule(1);
    }
}

fn schedule(ms: i32) {
    let already = with_state(|s| std::mem::replace(&mut s.scheduled, true));
    if already != Some(false) {
        return;
    }
    let cb = Closure::once_into_js(tick);
    let _ = scope().set_timeout_with_callback_and_timeout_and_arguments_0(cb.unchecked_ref(), ms);
}

fn send_worklet(s: &State, msg: &JsValue, transfer: Option<&JsValue>) {
    let r = match transfer {
        Some(t) => s
            .worklet
            .post_message_with_transferable(msg, &Array::of1(t)),
        None => s.worklet.post_message(msg),
    };
    if let Err(e) = r {
        web_sys::console::warn_1(&e);
    }
}

fn obj(pairs: &[(&str, JsValue)]) -> JsValue {
    let o = Object::new();
    for (k, v) in pairs {
        let _ = Reflect::set(&o, &(*k).into(), v);
    }
    o.into()
}

fn feed(s: &mut State) {
    if s.out.take_flushed() {
        s.generation = s.generation.wrapping_add(1);
        s.posted = 0;
        s.heard = 0;
        send_worklet(
            s,
            &obj(&[("t", "flush".into()), ("gen", s.generation.into())]),
            None,
        );
        if let (Some(port), Some(_)) = (&s.vis_port, &s.vis_reader) {
            let _ = port.post_message(&obj(&[("t", "flush".into())]));
        }
    }
    let paused = s.out.is_paused();
    if paused != s.paused {
        s.paused = paused;
        send_worklet(
            s,
            &obj(&[("t", "pause".into()), ("v", paused.into())]),
            None,
        );
        // The worklet holds what it queued until playback goes on; the picture should not
        // play it out meanwhile.
        if let (true, Some(port), Some(_)) = (paused, &s.vis_port, &s.vis_reader) {
            let _ = port.post_message(&obj(&[("t", "flush".into())]));
        }
    }
    let target = (AHEAD * f64::from(s.rate)) as u64;
    while s.posted.saturating_sub(s.heard) < target {
        let n = s.out.pull(&mut s.buf);
        if n == 0 {
            break;
        }
        let block = Float32Array::from(&s.buf[..n * 2]);
        let buffer = block.buffer();
        send_worklet(
            s,
            &obj(&[("t", "pcm".into()), ("data", block.into())]),
            Some(&buffer.into()),
        );
        s.posted += n as u64;
    }
    s.out.set_queued(s.posted.saturating_sub(s.heard));
    feed_visualizer(s);
}

/// Send what the worklet got since the last time to the visualizer worker, with the
/// milliseconds until its end is heard.
fn feed_visualizer(s: &mut State) {
    let (Some(port), Some(reader)) = (&s.vis_port, &mut s.vis_reader) else {
        return;
    };
    s.vis_buf.clear();
    if reader.read(&mut s.vis_buf) == 0 {
        return;
    }
    let queued = s.posted.saturating_sub(s.heard) as f64;
    let latency = queued * 1000.0 / f64::from(s.rate.max(1)) + f64::from(s.output_latency_ms);
    let block = Float32Array::from(&s.vis_buf[..]);
    let buffer = block.buffer();
    let msg = obj(&[
        ("t", "pcm".into()),
        ("data", block.into()),
        ("rate", s.rate.into()),
        ("latency", latency.into()),
    ]);
    if let Err(e) = port.post_message_with_transferable(&msg, &Array::of1(&buffer)) {
        web_sys::console::warn_1(&e);
    }
}

fn start_downloads(s: &mut State) {
    // Fetch the two songs after the playing one early, so that the transition is gapless,
    // but one at a time: the next download starts when the song before it is in memory, so
    // the playing song gets the whole connection (several players may share it).
    let snap = s.engine.snapshot();
    if let Some(i) = snap.current_index {
        let mut before = snap.queue.get(i).map(|e| e.track.id.as_str());
        for e in snap.queue.iter().skip(i + 1).take(2) {
            if !before.is_some_and(|id| s.sources.is_loaded(id)) {
                break;
            }
            s.sources.want(&e.track.id);
            before = Some(&e.track.id);
        }
    }
    for (id, url) in s.sources.take_requests() {
        let sources = s.sources.clone();
        wasm_bindgen_futures::spawn_local(async move {
            let result = download_retrying(&url).await;
            if let Err(e) = &result {
                post(&FromWorker::Error {
                    text: format!("download failed: {e}"),
                });
            }
            sources.finished(&id, result);
            tick();
        });
    }
}

/// How long a download keeps trying after network errors (mobile connections drop and come
/// back), in milliseconds, and the longest wait between two tries.
const GIVE_UP_AFTER_MS: f64 = 90_000.0;
const MAX_RETRY_MS: i32 = 8_000;

/// Why a download did not deliver audio.
enum Failure {
    /// The network or the server for a moment: worth trying again.
    Again(String),
    /// The server refused or sent an error document.
    Final(String),
}

async fn download_retrying(url: &str) -> Result<Vec<u8>, String> {
    let start = js_sys::Date::now();
    let mut delay = 500;
    loop {
        match download(url).await {
            Ok(bytes) => return Ok(bytes),
            Err(Failure::Final(e)) => return Err(e),
            Err(Failure::Again(e)) if js_sys::Date::now() - start > GIVE_UP_AFTER_MS => {
                return Err(e);
            }
            Err(Failure::Again(_)) => {
                sleep(delay).await;
                delay = (delay * 2).min(MAX_RETRY_MS);
            }
        }
    }
}

async fn sleep(ms: i32) {
    let promise = js_sys::Promise::new(&mut |resolve, _| {
        let _ = scope().set_timeout_with_callback_and_timeout_and_arguments_0(&resolve, ms);
    });
    let _ = JsFuture::from(promise).await;
}

async fn download(url: &str) -> Result<Vec<u8>, Failure> {
    let js = |e: JsValue| Failure::Again(crate::js::err(e));
    let resp: Response = JsFuture::from(scope().fetch_with_str(url))
        .await
        .map_err(js)?
        .dyn_into()
        .map_err(js)?;
    if !resp.ok() {
        let status = resp.status();
        let msg = format!("HTTP {status}");
        return Err(if status >= 500 || status == 408 || status == 429 {
            Failure::Again(msg)
        } else {
            Failure::Final(msg)
        });
    }
    // Read in pieces up to the limit: a stream without end must not fill the memory.
    let limit = MAX_STREAM_BYTES as usize;
    let announced = resp
        .headers()
        .get("content-length")
        .ok()
        .flatten()
        .and_then(|l| l.parse::<usize>().ok());
    let too_large = || Failure::Final(format!("the song is larger than {} MB", limit >> 20));
    if announced.is_some_and(|n| n > limit) {
        return Err(too_large());
    }
    let mut bytes = Vec::with_capacity(announced.unwrap_or(0));
    crate::js::read_body(&resp, Failure::Again, |part| {
        let at = bytes.len();
        let n = part.length() as usize;
        if at + n > limit {
            return Err(too_large());
        }
        bytes.resize(at + n, 0);
        part.copy_to(&mut bytes[at..]);
        Ok(())
    })
    .await?;
    // Subsonic errors come back as a small JSON or XML body with status 200.
    if bytes.len() < 2048 && (bytes.starts_with(b"{") || bytes.starts_with(b"<?xml")) {
        return Err(Failure::Final(String::from_utf8_lossy(&bytes).into_owned()));
    }
    Ok(bytes)
}

fn report(s: &mut State) {
    let mut queue_changed = false;
    let mut important = false;
    for event in s.engine.events().try_iter() {
        match &event {
            Event::QueueChanged => queue_changed = true,
            Event::Position { .. } => {}
            _ => important = true,
        }
        if !matches!(event, Event::QueueChanged) {
            post(&FromWorker::Event { event });
        }
    }
    let snap = s.engine.snapshot();
    if queue_changed {
        post(&FromWorker::Queue {
            entries: snap.queue.to_vec(),
        });
    }
    let t = now_ms();
    let playing = matches!(snap.state, PlayState::Playing | PlayState::Buffering);
    if important || queue_changed || (playing && t - s.last_status > 250.0) {
        s.last_status = t;
        let (cached, loading) = s.sources.counts();
        let mut snapshot = snap;
        snapshot.queue = Arc::default();
        post(&FromWorker::Status {
            snapshot,
            cached,
            loading,
        });
    }
}
