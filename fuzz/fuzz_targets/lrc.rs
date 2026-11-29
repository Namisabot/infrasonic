// SPDX-License-Identifier: GPL-3.0-only
//! LRC lyrics as a server sends them to the Android app (`crates/ffi/src/lrc.rs`): no panics,
//! no overflow, and the lines come out sorted by time.
#![no_main]

use libfuzzer_sys::fuzz_target;

// The parser stands on its own, so the target need not build the app's bridge.
#[path = "../../crates/ffi/src/lrc.rs"]
mod lrc;

/// What the parser fills in, as in `crates/ffi/src/types.rs`.
mod types {
    pub struct LyricsLine {
        pub start_ms: Option<i64>,
        #[allow(dead_code)]
        pub text: String,
    }
}

fuzz_target!(|data: &[u8]| {
    let Ok(text) = std::str::from_utf8(data) else {
        return;
    };
    if let Some(lines) = lrc::parse(text) {
        let times: Vec<i64> = lines.iter().filter_map(|l| l.start_ms).collect();
        assert_eq!(times.len(), lines.len(), "every line has its time");
        assert!(times.iter().all(|t| *t >= 0));
        assert!(times.windows(2).all(|w| w[0] <= w[1]), "sorted");
    }
});
