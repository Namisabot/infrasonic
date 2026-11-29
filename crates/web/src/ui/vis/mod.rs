// SPDX-License-Identifier: GPL-3.0-only
//! The visualizer on the page: its worker (loaded the first time the visualizer shows), the one
//! canvas it renders into, which moves to wherever the page shows the visualizer (the cover of
//! the player bar, its own page, full screen), what it plays, and what it reports back.
//!
//! The worker renders only while the canvas is on the page and the tab is visible; only then
//! does the audio worker send it the audio.
//!
//! The parts of the page that show it are in the modules below: the picture in the player bar
//! and on its own page, the preset sheet, the preset browser and the user's lists, and the
//! visualizer's settings with its collections.

use infrasonic_visualizer::bundle::BundleIndex;
use infrasonic_visualizer::library::PresetLibrary;
use infrasonic_visualizer::{OSCILLOSCOPE, WATERFALL, preset_name};
use js_sys::{Array, Object, Reflect};
use leptos::prelude::*;
use wasm_bindgen::JsCast;
use wasm_bindgen::prelude::*;
use web_sys::{
    Element, HtmlCanvasElement, MessageChannel, MessageEvent, ResizeObserver, Worker,
    WorkerOptions, WorkerType,
};

mod browser;
mod collections;
mod lists;
mod page;
mod settings;
mod sheet;

pub use browser::browser;
pub use page::{bar_button, bar_cover, key, page};
pub use settings::settings;

use super::App;
use super::widgets::cover_url;
use crate::i18n::t;
use crate::protocol::{FromVisualizer, Source, Storing, ToVisualizer, parse};
use crate::store::{self, OwnArchive, VisPrefs, bundle_file};

/// Longest side of the picture in pixels without HD; the browser enlarges it for free.
const MAX_SIDE: f64 = 1280.0;
/// The starter presets on the player's own site (`scripts/web.sh` packs them).
pub const STARTER: &str = "visualizer/starter.zip";

/// The visualizer's state on the page; cheap to copy.
#[derive(Debug, Clone, Copy)]
pub struct Vis {
    pub prefs: RwSignal<VisPrefs>,
    pub library: RwSignal<PresetLibrary>,
    /// What the worker reports: the preset on screen, whether it is held, why it cannot run.
    pub current: RwSignal<Option<String>>,
    pub held: RwSignal<bool>,
    /// Why the visualizer cannot run, in the user's language (the details go to the console).
    pub error: RwSignal<Option<String>>,
    /// Every preset id (the collections' sorted, then the scenes); empty until they are read.
    pub ids: RwSignal<Vec<String>>,
    /// Collections that could not be read.
    pub failed: RwSignal<Vec<String>>,
    /// The playing song's cover colours, for the cover scheme.
    pub cover: RwSignal<Option<([u8; 3], [u8; 3])>>,
    /// The visualizer fills the screen.
    pub full: RwSignal<bool>,
    /// The preset sheet is open.
    pub sheet: RwSignal<bool>,
    /// A note over the picture, and whether it offers to undo skipping this preset.
    pub note: RwSignal<Option<(String, Option<String>)>>,
    /// A double click's star: whether the preset became a favourite, and a count for the flash.
    pub flash: RwSignal<(bool, u32)>,
    /// The canvas shows on the page right now.
    pub shown: RwSignal<bool>,
    /// How the last download or import into the browser's storage went.
    pub storing: RwSignal<Option<Storing>>,
    /// The page's status line, for a change that could not be kept.
    toast: RwSignal<Option<(String, bool)>>,
    inner: StoredValue<Option<Inner>, LocalStorage>,
    wake: StoredValue<Option<JsValue>, LocalStorage>,
}

struct Inner {
    worker: Worker,
    canvas: HtmlCanvasElement,
    observer: ResizeObserver,
    size: (u32, u32),
    _on_message: Closure<dyn FnMut(MessageEvent)>,
    _on_resize: Closure<dyn FnMut()>,
}

/// Whether the browser can run the visualizer: WebGPU in a worker on a canvas handed to it.
pub fn supported() -> bool {
    let Some(w) = web_sys::window() else {
        return false;
    };
    let has = |o: &JsValue, k: &str| Reflect::get(o, &k.into()).is_ok_and(|v| !v.is_undefined());
    let canvas = Reflect::get(&w, &"HTMLCanvasElement".into())
        .and_then(|c| Reflect::get(&c, &"prototype".into()))
        .unwrap_or(JsValue::UNDEFINED);
    w.is_secure_context()
        && has(&w.navigator(), "gpu")
        && has(&w, "OffscreenCanvas")
        && has(&canvas, "transferControlToOffscreen")
}

/// What the preset on screen is called: the scenes by their names, presets by their file names.
pub fn preset_label(id: Option<&str>) -> String {
    match id {
        None => t("vis.title"),
        Some(OSCILLOSCOPE) => t("vis.oscilloscope"),
        Some(WATERFALL) => t("vis.waterfall"),
        Some(id) => preset_name(id).to_owned(),
    }
}

fn document() -> Option<web_sys::Document> {
    web_sys::window()?.document()
}

impl Vis {
    /// The visualizer's state, telling the status line `toast` when a change cannot be kept.
    pub fn new(toast: RwSignal<Option<(String, bool)>>) -> Self {
        Self {
            prefs: RwSignal::new(VisPrefs::load()),
            library: RwSignal::new(store::load_library()),
            current: RwSignal::new(None),
            held: RwSignal::new(false),
            error: RwSignal::new(None),
            ids: RwSignal::new(Vec::new()),
            failed: RwSignal::new(Vec::new()),
            cover: RwSignal::new(None),
            full: RwSignal::new(false),
            sheet: RwSignal::new(false),
            note: RwSignal::new(None),
            flash: RwSignal::new((false, 0)),
            shown: RwSignal::new(false),
            storing: RwSignal::new(None),
            toast,
            inner: StoredValue::new_local(None),
            wake: StoredValue::new_local(None),
        }
    }

    /// Keep the worker up to date with the settings, the order, the collections and the cover;
    /// called once by the page.
    pub fn follow(self, app: App) {
        Effect::new(move |_| {
            let settings = self.prefs.with(|p| p.settings(self.cover.get()));
            self.send(&ToVisualizer::Settings { settings });
        });
        Effect::new(move |_| {
            let scenes = self.prefs.with(|p| p.scenes_in_all);
            let order = self
                .ids
                .with(|ids| self.library.with(|l| l.order(ids, scenes)));
            self.send(&ToVisualizer::Order { order });
        });
        Effect::new(move |_| {
            let sources = self.prefs.with(sources);
            self.send(&ToVisualizer::Collections { sources });
        });
        // The cover's colours, if a scheme takes them.
        Effect::new(move |_| {
            let art = app
                .player
                .snapshot
                .with(|s| s.current.as_ref().and_then(|c| c.track.cover_art.clone()));
            if self.prefs.with(VisPrefs::uses_cover) && self.shown.get() {
                let url = cover_url(art.as_deref(), 64);
                self.send(&ToVisualizer::Cover { url });
            }
        });
        // A new preset with a new song.
        Effect::new(move |prev: Option<Option<u64>>| {
            let uid = app
                .player
                .snapshot
                .with(|s| s.current.as_ref().map(|c| c.uid));
            if prev.is_some_and(|p| p != uid)
                && uid.is_some()
                && self.prefs.with_untracked(|p| p.new_on_song)
                && self.shown.get_untracked()
            {
                self.next();
            }
            uid
        });
        // Leaving full screen with the browser's own means (Esc).
        let on_full = Closure::<dyn FnMut()>::new(move || {
            let full = document().and_then(|d| d.fullscreen_element()).is_some();
            self.full.set(full);
        });
        if let Some(d) = document() {
            let _ = d.add_event_listener_with_callback(
                "fullscreenchange",
                on_full.as_ref().unchecked_ref(),
            );
            let on_visibility = Closure::<dyn FnMut()>::new(move || self.update_shown(app));
            let _ = d.add_event_listener_with_callback(
                "visibilitychange",
                on_visibility.as_ref().unchecked_ref(),
            );
            on_visibility.forget();
        }
        on_full.forget();
    }

    fn send(&self, m: &ToVisualizer) {
        self.inner.with_value(|i| {
            if let Some(i) = i {
                let _ = i.worker.post_message(&JsValue::from_str(&m.to_json()));
            }
        });
    }

    /// Show the canvas in `host`, starting the worker the first time.
    pub fn mount(&self, app: App, host: &Element) {
        self.start(app);
        self.inner.with_value(|i| {
            if let Some(i) = i {
                let _ = host.append_child(&i.canvas);
            }
        });
        self.update_shown(app);
    }

    /// `host` goes away: take the canvas off the page if it is there.
    pub fn unmount(&self, app: App, host: &Element) {
        self.inner.with_value(|i| {
            if let Some(i) = i
                && i.canvas.parent_element().as_ref() == Some(host)
            {
                i.canvas.remove();
            }
        });
        self.update_shown(app);
    }

    /// Tell the worker, the audio worker and the wake lock whether the picture shows.
    fn update_shown(&self, app: App) {
        let on_page = self
            .inner
            .with_value(|i| i.as_ref().is_some_and(|i| i.canvas.is_connected()));
        let visible =
            document().is_some_and(|d| d.visibility_state() == web_sys::VisibilityState::Visible);
        let shown = on_page && visible;
        if shown == self.shown.get_untracked() {
            return;
        }
        self.shown.set(shown);
        self.send(&ToVisualizer::Visible { on: shown });
        app.player.visualize(shown);
        self.keep_screen_on(shown && self.prefs.with_untracked(|p| p.keep_on));
        if shown {
            self.resized();
        }
    }

    fn start(&self, app: App) {
        if self.inner.with_value(|i| i.is_some()) {
            return;
        }
        let Some(doc) = document() else { return };
        let opts = WorkerOptions::new();
        opts.set_type(WorkerType::Module);
        let (Ok(worker), Ok(canvas)) = (
            Worker::new_with_options("visualizer.js", &opts),
            doc.create_element("canvas"),
        ) else {
            self.error.set(Some(t("vis.no_worker")));
            return;
        };
        let canvas: HtmlCanvasElement = canvas.unchecked_into();
        canvas.set_class_name("vis-canvas");
        let me = *self;
        let on_message = Closure::<dyn FnMut(MessageEvent)>::new(move |e: MessageEvent| {
            if let Some(m) = e
                .data()
                .as_string()
                .and_then(|t| parse::<FromVisualizer>(&t))
            {
                me.on_worker(m);
            }
        });
        worker.set_onmessage(Some(on_message.as_ref().unchecked_ref()));
        // A panic ends the worker's program: it says so here.
        let on_error = Closure::<dyn FnMut()>::new(move || {
            me.error.set(Some(t("vis.crashed")));
            me.current.set(None);
        });
        worker.set_onerror(Some(on_error.as_ref().unchecked_ref()));
        on_error.forget();
        let on_resize = Closure::<dyn FnMut()>::new(move || me.resized());
        let Ok(observer) = ResizeObserver::new(on_resize.as_ref().unchecked_ref()) else {
            return;
        };
        observer.observe(&canvas);
        let (Ok(offscreen), Ok(channel)) = (
            canvas.transfer_control_to_offscreen(),
            MessageChannel::new(),
        ) else {
            self.error.set(Some(t("vis.no_worker")));
            return;
        };
        app.player.connect_visualizer(channel.port1());
        let msg = Object::new();
        let attach = ToVisualizer::Attach {
            width: 300,
            height: 150,
        };
        let _ = Reflect::set(&msg, &"msg".into(), &attach.to_json().into());
        let _ = Reflect::set(&msg, &"canvas".into(), &offscreen);
        let _ = Reflect::set(&msg, &"port".into(), &channel.port2());
        let _ = worker.post_message_with_transfer(&msg, &Array::of2(&offscreen, &channel.port2()));
        self.inner.set_value(Some(Inner {
            worker,
            canvas,
            observer,
            size: (300, 150),
            _on_message: on_message,
            _on_resize: on_resize,
        }));
        // Everything the effects sent before there was a worker.
        let settings = self
            .prefs
            .with_untracked(|p| p.settings(self.cover.get_untracked()));
        self.send(&ToVisualizer::Settings { settings });
        self.send(&ToVisualizer::Collections {
            sources: self.prefs.with_untracked(sources),
        });
        let scenes = self.prefs.with_untracked(|p| p.scenes_in_all);
        let order = self
            .ids
            .with_untracked(|ids| self.library.with_untracked(|l| l.order(ids, scenes)));
        self.send(&ToVisualizer::Order { order });
    }

    fn on_worker(&self, m: FromVisualizer) {
        match m {
            FromVisualizer::State {
                current,
                held,
                error,
            } => {
                if let Some(e) = &error {
                    web_sys::console::warn_1(&format!("visualizer: {e}").into());
                }
                self.current.set(current);
                self.held.set(held);
                self.error.set(error.map(|_| t("vis.unavailable")));
            }
            FromVisualizer::Presets { ids, failed } => {
                self.ids.set(ids);
                self.failed.set(failed);
            }
            FromVisualizer::Cover { colours } => self.cover.set(colours),
            FromVisualizer::Storing { step } => {
                match &step {
                    Storing::Installed { version, .. } => {
                        let old = self.prefs.with_untracked(|p| p.bundle);
                        self.set(|p| p.bundle = *version);
                        if old > 0 && old != *version {
                            self.send(&ToVisualizer::Remove {
                                name: bundle_file(old),
                            });
                        }
                    }
                    Storing::Imported {
                        name,
                        stored,
                        presets,
                    } => self.set(|p| {
                        p.own.push(OwnArchive {
                            name: name.clone(),
                            stored: stored.clone(),
                            presets: *presets,
                        })
                    }),
                    Storing::Failed { detail, .. } => {
                        web_sys::console::warn_1(&format!("presets not stored: {detail}").into());
                    }
                    Storing::Loading { .. } | Storing::Checking => {}
                }
                self.storing.set(Some(step));
            }
        }
    }

    /// Download the full collection the site offers into the browser's storage.
    pub fn install(&self, app: App, index: &BundleIndex) {
        self.start(app);
        persist();
        self.storing.set(Some(Storing::Loading {
            done: 0,
            of: index.bytes,
        }));
        self.send(&ToVisualizer::Install {
            url: format!("visualizer/{}", index.archive),
            version: index.version,
            sha256: index.sha256.clone(),
            bytes: index.bytes,
        });
    }

    /// Keep the ZIP archive `file` the user picked, if it holds presets.
    pub fn import(&self, app: App, file: web_sys::File) {
        self.start(app);
        persist();
        self.storing.set(Some(Storing::Checking));
        let m = ToVisualizer::Import { name: file.name() };
        let msg = Object::new();
        let _ = Reflect::set(&msg, &"msg".into(), &m.to_json().into());
        let _ = Reflect::set(&msg, &"file".into(), &file);
        self.inner.with_value(|i| {
            if let Some(i) = i {
                let _ = i.worker.post_message(&msg);
            }
        });
    }

    /// Delete the full collection, or one of the user's archives (by its stored name).
    pub fn remove(&self, app: App, stored: Option<&str>) {
        self.start(app);
        let name = match stored {
            Some(s) => {
                self.set(|p| p.own.retain(|o| o.stored != s));
                s.to_owned()
            }
            None => {
                let v = self.prefs.with_untracked(|p| p.bundle);
                self.set(|p| p.bundle = 0);
                bundle_file(v)
            }
        };
        self.send(&ToVisualizer::Remove { name });
    }

    /// The canvas changed its size on the page: render at that size (at most [`MAX_SIDE`]
    /// pixels unless HD).
    fn resized(&self) {
        let hd = self.prefs.with_untracked(|p| p.hd);
        let size = self.inner.with_value(|i| {
            let i = i.as_ref()?;
            let (w, h) = (
                f64::from(i.canvas.client_width()),
                f64::from(i.canvas.client_height()),
            );
            if w < 1.0 || h < 1.0 {
                return None;
            }
            let dpr = web_sys::window().map_or(1.0, |w| w.device_pixel_ratio());
            let scale = if hd {
                dpr
            } else {
                dpr.min(MAX_SIDE / w.max(h))
            };
            let size = (
                (w * scale).round().max(1.0) as u32,
                (h * scale).round().max(1.0) as u32,
            );
            (size != i.size).then_some(size)
        });
        if let Some((width, height)) = size {
            self.inner.update_value(|i| {
                if let Some(i) = i {
                    i.size = (width, height);
                }
            });
            self.send(&ToVisualizer::Resize { width, height });
        }
    }

    /// Render at a new resolution after the HD setting changed.
    pub fn refit(&self) {
        self.inner.update_value(|i| {
            if let Some(i) = i {
                i.size = (0, 0);
            }
        });
        self.resized();
    }

    fn keep_screen_on(&self, on: bool) {
        if let Some(sentinel) = self.wake.with_value(Clone::clone) {
            if let Ok(release) = Reflect::get(&sentinel, &"release".into())
                .and_then(|f| f.dyn_into::<js_sys::Function>())
            {
                let _ = release.call0(&sentinel);
            }
            self.wake.set_value(None);
        }
        if !on {
            return;
        }
        // The Screen Wake Lock API, through reflection: web-sys has it only as unstable.
        let Some(nav) = web_sys::window().map(|w| w.navigator()) else {
            return;
        };
        let Ok(lock) = Reflect::get(&nav, &"wakeLock".into()) else {
            return;
        };
        let Ok(request) =
            Reflect::get(&lock, &"request".into()).and_then(|f| f.dyn_into::<js_sys::Function>())
        else {
            return;
        };
        let Ok(promise) = request
            .call1(&lock, &"screen".into())
            .and_then(|p| p.dyn_into::<js_sys::Promise>())
        else {
            return;
        };
        let me = *self;
        wasm_bindgen_futures::spawn_local(async move {
            if let Ok(sentinel) = wasm_bindgen_futures::JsFuture::from(promise).await {
                me.wake.set_value(Some(sentinel));
            }
        });
    }

    pub fn next(&self) {
        self.send(&ToVisualizer::Next);
    }

    pub fn previous(&self) {
        self.send(&ToVisualizer::Previous);
    }

    pub fn show(&self, id: &str) {
        self.send(&ToVisualizer::Show { id: id.to_owned() });
    }

    pub fn hold(&self, on: bool) {
        self.send(&ToVisualizer::Hold { on });
    }

    /// Change the library and keep it.
    pub fn edit(&self, change: impl FnOnce(&mut PresetLibrary)) {
        let kept = self.library.try_update(|l| {
            change(l);
            store::save_library(l)
        });
        self.kept(kept);
    }

    /// Change the settings and keep them.
    pub fn set(&self, change: impl FnOnce(&mut VisPrefs)) {
        let kept = self.prefs.try_update(|p| {
            change(p);
            p.save()
        });
        self.kept(kept);
    }

    /// Say so if a change could not be kept: it is lost with the next reload.
    fn kept(&self, kept: Option<bool>) {
        if kept == Some(false) {
            self.toast.set(Some((t("vis.not_saved"), true)));
        }
    }

    /// Make `id` a favourite, or no longer.
    pub fn toggle_favorite(&self, id: &str) -> bool {
        let on = !self.library.with_untracked(|l| l.favorites.contains(id));
        self.edit(|l| l.favorite(id, on));
        on
    }

    /// Skip `id` from now on, with a note that offers to undo it.
    pub fn skip(&self, id: &str) {
        self.edit(|l| l.skip(id, true));
        self.note.set(Some((t("vis.skipped"), Some(id.to_owned()))));
    }

    /// The preset on screen, made a favourite or no longer by a double click, with a flash.
    pub fn favorite_shown(&self) {
        if let Some(id) = self.current.get_untracked() {
            let on = self.toggle_favorite(&id);
            self.flash.update(|f| *f = (on, f.1.wrapping_add(1)));
        }
    }

    /// Fill the screen with `el` (the visualizer page), or leave full screen.
    pub fn set_full(&self, el: Option<&Element>, on: bool) {
        let Some(d) = document() else { return };
        if on {
            if let Some(el) = el {
                let _ = el.request_fullscreen();
            }
        } else if d.fullscreen_element().is_some() {
            d.exit_fullscreen();
        }
    }
}

/// Ask the browser to keep the storage even when space runs short.
fn persist() {
    if let Some(storage) = web_sys::window().map(|w| w.navigator().storage()) {
        let _ = storage.persist();
    }
}

/// The archives of the presets: the starters, the full collection and the user's own.
fn sources(p: &VisPrefs) -> Vec<Source> {
    let mut v = vec![Source::Url {
        url: STARTER.into(),
    }];
    if p.bundle > 0 {
        v.push(Source::Stored {
            name: crate::store::bundle_file(p.bundle),
        });
    }
    v.extend(p.own.iter().map(|o| Source::Stored {
        name: o.stored.clone(),
    }));
    v
}

impl Drop for Inner {
    fn drop(&mut self) {
        self.observer.disconnect();
        self.worker.terminate();
    }
}
