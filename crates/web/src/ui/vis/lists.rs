// SPDX-License-Identifier: GPL-3.0-only
//! The user's own preset lists: adding presets to them, and the lists in the preset browser.

use infrasonic_visualizer::library::{LIST, preset_category};
use leptos::prelude::*;
use wasm_bindgen::JsCast;

use super::preset_label;
use crate::i18n::{t, tf};
use crate::ui::icons::{Icon, icon};
use crate::ui::{Route, app};

/// A new list's id: unique enough within one library.
fn new_id() -> String {
    format!(
        "{:x}",
        js_sys::Date::now() as u64 ^ (js_sys::Math::random() * 1e9) as u64
    )
}

/// "Add to list": the user's lists and a new one, for `ids`.
#[component]
pub fn AddToList(ids: Signal<Vec<String>>) -> impl IntoView {
    let vis = app().vis;
    let naming = RwSignal::new(false);
    let name = RwSignal::new(String::new());
    let create = move || {
        let n = name.get_untracked();
        let key = vis
            .library
            .with_untracked(|l| l.clone())
            .new_list(&n, &new_id());
        if let Some(key) = key {
            let ids = ids.get_untracked();
            vis.edit(|l| {
                if let Some(k) = l.new_list(&n, key.trim_start_matches(LIST)) {
                    l.add(&k, &ids);
                }
            });
            vis.note
                .set(Some((tf("vis.added", &[("n", &ids.len())]), None)));
        }
        naming.set(false);
        name.set(String::new());
    };
    view! {
        <select class="vis-add" on:change=move |ev| {
            let key = event_target_value(&ev);
            if key == "new" {
                naming.set(true);
            } else if !key.is_empty() {
                let ids = ids.get_untracked();
                vis.edit(|l| l.add(&key, &ids));
                vis.note.set(Some((tf("vis.added", &[("n", &ids.len())]), None)));
            }
            if let Some(t) = ev.target().and_then(|t| t.dyn_into::<web_sys::HtmlSelectElement>().ok()) {
                t.set_value("");
            }
        }>
            <option value="" selected=true>{t("vis.add_to_list")}</option>
            {move || vis.library.with(|l| l.lists.iter().map(|list| {
                view! { <option value=format!("{LIST}{}", list.id)>{list.name.clone()}</option> }
            }).collect_view())}
            <option value="new">{t("vis.new_list")}</option>
        </select>
        <Show when=move || naming.get()>
            <form class="row" on:submit=move |ev| { ev.prevent_default(); create(); }>
                <input placeholder=t("vis.list_name") prop:value=move || name.get()
                    on:input=move |ev| name.set(event_target_value(&ev))/>
                <button type="submit">{t("vis.create")}</button>
            </form>
        </Show>
    }
}

/// The user's preset lists: play, shuffle, rename and delete them, and change what they hold.
#[component]
pub fn Lists(open: RwSignal<Option<String>>) -> impl IntoView {
    let app = app();
    let vis = app.vis;
    let name = RwSignal::new(String::new());
    let create = move || {
        let n = name.get_untracked();
        vis.edit(|l| {
            l.new_list(&n, &new_id());
        });
        name.set(String::new());
    };
    let list_view = move |key: String| {
        let key = StoredValue::new(key);
        let entries = Memo::new(move |_| {
            key.with_value(|k| {
                vis.library
                    .with(|l| l.list(k).map(|x| x.presets.clone()).unwrap_or_default())
            })
        });
        view! {
            <div class="row">
                <button class="secondary" on:click=move |_| open.set(None)>{t("vis.back")}</button>
                <button on:click=move |_| { vis.edit(|l| l.play(&key.get_value())); app.go(Route::Visualizer); }>
                    {icon(Icon::Play)} {t("vis.play_list")}
                </button>
            </div>
            {move || entries.with(Vec::is_empty).then(|| view! { <p class="muted">{t("vis.list_empty")}</p> })}
            <ul class="vis-list">
                {move || {
                    let all = entries.get();
                    let n = all.len();
                    all.into_iter().enumerate().map(|(i, id)| {
                        let (label, category) = (preset_label(Some(&id)), preset_category(&id));
                        let id = StoredValue::new(id);
                        view! {
                            <li class="vis-row">
                                <button class="link name" on:click=move |_| { vis.show(&id.get_value()); app.go(Route::Visualizer); }>
                                    {label}
                                </button>
                                <span class="muted sub">{category.unwrap_or_default()}</span>
                                <button class="icon-btn" title=t("action.up") disabled={i == 0}
                                    on:click=move |_| vis.edit(|l| l.move_preset(&key.get_value(), i, i.saturating_sub(1)))>{icon(Icon::Up)}</button>
                                <button class="icon-btn" title=t("action.down") disabled={i + 1 >= n}
                                    on:click=move |_| vis.edit(|l| l.move_preset(&key.get_value(), i, i + 1))>{icon(Icon::Down)}</button>
                                <button class="icon-btn" title=t("action.remove")
                                    on:click=move |_| vis.edit(|l| l.remove(&key.get_value(), &id.get_value()))>{icon(Icon::Remove)}</button>
                            </li>
                        }
                    }).collect_view()
                }}
            </ul>
        }
    };
    let overview = move || {
        view! {
            <form class="row" on:submit=move |ev| { ev.prevent_default(); create(); }>
                <input placeholder=t("vis.list_name") prop:value=move || name.get()
                    on:input=move |ev| name.set(event_target_value(&ev))/>
                <button type="submit">{t("vis.new_list")}</button>
            </form>
            {move || vis.library.with(|l| l.lists.is_empty()).then(|| view! { <p class="muted">{t("vis.no_lists")}</p> })}
            <ul class="vis-list">
                {move || vis.library.with(|l| l.lists.clone()).into_iter().map(|list| {
                    let count = tf("vis.count", &[("n", &list.presets.len())]);
                    let key = StoredValue::new(format!("{LIST}{}", list.id));
                    let title = StoredValue::new(list.name.clone());
                    let playing = move || key.with_value(|k| vis.library.with(|l| l.playing == *k));
                    let shuffled = move || key.with_value(|k| vis.library.with(|l| l.shuffled(k)));
                    let shuffle = move |_| {
                        let k = key.get_value();
                        vis.edit(|l| l.shuffle(&k, !l.shuffled(&k)));
                    };
                    let rename = move |_| {
                        let new = web_sys::window().and_then(|w| {
                            w.prompt_with_message_and_default(&t("vis.list_name"), &title.get_value()).ok().flatten()
                        });
                        if let Some(new) = new {
                            vis.edit(|l| l.rename(&key.get_value(), &new));
                        }
                    };
                    let delete = move |_| {
                        let question = tf("vis.delete_list", &[("name", &title.get_value())]);
                        let ok = web_sys::window().and_then(|w| w.confirm_with_message(&question).ok());
                        if ok == Some(true) {
                            vis.edit(|l| l.delete(&key.get_value()));
                        }
                    };
                    view! {
                        <li class="vis-row">
                            <button class="link name" on:click=move |_| open.set(Some(key.get_value()))>{list.name}</button>
                            <span class="muted sub">{count}</span>
                            <button class="icon-btn" class:on=playing title=t("vis.play_list")
                                on:click=move |_| vis.edit(|l| l.play(&key.get_value()))>{icon(Icon::Play)}</button>
                            <button class="icon-btn" class:on=shuffled title=t("vis.shuffled") on:click=shuffle>
                                {icon(Icon::Shuffle)}
                            </button>
                            <button class="icon-btn" title=t("vis.rename") on:click=rename>{icon(Icon::Edit)}</button>
                            <button class="icon-btn" title=t("action.remove") on:click=delete>{icon(Icon::Delete)}</button>
                        </li>
                    }
                }).collect_view()}
            </ul>
        }
    };
    view! {
        {move || match open.get() {
            Some(key) if vis.library.with(|l| l.list(&key).is_some()) => list_view(key).into_any(),
            _ => overview().into_any(),
        }}
    }
}
