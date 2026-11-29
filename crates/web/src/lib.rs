// SPDX-License-Identifier: GPL-3.0-only
//! The infrasonic web player. Three WebAssembly programs come from this crate: the page
//! (`src/bin/web.rs`, Leptos), the audio worker (`src/bin/worker.rs`) that runs the engine in
//! pump mode and feeds an AudioWorklet, and the visualizer worker (`src/bin/visualizer.rs`) that
//! renders MilkDrop presets with WebGPU. They talk through [`protocol`].

#[cfg(target_arch = "wasm32")]
pub mod archives;
pub mod i18n;
pub mod protocol;
pub mod sources;
pub mod store;

#[cfg(target_arch = "wasm32")]
pub mod js;
#[cfg(target_arch = "wasm32")]
pub mod ui;
#[cfg(target_arch = "wasm32")]
pub mod vis_worker;
#[cfg(target_arch = "wasm32")]
pub mod worker;
