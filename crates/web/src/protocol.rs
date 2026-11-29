// SPDX-License-Identifier: GPL-3.0-only
//! Messages between the page, the audio worker and the visualizer worker, sent as JSON strings
//! with `postMessage`. Ports, canvases and files travel next to them as transferables: the
//! AudioWorklet's port with [`ToWorker::Init`], the audio worker's end of the visualizer's port
//! with [`ToWorker::VisualizerPort`], the canvas and the other end with [`ToVisualizer::Attach`].

use infrasonic_engine::{Command, Event, QueueEntry, ReplayGainConfig, Snapshot};
use serde::{Deserialize, Serialize};

/// Page → worker.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "t")]
pub enum ToWorker {
    /// Start the engine for an output at `sample_rate`.
    Init {
        sample_rate: u32,
        volume: u8,
        replay_gain: ReplayGainConfig,
    },
    /// Stream URLs of track ids used by the commands that follow.
    Urls {
        urls: Vec<(String, String)>,
    },
    Command {
        cmd: Command,
    },
    /// The port to the visualizer worker comes with it.
    VisualizerPort,
    /// Send what plays to the visualizer worker, or no longer. `output_latency_ms` is how long
    /// the browser takes from the worklet to the speakers.
    Visualize {
        on: bool,
        output_latency_ms: u32,
    },
}

/// Worker → page.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "t")]
pub enum FromWorker {
    Event {
        event: Event,
    },
    /// The engine state without the queue (that comes with [`FromWorker::Queue`]).
    Status {
        snapshot: Snapshot,
        /// Songs downloaded and kept in memory, and songs still loading.
        cached: usize,
        loading: usize,
    },
    Queue {
        entries: Vec<QueueEntry>,
    },
    /// A download or decoder problem worth showing.
    Error {
        text: String,
    },
}

/// Page → visualizer worker.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "t")]
pub enum ToVisualizer {
    /// Render into the canvas that comes with it, `width` x `height` pixels; the audio port
    /// comes along the first time.
    Attach {
        width: u32,
        height: u32,
    },
    Resize {
        width: u32,
        height: u32,
    },
    /// Whether the page shows the canvas: the worker renders only while it does.
    Visible {
        on: bool,
    },
    /// Read the presets of these archives; later ones win.
    Collections {
        sources: Vec<Source>,
    },
    Settings {
        settings: infrasonic_visualizer::Settings,
    },
    Order {
        order: infrasonic_visualizer::Order,
    },
    Next,
    Previous,
    Show {
        id: String,
    },
    Hold {
        on: bool,
    },
    /// The cover of the song that plays, for the colours of the cover scheme.
    Cover {
        url: Option<String>,
    },
    /// Download the full collection from the player's site into the browser's storage, checked
    /// against the index's size and SHA-256 and its own manifest.
    Install {
        url: String,
        version: u32,
        sha256: String,
        bytes: u64,
    },
    /// Keep the archive the user picked (it comes with the message as `file`).
    Import {
        name: String,
    },
    /// Delete an archive from the browser's storage.
    Remove {
        name: String,
    },
}

/// An archive of presets: on the player's own site, or in the browser's storage (the origin
/// private file system) under `name`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "t")]
pub enum Source {
    Url { url: String },
    Stored { name: String },
}

/// Visualizer worker → page.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "t")]
pub enum FromVisualizer {
    /// The preset on screen, whether it is held, and why rendering stopped, if it did.
    State {
        current: Option<String>,
        held: bool,
        error: Option<String>,
    },
    /// Ids of all presets (the collections' sorted, then the scenes), and the sources that could
    /// not be read.
    Presets {
        ids: Vec<String>,
        failed: Vec<String>,
    },
    /// Two colours of the cover (dark, bright), or none.
    Cover { colours: Option<([u8; 3], [u8; 3])> },
    /// How an [`ToVisualizer::Install`] or [`ToVisualizer::Import`] goes.
    Storing { step: Storing },
}

/// A download or import into the browser's storage.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "t")]
pub enum Storing {
    Loading {
        done: u64,
        of: u64,
    },
    Checking,
    Installed {
        version: u32,
        presets: usize,
    },
    Imported {
        name: String,
        stored: String,
        presets: usize,
    },
    /// It failed: why, for the page to say, and what went wrong, for the console.
    Failed {
        problem: Problem,
        detail: String,
    },
}

pub use infrasonic_visualizer::bundle::{Failure, Problem};

impl ToWorker {
    pub fn to_json(&self) -> String {
        serde_json::to_string(self).unwrap_or_default()
    }
}

impl FromWorker {
    pub fn to_json(&self) -> String {
        serde_json::to_string(self).unwrap_or_default()
    }
}

impl ToVisualizer {
    pub fn to_json(&self) -> String {
        serde_json::to_string(self).unwrap_or_default()
    }
}

impl FromVisualizer {
    pub fn to_json(&self) -> String {
        serde_json::to_string(self).unwrap_or_default()
    }
}

/// Parse a message; `None` for anything else that arrives on the port.
pub fn parse<T: for<'de> Deserialize<'de>>(text: &str) -> Option<T> {
    serde_json::from_str(text).ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use infrasonic_engine::{PlayState, RepeatMode, Track};

    #[test]
    fn messages_roundtrip() {
        let mut t = Track::new("id1", "Song");
        t.duration = Some(3.5);
        let msgs = [
            ToWorker::Init {
                sample_rate: 48_000,
                volume: 80,
                replay_gain: ReplayGainConfig::default(),
            },
            ToWorker::Urls {
                urls: vec![("id1".into(), "https://x/rest/stream?id=id1".into())],
            },
            ToWorker::Command {
                cmd: Command::SetQueue {
                    tracks: vec![t.clone()],
                    start: 0,
                    position: 1.5,
                    play: true,
                },
            },
            ToWorker::Command {
                cmd: Command::SetRepeat(RepeatMode::All),
            },
            ToWorker::Command {
                cmd: Command::Seek(10.0),
            },
        ];
        for m in msgs {
            assert_eq!(parse::<ToWorker>(&m.to_json()), Some(m));
        }
        let back = FromWorker::Event {
            event: Event::StateChanged(PlayState::Playing),
        };
        assert_eq!(parse::<FromWorker>(&back.to_json()), Some(back));
        assert_eq!(parse::<ToWorker>("{\"t\":\"nope\"}"), None);
    }

    #[test]
    fn visualizer_messages_roundtrip() {
        let msgs = [
            ToVisualizer::Attach {
                width: 640,
                height: 360,
            },
            ToVisualizer::Collections {
                sources: vec![
                    Source::Url {
                        url: "visualizer/starter.zip".into(),
                    },
                    Source::Stored {
                        name: "collection-1.zip".into(),
                    },
                ],
            },
            ToVisualizer::Settings {
                settings: infrasonic_visualizer::Settings::default(),
            },
            ToVisualizer::Order {
                order: infrasonic_visualizer::Order::default(),
            },
            ToVisualizer::Show {
                id: "Dancer/one.milk".into(),
            },
        ];
        for m in msgs {
            assert_eq!(parse::<ToVisualizer>(&m.to_json()), Some(m));
        }
        for back in [
            FromVisualizer::Cover {
                colours: Some(([1, 2, 3], [4, 5, 6])),
            },
            FromVisualizer::Storing {
                step: Storing::Failed {
                    problem: Problem::TooLarge,
                    detail: "the archive is too large".into(),
                },
            },
        ] {
            assert_eq!(parse::<FromVisualizer>(&back.to_json()), Some(back));
        }
    }
}
