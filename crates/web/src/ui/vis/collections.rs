// SPDX-License-Identifier: GPL-3.0-only
//! The visualizer's collections in the settings: the starter presets the site serves, the full
//! collection the site offers (kept in the browser's storage only if the user asks), and ZIP
//! archives of the user's own.

use infrasonic_visualizer::bundle::{BundleIndex, Problem};
use leptos::prelude::*;
use wasm_bindgen::JsCast;
use wasm_bindgen_futures::JsFuture;

use crate::i18n::{t, tf};
use crate::protocol::Storing;
use crate::ui::app;
use crate::ui::icons::{Icon, icon};

/// Where the site keeps the collection's index (`scripts/web.sh` puts the release's archive and
/// its index next to the player).
const INDEX: &str = "visualizer/lactea-presets.json";

/// The collection's index on the site, if it offers one.
async fn offered() -> Option<BundleIndex> {
    let w = web_sys::window()?;
    let resp: web_sys::Response = JsFuture::from(w.fetch_with_str(INDEX))
        .await
        .ok()?
        .dyn_into()
        .ok()?;
    if !resp.ok() {
        return None;
    }
    let text = JsFuture::from(resp.text().ok()?).await.ok()?.as_string()?;
    BundleIndex::parse(&text)
}

#[component]
pub fn Collections() -> impl IntoView {
    let app = app();
    let vis = app.vis;
    let index = RwSignal::new(None::<BundleIndex>);
    wasm_bindgen_futures::spawn_local(async move {
        let _ = index.try_set(offered().await);
    });
    let installed = move || vis.prefs.with(|p| p.bundle);
    let busy = move || {
        matches!(
            vis.storing.get(),
            Some(Storing::Loading { .. } | Storing::Checking)
        )
    };
    let count = move || {
        vis.ids
            .with(|ids| ids.iter().filter(|id| !id.starts_with("builtin:")).count())
    };
    let full = move || {
        let v = installed();
        let offer = index.get();
        if v > 0 {
            let newer = offer.filter(|i| i.version > v);
            view! {
                <p>{tf("vis.full_installed", &[("v", &v)])}</p>
                <div class="row">
                    {newer.map(|i| view! {
                        <button disabled=busy on:click=move |_| vis.install(app, &i)>
                            {icon(Icon::Download)} {tf("vis.update_to", &[("v", &i.version)])}
                        </button>
                    })}
                    <button class="secondary" disabled=busy on:click=move |_| vis.remove(app, None)>
                        {t("vis.remove_full")}
                    </button>
                </div>
            }
            .into_any()
        } else if let Some(i) = offer {
            let text = tf("vis.download", &[("mb", &i.megabytes())]);
            let hint = tf("vis.download_hint", &[("n", &i.presets)]);
            view! {
                <button disabled=busy on:click=move |_| vis.install(app, &i)>{icon(Icon::Download)} {text}</button>
                <p class="hint muted">{hint}</p>
            }
            .into_any()
        } else {
            view! { <p class="hint muted">{t("vis.not_offered")}</p> }.into_any()
        }
    };
    let progress = move || {
        vis.storing.get().map(|s| match s {
            Storing::Loading { done, of } => {
                view! { <progress max=of value=done></progress> }.into_any()
            }
            Storing::Checking => view! { <p class="muted">{t("vis.checking")}</p> }.into_any(),
            Storing::Installed { presets, .. } | Storing::Imported { presets, .. } => {
                view! { <p class="muted">{tf("vis.stored", &[("n", &presets)])}</p> }.into_any()
            }
            Storing::Failed { problem, .. } => {
                let why = t(match problem {
                    Problem::Unreachable => "vis.problem_unreachable",
                    Problem::Damaged => "vis.problem_damaged",
                    Problem::TooLarge => "vis.problem_too_large",
                    Problem::NoPresets => "vis.problem_no_presets",
                    Problem::Storage => "vis.problem_storage",
                });
                view! { <p class="hint warn">{tf("vis.store_failed", &[("e", &why)])}</p> }
                    .into_any()
            }
        })
    };
    let own = move || {
        vis.prefs.with(|p| p.own.clone()).into_iter().map(|o| {
            let stored = o.stored.clone();
            view! {
                <li>
                    <span>{o.name}</span>
                    <span class="muted sub">{tf("vis.count", &[("n", &o.presets)])}</span>
                    <button class="icon-btn" title=t("action.remove") on:click=move |_| vis.remove(app, Some(&stored))>
                        {icon(Icon::Remove)}
                    </button>
                </li>
            }
        }).collect_view()
    };
    let pick = move |ev: leptos::ev::Event| {
        let input = ev
            .target()
            .and_then(|t| t.dyn_into::<web_sys::HtmlInputElement>().ok());
        if let Some(input) = input {
            if let Some(file) = input.files().and_then(|f| f.get(0)) {
                vis.import(app, file);
            }
            input.set_value("");
        }
    };
    view! {
        <h3>{t("vis.collections")}</h3>
        <p class="muted">{move || tf("vis.presets_n", &[("n", &count())])}</p>
        {full}
        {progress}
        {move || vis.failed.with(|f| !f.is_empty()).then(|| view! {
            <p class="hint warn">{move || tf("vis.unreadable", &[("names", &vis.failed.get().join(", "))])}</p>
        })}
        <ul class="pick">{own}</ul>
        <label class="button file">
            {icon(Icon::Upload)} {t("vis.add_zip")}
            <input type="file" accept=".zip,application/zip" disabled=busy on:change=pick/>
        </label>
        <p class="hint muted">{t("vis.add_zip_hint")}</p>
    }
}
