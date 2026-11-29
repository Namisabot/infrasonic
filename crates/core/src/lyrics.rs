// SPDX-License-Identifier: GPL-3.0-only
//! Lyrics of a song as every player shows them: the server's synchronised lyrics (OpenSubsonic
//! `songLyrics`) where it has some, otherwise its plain ones (`getLyrics`), which follow the song
//! too if they are LRC (`[01:23.45]A line`). Times are in milliseconds with the offset applied: a
//! positive offset shows the lines sooner, as the OpenSubsonic API says.

use infrasonic_subsonic::{Client, Error, StructuredLyrics};

/// One line; `start_ms` is set for synchronised lyrics.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Line {
    pub start_ms: Option<i64>,
    pub text: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Lyrics {
    pub synced: bool,
    /// The language, if the server names one.
    pub lang: Option<String>,
    pub lines: Vec<Line>,
}

/// The lyrics of song `id` by `artist` titled `title`, if the server has some.
pub async fn fetch(
    c: &Client,
    id: &str,
    artist: &str,
    title: &str,
) -> Result<Option<Lyrics>, Error> {
    if c.supports("songLyrics") {
        match c.get_lyrics_by_song_id(id).await {
            Ok(list) => {
                if let Some(l) = Lyrics::best(&list) {
                    return Ok(Some(l));
                }
            }
            Err(e) => tracing::debug!("getLyricsBySongId: {e}"),
        }
    }
    if artist.is_empty() || title.is_empty() {
        return Ok(None);
    }
    Ok(Lyrics::from_text(&c.get_lyrics(artist, title).await?.value))
}

impl Lyrics {
    /// Of the server's lyrics, synchronised ones if it has some, else the first with lines.
    pub fn best(list: &[StructuredLyrics]) -> Option<Self> {
        list.iter()
            .find(|l| l.synced && !l.line.is_empty())
            .or_else(|| list.iter().find(|l| !l.line.is_empty()))
            .map(Self::from)
    }

    /// Plain lyrics: synchronised if they are LRC, line by line otherwise; none if empty.
    pub fn from_text(text: &str) -> Option<Self> {
        let text = text.trim();
        if let Some(lines) = parse_lrc(text) {
            return Some(Self {
                synced: true,
                lang: None,
                lines,
            });
        }
        (!text.is_empty()).then(|| Self {
            synced: false,
            lang: None,
            lines: text
                .lines()
                .map(|t| Line {
                    start_ms: None,
                    text: t.trim_end().to_owned(),
                })
                .collect(),
        })
    }

    /// The line sung at `ms` into the song, for synchronised lyrics.
    pub fn line_at(&self, ms: i64) -> Option<usize> {
        if !self.synced {
            return None;
        }
        self.lines
            .iter()
            .rposition(|l| l.start_ms.is_some_and(|s| s <= ms))
    }
}

impl From<&StructuredLyrics> for Lyrics {
    fn from(l: &StructuredLyrics) -> Self {
        let offset = l.offset.unwrap_or(0);
        Self {
            synced: l.synced,
            lang: Some(l.lang.clone()).filter(|s| !s.is_empty() && s != "xxx"),
            lines: l
                .line
                .iter()
                .map(|x| Line {
                    start_ms: x
                        .start
                        .filter(|_| l.synced)
                        .map(|s| s.saturating_sub(offset).max(0)),
                    text: x.value.clone(),
                })
                .collect(),
        }
    }
}

/// LRC lyrics: `[mm:ss.xx]` time tags, several per line allowed, and `[offset:±ms]`. The lines
/// sorted by time, or none if the text has no time tags.
pub fn parse_lrc(text: &str) -> Option<Vec<Line>> {
    let mut offset: i64 = 0;
    let mut lines = Vec::new();
    for raw in text.lines() {
        let mut rest = raw.trim();
        let mut times = Vec::new();
        while let Some(tag) = rest.strip_prefix('[') {
            let Some(end) = tag.find(']') else { break };
            let inner = &tag[..end];
            if let Some(ms) = time(inner) {
                times.push(ms);
            } else if let Some(v) = inner.strip_prefix("offset:") {
                offset = v.trim().parse().unwrap_or(0);
            }
            rest = tag[end + 1..].trim_start();
        }
        for t in times {
            lines.push((t, rest.to_string()));
        }
    }
    if lines.is_empty() {
        return None;
    }
    lines.sort_by_key(|(t, _)| *t);
    Some(
        lines
            .into_iter()
            .map(|(t, text)| Line {
                start_ms: Some(t.saturating_sub(offset).max(0)),
                text,
            })
            .collect(),
    )
}

/// `mm:ss`, `mm:ss.x`, `mm:ss.xx`, `mm:ss.xxx` (also with `:` before the fraction).
fn time(s: &str) -> Option<i64> {
    let (min, sec) = s.split_once(':')?;
    let min: i64 = min.trim().parse().ok()?;
    let (whole, frac) = match sec.find(['.', ':']) {
        Some(i) => (&sec[..i], &sec[i + 1..]),
        None => (sec, ""),
    };
    let whole: i64 = whole.parse().ok()?;
    if whole >= 60 || !frac.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    let frac_ms = match frac.len() {
        0 => 0,
        1 => frac.parse::<i64>().ok()? * 100,
        2 => frac.parse::<i64>().ok()? * 10,
        _ => frac[..3].parse::<i64>().ok()?,
    };
    // Minutes from the server can be any number: no overflow, the tag is not a time then.
    min.checked_mul(60)?
        .checked_add(whole)?
        .checked_mul(1000)?
        .checked_add(frac_ms)
}

#[cfg(test)]
mod tests {
    use infrasonic_subsonic::LyricsLine;

    use super::*;

    fn synced(lines: &[(i64, &str)], offset: Option<i64>) -> StructuredLyrics {
        StructuredLyrics {
            lang: "eng".into(),
            synced: true,
            line: lines
                .iter()
                .map(|(s, v)| LyricsLine {
                    start: Some(*s),
                    value: (*v).into(),
                })
                .collect(),
            offset,
            ..Default::default()
        }
    }

    #[test]
    fn a_positive_offset_shows_the_lines_sooner() {
        let l = Lyrics::from(&synced(&[(200, "first"), (3000, "second")], Some(500)));
        let starts: Vec<_> = l.lines.iter().map(|x| x.start_ms).collect();
        assert_eq!(starts, [Some(0), Some(2500)]);
        assert_eq!(l.lang.as_deref(), Some("eng"));
        let late = Lyrics::from(&synced(&[(200, "first")], Some(i64::MIN)));
        assert_eq!(late.lines[0].start_ms, Some(i64::MAX), "no overflow");
        let plain = Lyrics::from(&StructuredLyrics {
            synced: false,
            ..synced(&[(200, "first")], None)
        });
        assert!(plain.lines.iter().all(|x| x.start_ms.is_none()));
    }

    #[test]
    fn synchronised_lyrics_with_lines_come_first() {
        let empty = synced(&[], None);
        let plain = StructuredLyrics {
            synced: false,
            ..synced(&[(0, "plain")], None)
        };
        let timed = synced(&[(0, "timed")], None);
        let best = |list: &[StructuredLyrics]| Lyrics::best(list).map(|l| l.lines[0].text.clone());
        assert_eq!(
            best(&[empty.clone(), plain.clone()]).as_deref(),
            Some("plain")
        );
        assert_eq!(best(&[plain, timed]).as_deref(), Some("timed"));
        assert_eq!(best(&[empty]), None);
    }

    #[test]
    fn the_line_sung_now() {
        let l = Lyrics::from(&synced(&[(500, "a"), (2000, "b"), (4000, "c")], None));
        assert_eq!(l.line_at(0), None);
        assert_eq!(l.line_at(1000), Some(0));
        assert_eq!(l.line_at(2000), Some(1));
        assert_eq!(l.line_at(99_000), Some(2));
        let plain = Lyrics { synced: false, ..l };
        assert_eq!(plain.line_at(3000), None);
    }

    #[test]
    fn plain_lyrics_follow_the_song_if_they_are_lrc() {
        let text = "[ar:Someone]\n[ti:Song]\n[offset:+500]\n\n[00:12.30]First\n[00:05.5][01:00.123]Twice\n[00:20]\n[01:02:50]Colon";
        let l = Lyrics::from_text(text).expect("lrc");
        assert!(l.synced);
        let got: Vec<(Option<i64>, &str)> = l
            .lines
            .iter()
            .map(|x| (x.start_ms, x.text.as_str()))
            .collect();
        assert_eq!(
            got,
            vec![
                (Some(5000), "Twice"),
                (Some(11_800), "First"),
                (Some(19_500), ""),
                (Some(59_623), "Twice"),
                (Some(62_000), "Colon"),
            ]
        );
        let plain = Lyrics::from_text("  Just\nsome [words] here  \n").expect("plain");
        assert!(!plain.synced);
        assert_eq!(plain.lines.len(), 2);
        assert_eq!(Lyrics::from_text(" \n "), None);
        assert!(parse_lrc("[99:99]x").is_none());
    }

    #[test]
    fn huge_times_and_offsets_do_not_overflow() {
        assert!(parse_lrc("[99999999999999999:00]x").is_none());
        let l = parse_lrc("[offset:-9223372036854775808]\n[00:01]x\n[153722867280912930:00]y")
            .expect("lrc");
        assert_eq!(l.len(), 1);
        assert_eq!(l[0].start_ms, Some(i64::MAX));
        let early = parse_lrc("[offset:9223372036854775807]\n[00:01]x").expect("lrc");
        assert_eq!(early[0].start_ms, Some(0));
    }
}
