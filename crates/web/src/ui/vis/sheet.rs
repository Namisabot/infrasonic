// SPDX-License-Identifier: GPL-3.0-only
//! The preset sheet over the visualizer's page: the preset on screen, the list that plays, and the
//! settings of the scene that shows.

use std::collections::BTreeSet;

use infrasonic_visualizer::library::{
    ALL, BUILTIN, CATEGORY, FAVORITES, LIST, PresetLibrary, preset_category, top_category,
};
use infrasonic_visualizer::{Afterglow, OSCILLOSCOPE, ScopeView, WATERFALL};
use leptos::prelude::*;

use super::browser::PAGE_ROWS;
use super::lists::AddToList;
use super::preset_label;
use super::settings::{choice, schemes, toggle};
use crate::i18n::t;
use crate::ui::icons::{Icon, icon};
use crate::ui::{Route, app};

/// The lists the visualizer can play from: all, favourites, the scenes, the collection's
/// categories and the user's own lists, as (key, name).
fn playable_lists(ids: &[String], library: &PresetLibrary) -> Vec<(String, String)> {
    let categories: BTreeSet<&str> = ids.iter().filter_map(|id| top_category(id)).collect();
    [
        (ALL, "vis.all"),
        (FAVORITES, "vis.favorites"),
        (BUILTIN, "vis.builtin"),
    ]
    .iter()
    .map(|(k, n)| ((*k).to_owned(), t(n)))
    .chain(
        categories
            .into_iter()
            .map(|c| (format!("{CATEGORY}{c}"), c.to_owned())),
    )
    .chain(
        library
            .lists
            .iter()
            .map(|l| (format!("{LIST}{}", l.id), l.name.clone())),
    )
    .collect()
}

/// The preset sheet: the preset on screen (hold, favourite, skip, add to a list), the list that
/// plays, and the scene's settings when a scene shows.
#[component]
pub fn PresetSheet() -> impl IntoView {
    let app = app();
    let vis = app.vis;
    let current = move || vis.current.get();
    let shown_ids = Signal::derive(move || current().into_iter().collect::<Vec<_>>());
    let lists = move || {
        vis.ids
            .with(|ids| vis.library.with(|l| playable_lists(ids, l)))
    };
    let playing = move || vis.library.with(|l| l.playing.clone());
    view! {
        <div class="modal" on:click=move |_| vis.sheet.set(false)>
            <div class="dialog sheet" on:click=|ev| ev.stop_propagation()>
                <h2>{move || preset_label(current().as_deref())}</h2>
                <p class="muted">{move || current().map(|id| preset_category(&id).unwrap_or_else(|| t("vis.builtin"))).unwrap_or_default()}</p>
                <div class="row chips">
                    <button class="chip" class:on=move || vis.held.get() on:click=move |_| vis.hold(!vis.held.get_untracked())>
                        {icon(Icon::Lock)} {t("vis.hold_chip")}
                    </button>
                    <button
                        class="chip"
                        class:on=move || current().is_some_and(|id| vis.library.with(|l| l.favorites.contains(&id)))
                        on:click=move |_| if let Some(id) = current() { vis.toggle_favorite(&id); }
                    >
                        {icon(Icon::Star)} {t("vis.favorite")}
                    </button>
                    <button class="chip" on:click=move |_| if let Some(id) = current() { vis.skip(&id); }>
                        {icon(Icon::Ban)} {t("vis.skip")}
                    </button>
                    <AddToList ids=shown_ids/>
                </div>
                <h3>{t("vis.plays_from")}</h3>
                <div class="row">
                    <select on:change=move |ev| {
                        let key = event_target_value(&ev);
                        vis.edit(|l| l.play(&key));
                    }>
                        {move || {
                            let now = playing();
                            lists().into_iter().map(|(k, n)| {
                                let sel = k == now;
                                view! { <option value=k selected=sel>{n}</option> }
                            }).collect_view()
                        }}
                    </select>
                    <label class="check">
                        <input type="checkbox"
                            prop:checked=move || vis.library.with(|l| l.shuffled(&l.playing))
                            on:change=move |ev| {
                                let on = event_target_checked(&ev);
                                vis.edit(|l| { let k = l.playing.clone(); l.shuffle(&k, on); });
                            }/>
                        {t("vis.shuffled")}
                    </label>
                </div>
                {move || match current().as_deref() {
                    Some(OSCILLOSCOPE) => scope_settings().into_any(),
                    Some(WATERFALL) => waterfall_settings().into_any(),
                    _ => ().into_any(),
                }}
                <ul class="vis-list">
                    {move || {
                        let scenes = vis.prefs.with(|p| p.scenes_in_all);
                        let key = playing();
                        let list = vis.ids.with(|ids| vis.library.with(|l| l.playable(&key, ids, scenes)));
                        list.into_iter().take(PAGE_ROWS).map(|id| {
                            let on = current().as_deref() == Some(id.as_str());
                            let show = id.clone();
                            view! {
                                <li class="vis-row" class:picked=on>
                                    <button class="link name" on:click=move |_| vis.show(&show)>{preset_label(Some(&id))}</button>
                                    <span class="muted sub">{preset_category(&id).unwrap_or_else(|| t("vis.builtin"))}</span>
                                </li>
                            }
                        }).collect_view()
                    }}
                </ul>
                <div class="row">
                    <button class="secondary" on:click=move |_| { vis.sheet.set(false); app.go(Route::Presets); }>
                        {t("vis.manage")}
                    </button>
                    <button on:click=move |_| vis.sheet.set(false)>{t("common.close")}</button>
                </div>
            </div>
        </div>
    }
}

fn scope_settings() -> impl IntoView {
    view! {
        <h3>{t("vis.oscilloscope")}</h3>
        {choice("vis.view", vec![(ScopeView::Wave, "vis.view_wave"), (ScopeView::Stereo, "vis.view_stereo"), (ScopeView::Xy, "vis.view_xy")],
            |p| p.scope_view, |p, v| p.scope_view = v)}
        {choice("vis.afterglow", vec![(Afterglow::Off, "vis.off"), (Afterglow::Short, "vis.short"), (Afterglow::Long, "vis.long")],
            |p| p.afterglow, |p, v| p.afterglow = v)}
        {toggle("vis.grid", |p| p.grid, |p, v| p.grid = v)}
        {toggle("vis.bold", |p| p.bold, |p, v| p.bold = v)}
        {schemes(|p| p.scope_scheme, |p, v| p.scope_scheme = v)}
    }
}

fn waterfall_settings() -> impl IntoView {
    view! {
        <h3>{t("vis.waterfall")}</h3>
        {choice("vis.speed", vec![(20, "vis.slow"), (10, "vis.medium"), (5, "vis.fast")],
            |p| p.fall_seconds, |p, v| p.fall_seconds = v)}
        {toggle("vis.labels", |p| p.fall_labels, |p, v| p.fall_labels = v)}
        {schemes(|p| p.fall_scheme, |p, v| p.fall_scheme = v)}
    }
}
