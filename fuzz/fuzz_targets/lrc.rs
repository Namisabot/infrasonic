// SPDX-License-Identifier: GPL-3.0-only
//! LRC lyrics as a server sends them (`crates/core/src/lyrics.rs`): no panics, no overflow, and
//! the lines come out sorted by time.
#![no_main]

use infrasonic_core::lyrics::parse_lrc;
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let Ok(text) = std::str::from_utf8(data) else {
        return;
    };
    if let Some(lines) = parse_lrc(text) {
        let times: Vec<i64> = lines.iter().filter_map(|l| l.start_ms).collect();
        assert_eq!(times.len(), lines.len(), "every line has its time");
        assert!(times.iter().all(|t| *t >= 0));
        assert!(times.windows(2).all(|w| w[0] <= w[1]), "sorted");
    }
});
