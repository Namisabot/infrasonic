// SPDX-License-Identifier: GPL-3.0-only
//! The preset browser (`#/presets`): every preset, found by name, category or as skipped, marked
//! as favourite or skipped and put into lists; and the user's lists.

use std::collections::BTreeSet;

use infrasonic_visualizer::library::{preset_category, top_category};
use leptos::prelude::*;

use super::lists::{AddToList, Lists};
use super::preset_label;
use crate::i18n::{t, tf};
use crate::ui::icons::{Icon, icon};
use crate::ui::{Route, app};

/// Rows shown at first in the preset browser, and added by "Show more".
pub const PAGE_ROWS: usize = 200;

/// The preset browser: every preset with search, category and the skipped ones, marked and put
/// into lists; and the user's lists.
pub fn browser() -> impl IntoView {
    let app = app();
    let vis = app.vis;
    let lists_tab = RwSignal::new(false);
    let query = RwSignal::new(String::new());
    let category = RwSignal::new(String::new());
    let only_skipped = RwSignal::new(false);
    let selecting = RwSignal::new(false);
    let selected = RwSignal::new(BTreeSet::<String>::new());
    let rows = RwSignal::new(PAGE_ROWS);
    let open_list = RwSignal::new(None::<String>);
    let found = Memo::new(move |_| {
        let q = query.get().to_lowercase();
        let cat = category.get();
        let skipped = only_skipped.get();
        vis.ids.with(|ids| {
            vis.library.with(|l| {
                ids.iter()
                    .filter(|id| skipped == l.skipped.contains(*id))
                    .filter(|id| cat.is_empty() || top_category(id) == Some(cat.as_str()))
                    .filter(|id| q.is_empty() || preset_label(Some(id)).to_lowercase().contains(&q))
                    .cloned()
                    .collect::<Vec<_>>()
            })
        })
    });
    let categories = move || {
        vis.ids.with(|ids| {
            ids.iter()
                .filter_map(|id| top_category(id).map(str::to_owned))
                .collect::<BTreeSet<_>>()
        })
    };
    let chosen = Signal::derive(move || selected.with(|s| s.iter().cloned().collect::<Vec<_>>()));
    let row = move |id: String| {
        let (label, category) = (preset_label(Some(&id)), preset_category(&id));
        let id = StoredValue::new(id);
        let picked = Signal::derive(move || id.with_value(|id| selected.with(|s| s.contains(id))));
        let pick = move |_| {
            let id = id.get_value();
            selected.update(|s| {
                if !s.remove(&id) {
                    s.insert(id);
                }
            });
        };
        let fav = move || id.with_value(|id| vis.library.with(|l| l.favorites.contains(id)));
        let skipped = move || id.with_value(|id| vis.library.with(|l| l.skipped.contains(id)));
        let skip = move |_| {
            let id = id.get_value();
            vis.edit(|l| l.skip(&id, !l.skipped.contains(&id)));
        };
        view! {
            <li class="vis-row" class:picked=picked>
                <Show when=move || selecting.get()>
                    <input type="checkbox" prop:checked=picked on:change=pick/>
                </Show>
                <button class="link name" on:click=move |_| { vis.show(&id.get_value()); app.go(Route::Visualizer); }>
                    {label}
                </button>
                <span class="muted sub">{category.unwrap_or_default()}</span>
                <button class="icon-btn star" class:on=fav title=t("vis.favorite") on:click=move |_| { vis.toggle_favorite(&id.get_value()); }>
                    {icon(Icon::Star)}
                </button>
                <button
                    class="icon-btn"
                    class:on=skipped
                    title=move || t(if skipped() { "vis.unskip" } else { "vis.skip" })
                    on:click=skip
                >
                    {icon(Icon::Ban)}
                </button>
            </li>
        }
    };
    let presets_tab = move || {
        view! {
            <div class="row">
                <input type="search" id="vis-search" placeholder=t("vis.search") prop:value=move || query.get()
                    on:input=move |ev| { query.set(event_target_value(&ev)); rows.set(PAGE_ROWS); }/>
                <select on:change=move |ev| { category.set(event_target_value(&ev)); rows.set(PAGE_ROWS); }>
                    <option value="">{t("vis.all_categories")}</option>
                    {move || categories().into_iter().map(|c| { let v = c.clone(); view! { <option value=v>{c}</option> } }).collect_view()}
                </select>
                <label class="check">
                    <input type="checkbox" prop:checked=move || only_skipped.get()
                        on:change=move |ev| only_skipped.set(event_target_checked(&ev))/>
                    {t("vis.skipped_filter")}
                </label>
                <button class="secondary" class:on=move || selecting.get() on:click=move |_| {
                    selecting.update(|s| *s = !*s);
                    selected.set(BTreeSet::new());
                }>{t("vis.select")}</button>
            </div>
            <Show when=move || selected.with(|s| !s.is_empty())>
                <div class="row vis-selection">
                    <span>{move || tf("vis.selected", &[("n", &selected.with(BTreeSet::len))])}</span>
                    <AddToList ids=chosen/>
                    <button class="secondary" on:click=move |_| selected.set(BTreeSet::new())>{t("vis.clear_selection")}</button>
                </div>
            </Show>
            {move || found.with(|f| f.is_empty()).then(|| view! { <p class="muted">{t("vis.none_found")}</p> })}
            <ul class="vis-list">
                {move || found.with(|f| f.iter().take(rows.get()).cloned().map(row).collect_view())}
            </ul>
            <Show when=move || found.with(|f| f.len() > rows.get())>
                <button class="secondary" on:click=move |_| rows.update(|r| *r += PAGE_ROWS)>{t("common.more")}</button>
            </Show>
        }
    };
    view! {
        <h1>{t("vis.manage_title")}</h1>
        <div class="tabs">
            <a class:active=move || !lists_tab.get() on:click=move |_| lists_tab.set(false)>{t("vis.presets")}</a>
            <a class:active=move || lists_tab.get() on:click=move |_| lists_tab.set(true)>{t("vis.lists")}</a>
        </div>
        <Show when=move || !lists_tab.get() fallback=move || view! { <Lists open=open_list/> }>
            {presets_tab}
        </Show>
    }
}
