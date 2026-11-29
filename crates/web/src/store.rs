// SPDX-License-Identifier: GPL-3.0-only
//! Server profiles and settings in the browser's `localStorage`. A profile keeps an API key or
//! a salted token, not the password; only the legacy login (`plain`, for servers that cannot
//! check tokens) has to keep the password itself. The visualizer's settings and its preset
//! library have keys of their own.

use infrasonic_subsonic::Auth;
use infrasonic_visualizer::{
    Afterglow, OscilloscopeSettings, Scheme, ScopeView, WaterfallSettings,
};
use serde::{Deserialize, Serialize};

#[cfg(target_arch = "wasm32")]
use infrasonic_visualizer::library::PresetLibrary;

#[cfg(target_arch = "wasm32")]
const PROFILES: &str = "infrasonic.profiles";
#[cfg(target_arch = "wasm32")]
const SETTINGS: &str = "infrasonic.settings";
#[cfg(target_arch = "wasm32")]
const VISUALIZER: &str = "infrasonic.visualizer";
#[cfg(target_arch = "wasm32")]
const LIBRARY: &str = "infrasonic.presets";

/// A saved server login.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Profile {
    pub name: String,
    pub url: String,
    pub username: String,
    #[serde(default)]
    pub api_key: Option<String>,
    #[serde(default)]
    pub token: Option<String>,
    #[serde(default)]
    pub salt: Option<String>,
    /// Legacy servers that need the password in each request (hex encoded).
    #[serde(default)]
    pub plain: Option<String>,
}

impl Profile {
    /// A profile from what the login form asks for.
    pub fn new(url: &str, username: &str, password: &str, api_key: &str, legacy: bool) -> Self {
        let url = normalize_url(url);
        let name = url::Url::parse(&url)
            .ok()
            .and_then(|u| u.host_str().map(str::to_string))
            .unwrap_or_else(|| url.clone());
        let mut p = Profile {
            name,
            url,
            username: username.trim().to_string(),
            api_key: None,
            token: None,
            salt: None,
            plain: None,
        };
        if !api_key.trim().is_empty() {
            p.api_key = Some(api_key.trim().to_string());
        } else if legacy {
            p.plain = Some(password.to_string());
        } else if let Auth::SaltedToken { token, salt, .. } = Auth::salted(&p.username, password) {
            p.token = Some(token);
            p.salt = Some(salt);
        }
        p
    }

    pub fn auth(&self) -> Auth {
        if let Some(k) = &self.api_key {
            return Auth::ApiKey { key: k.clone() };
        }
        if let Some(pw) = &self.plain {
            return Auth::Plain {
                username: self.username.clone(),
                password: pw.clone(),
            };
        }
        Auth::SaltedToken {
            username: self.username.clone(),
            token: self.token.clone().unwrap_or_default(),
            salt: self.salt.clone().unwrap_or_default(),
        }
    }

    /// Profiles are told apart by server and user.
    pub fn key(&self) -> String {
        format!("{}|{}", self.url, self.username)
    }
}

/// `music.example.org` → `https://music.example.org`; trailing slashes go.
pub fn normalize_url(url: &str) -> String {
    let u = url.trim().trim_end_matches('/');
    if u.contains("://") {
        u.to_string()
    } else {
        format!("https://{u}")
    }
}

/// `url` if it is safe as the target of a link: an absolute `http` or `https` URL. Links from
/// the server (share links, radio home pages) could otherwise be `javascript:` URLs that run in
/// the player's origin, next to the saved logins.
pub fn web_link(url: &str) -> Option<String> {
    let u = url::Url::parse(url.trim()).ok()?;
    matches!(u.scheme(), "http" | "https").then(|| u.to_string())
}

/// All saved profiles; the first is the one in use.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Profiles {
    pub list: Vec<Profile>,
}

impl Profiles {
    /// Put `p` first (replacing an older entry for the same server and user).
    pub fn activate(&mut self, p: Profile) {
        self.list.retain(|x| x.key() != p.key());
        self.list.insert(0, p);
    }

    pub fn remove(&mut self, key: &str) {
        self.list.retain(|x| x.key() != key);
    }

    pub fn current(&self) -> Option<&Profile> {
        self.list.first()
    }
}

/// Settings of the player.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// `auto`, `light` or `dark`.
    pub theme: String,
    /// `auto`, `en` or `de`.
    pub language: String,
    /// `auto`, `engine` or `element`.
    pub backend: String,
    pub max_bit_rate: u32,
    /// Transcoding target, empty for the original files.
    pub format: String,
    /// `off`, `track`, `album` or `auto`.
    pub replay_gain: String,
    pub volume: u8,
    /// Restore the queue saved on the server and save it while playing.
    pub sync_queue: bool,
    pub scrobble: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            theme: "auto".into(),
            language: "auto".into(),
            backend: "auto".into(),
            max_bit_rate: 0,
            format: String::new(),
            replay_gain: "auto".into(),
            volume: 80,
            sync_queue: true,
            scrobble: true,
        }
    }
}

/// The colours of the oscilloscope and the waterfall as the settings keep them; the last takes
/// the cover's.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SceneScheme {
    Phosphor,
    Amber,
    Ice,
    Fire,
    Magma,
    Viridis,
    Rainbow,
    Gray,
    Cover,
}

impl SceneScheme {
    pub const ALL: [Self; 9] = [
        Self::Phosphor,
        Self::Amber,
        Self::Ice,
        Self::Fire,
        Self::Magma,
        Self::Viridis,
        Self::Rainbow,
        Self::Gray,
        Self::Cover,
    ];

    /// The visualizer's scheme, with `cover`'s colours (dark, bright) for the cover scheme; gray
    /// without them.
    pub fn scheme(self, cover: Option<([u8; 3], [u8; 3])>) -> Scheme {
        match self {
            Self::Phosphor => Scheme::Phosphor,
            Self::Amber => Scheme::Amber,
            Self::Ice => Scheme::Ice,
            Self::Fire => Scheme::Fire,
            Self::Magma => Scheme::Magma,
            Self::Viridis => Scheme::Viridis,
            Self::Rainbow => Scheme::Rainbow,
            Self::Gray => Scheme::Gray,
            Self::Cover => cover.map_or(Scheme::Gray, |(dark, bright)| Scheme::Cover {
                dark,
                bright,
            }),
        }
    }

    /// Key of its name in the locales.
    pub fn label(self) -> &'static str {
        match self {
            Self::Phosphor => "vis.scheme_phosphor",
            Self::Amber => "vis.scheme_amber",
            Self::Ice => "vis.scheme_ice",
            Self::Fire => "vis.scheme_fire",
            Self::Magma => "vis.scheme_magma",
            Self::Viridis => "vis.scheme_viridis",
            Self::Rainbow => "vis.scheme_rainbow",
            Self::Gray => "vis.scheme_gray",
            Self::Cover => "vis.scheme_cover",
        }
    }
}

/// The visualizer's settings, as the Android app has them where they make sense in a browser.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct VisPrefs {
    /// The player bar shows the visualizer in its cover (the last used).
    pub in_cover: bool,
    /// What the player bar shows at the start: `last`, `cover` or `visualizer`.
    pub on_start: String,
    /// The screen stays on while the visualizer shows.
    pub keep_on: bool,
    /// The controls over the full-screen visualizer, in percent: after a while and after a
    /// touch, the title and the bar apart from the buttons, and the shade behind them;
    /// `timeout` seconds after a touch.
    pub rest: u8,
    pub touch: u8,
    pub title: u8,
    pub shade: u8,
    pub timeout: u8,
    /// A click on invisible controls only shows them.
    pub first_touch_shows: bool,
    /// A small cover beside the title in full screen.
    pub cover_in_full: bool,
    /// Seconds a preset stays, 0 = until changed by hand; tenths of a second the blend takes.
    pub seconds: u32,
    pub blend: u32,
    /// A new preset with every new song.
    pub new_on_song: bool,
    /// Render at the screen's resolution instead of at most 1280 pixels; frames a second.
    pub hd: bool,
    pub fps: u32,
    /// Milliseconds the picture waits for the sound, besides the latency the player measures.
    pub delay_ms: u32,
    pub scope_view: ScopeView,
    pub afterglow: Afterglow,
    pub grid: bool,
    pub bold: bool,
    pub scope_scheme: SceneScheme,
    /// Seconds the waterfall shows (20, 10, 5), its colours and frequency labels.
    pub fall_seconds: u32,
    pub fall_scheme: SceneScheme,
    pub fall_labels: bool,
    /// The oscilloscope and the waterfall come up among the presets of "All".
    pub scenes_in_all: bool,
    /// Version of the full collection in the browser's storage, 0 for none.
    pub bundle: u32,
    /// Archives the user added, as they are stored.
    pub own: Vec<OwnArchive>,
}

/// A ZIP archive of presets the user added: its file name, and its name in the storage.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OwnArchive {
    pub name: String,
    pub stored: String,
    pub presets: usize,
}

/// The longest picture delay the settings offer, as in the Android app; the visualizer itself takes up to
/// [`infrasonic_visualizer::MAX_DELAY_MS`].
pub const MAX_PICTURE_DELAY_MS: u32 = 500;

/// The name the full collection of `version` is kept under in the browser's storage.
pub fn bundle_file(version: u32) -> String {
    format!("collection-{version}.zip")
}

impl Default for VisPrefs {
    fn default() -> Self {
        Self {
            in_cover: false,
            on_start: "last".into(),
            keep_on: true,
            rest: 0,
            touch: 100,
            title: 100,
            shade: 40,
            timeout: 4,
            first_touch_shows: true,
            cover_in_full: false,
            seconds: 30,
            blend: 25,
            new_on_song: false,
            hd: false,
            fps: 30,
            delay_ms: 0,
            scope_view: ScopeView::Wave,
            afterglow: Afterglow::Short,
            grid: false,
            bold: false,
            scope_scheme: SceneScheme::Phosphor,
            fall_seconds: 10,
            fall_scheme: SceneScheme::Magma,
            fall_labels: true,
            scenes_in_all: true,
            bundle: 0,
            own: Vec::new(),
        }
    }
}

impl VisPrefs {
    /// The visualizer's settings, with `cover`'s colours for the cover scheme.
    pub fn settings(&self, cover: Option<([u8; 3], [u8; 3])>) -> infrasonic_visualizer::Settings {
        infrasonic_visualizer::Settings {
            fps: self.fps.clamp(1, 120),
            preset_seconds: self.seconds as f32,
            transition_seconds: self.blend as f32 / 10.0,
            delay_ms: self.delay_ms.min(MAX_PICTURE_DELAY_MS),
            oscilloscope: OscilloscopeSettings {
                view: self.scope_view,
                afterglow: self.afterglow,
                grid: self.grid,
                bold: self.bold,
                scheme: self.scope_scheme.scheme(cover),
            },
            waterfall: WaterfallSettings {
                seconds: self.fall_seconds.clamp(1, 60) as f32,
                scheme: self.fall_scheme.scheme(cover),
            },
        }
    }

    /// Whether a scheme takes the cover's colours.
    pub fn uses_cover(&self) -> bool {
        self.scope_scheme == SceneScheme::Cover || self.fall_scheme == SceneScheme::Cover
    }

    /// Whether the player bar shows the visualizer at the start.
    pub fn starts_in_cover(&self) -> bool {
        match self.on_start.as_str() {
            "cover" => false,
            "visualizer" => true,
            _ => self.in_cover,
        }
    }
}

#[cfg(target_arch = "wasm32")]
fn storage() -> Option<web_sys::Storage> {
    web_sys::window()?.local_storage().ok()?
}

#[cfg(target_arch = "wasm32")]
fn load<T: for<'de> Deserialize<'de> + Default>(key: &str) -> T {
    storage()
        .and_then(|s| s.get_item(key).ok().flatten())
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default()
}

/// Keep `text` under `key`; false if the browser refuses (its storage is full).
#[cfg(target_arch = "wasm32")]
fn keep(key: &str, text: &str) -> bool {
    storage().is_some_and(|s| s.set_item(key, text).is_ok())
}

#[cfg(target_arch = "wasm32")]
fn save<T: Serialize>(key: &str, v: &T) -> bool {
    serde_json::to_string(v).is_ok_and(|t| keep(key, &t))
}

#[cfg(target_arch = "wasm32")]
impl Profiles {
    pub fn load() -> Self {
        load(PROFILES)
    }
    pub fn save(&self) -> bool {
        save(PROFILES, self)
    }
}

#[cfg(target_arch = "wasm32")]
impl Settings {
    pub fn load() -> Self {
        load(SETTINGS)
    }
    pub fn save(&self) -> bool {
        save(SETTINGS, self)
    }
}

#[cfg(target_arch = "wasm32")]
impl VisPrefs {
    pub fn load() -> Self {
        load(VISUALIZER)
    }
    pub fn save(&self) -> bool {
        save(VISUALIZER, self)
    }
}

/// The preset library as the browser keeps it.
#[cfg(target_arch = "wasm32")]
pub fn load_library() -> PresetLibrary {
    storage()
        .and_then(|s| s.get_item(LIBRARY).ok().flatten())
        .map(|t| PresetLibrary::from_json(&t))
        .unwrap_or_default()
}

#[cfg(target_arch = "wasm32")]
pub fn save_library(library: &PresetLibrary) -> bool {
    keep(LIBRARY, &library.to_json())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn visualizer_settings_as_the_visualizer_takes_them() {
        let mut p: VisPrefs =
            serde_json::from_str("{\"fps\":60,\"delay_ms\":9000}").expect("prefs");
        assert_eq!((p.fps, p.seconds, p.on_start.as_str()), (60, 30, "last"));
        p.fall_scheme = SceneScheme::Cover;
        let s = p.settings(None);
        assert_eq!(
            (s.delay_ms, s.transition_seconds),
            (MAX_PICTURE_DELAY_MS, 2.5)
        );
        assert_eq!(s.waterfall.scheme, Scheme::Gray);
        let s = p.settings(Some(([1, 2, 3], [4, 5, 6])));
        assert_eq!(
            s.waterfall.scheme,
            Scheme::Cover {
                dark: [1, 2, 3],
                bright: [4, 5, 6]
            }
        );
        assert!(p.uses_cover() && !p.starts_in_cover());
        p.on_start = "visualizer".into();
        assert!(p.starts_in_cover());
    }

    #[test]
    fn profiles_keep_no_password() {
        let p = Profile::new("music.example.org/", "me", "secret", "", false);
        assert_eq!(p.url, "https://music.example.org");
        assert_eq!(p.name, "music.example.org");
        let json = serde_json::to_string(&p).expect("json");
        assert!(!json.contains("secret"), "{json}");
        match p.auth() {
            Auth::SaltedToken {
                username,
                token,
                salt,
            } => {
                assert_eq!(username, "me");
                assert_eq!(token, infrasonic_subsonic::token("secret", &salt));
            }
            a => panic!("{a:?}"),
        }
        let k = Profile::new("http://h:4533", "me", "", "KEY", false);
        assert_eq!(k.auth(), Auth::ApiKey { key: "KEY".into() });
    }

    #[test]
    fn only_web_links() {
        assert_eq!(
            web_link(" https://music.example.org/share/x ").as_deref(),
            Some("https://music.example.org/share/x")
        );
        assert!(web_link("http://radio.example.org").is_some());
        for bad in [
            "javascript:alert(1)",
            "JavaScript:alert(1)",
            " javascript:alert(1)",
            "data:text/html,<script>alert(1)</script>",
            "httpjavascript:alert(1)",
            "/relative",
            "",
        ] {
            assert_eq!(web_link(bad), None, "{bad}");
        }
    }

    #[test]
    fn activating_moves_a_profile_first() {
        let mut ps = Profiles::default();
        let a = Profile::new("a", "u", "p", "", false);
        let b = Profile::new("b", "u", "p", "", false);
        ps.activate(a.clone());
        ps.activate(b.clone());
        ps.activate(a.clone());
        assert_eq!(ps.list.len(), 2);
        assert_eq!(ps.current().map(|p| p.name.as_str()), Some("a"));
        ps.remove(&a.key());
        assert_eq!(ps.current(), Some(&b));
        let s: Settings = serde_json::from_str("{\"theme\":\"dark\"}").expect("settings");
        assert_eq!(s.theme, "dark");
        assert_eq!(s.volume, 80);
    }
}
