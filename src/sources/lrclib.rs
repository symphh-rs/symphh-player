//! LRCLIB (lrclib.net): a free, open lyrics database. Used as a fallback when
//! a track's own source has no lyrics, if the user allows online lookups.
//! Only the track's title, artist, album and length are sent.

use std::time::Duration;

use serde::Deserialize;

use super::subsonic::encode;

const BASE: &str = "https://lrclib.net/api";

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Entry {
    #[serde(default)]
    instrumental: bool,
    synced_lyrics: Option<String>,
    plain_lyrics: Option<String>,
    duration: Option<f32>,
}

impl Entry {
    /// Timed lyrics when there are any, else plain ones.
    fn text(self) -> Option<String> {
        if self.instrumental {
            return None;
        }
        [self.synced_lyrics, self.plain_lyrics].into_iter().flatten().find(|t| !t.trim().is_empty())
    }
}

fn get(url: &str) -> Option<String> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(15)))
        .user_agent(concat!("symphh/", env!("CARGO_PKG_VERSION")))
        .build()
        .into();
    agent.get(url).call().ok()?.body_mut().read_to_string().ok()
}

/// Best match among search results: the one closest in length to the track.
fn pick(entries: Vec<Entry>, secs: u32) -> Option<String> {
    let mut candidates: Vec<Entry> = entries
        .into_iter()
        .filter(|e| !e.instrumental && (e.synced_lyrics.is_some() || e.plain_lyrics.is_some()))
        .collect();
    let distance = |e: &Entry| e.duration.map(|d| (d - secs as f32).abs()).unwrap_or(f32::MAX);
    candidates.sort_by(|a, b| {
        // Timed lyrics first, then the closest length.
        (a.synced_lyrics.is_none(), distance(a))
            .partial_cmp(&(b.synced_lyrics.is_none(), distance(b)))
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    let best = candidates.into_iter().next()?;
    // A very different length is most likely another recording.
    if secs > 0 && best.duration.is_some_and(|d| (d - secs as f32).abs() > 10.) {
        return None;
    }
    best.text()
}

/// Look a track up: first an exact match, then a search.
pub fn lyrics(title: &str, artist: &str, album: &str, secs: u32) -> Option<String> {
    if title.trim().is_empty() || artist.trim().is_empty() {
        return None;
    }
    let exact = format!(
        "{BASE}/get?track_name={}&artist_name={}&album_name={}&duration={secs}",
        encode(title),
        encode(artist),
        encode(album),
    );
    if let Some(text) = get(&exact).and_then(|body| serde_json::from_str::<Entry>(&body).ok()).and_then(Entry::text)
    {
        return Some(text);
    }
    let search = format!("{BASE}/search?track_name={}&artist_name={}", encode(title), encode(artist));
    let entries: Vec<Entry> = serde_json::from_str(&get(&search)?).ok()?;
    pick(entries, secs)
}

/// English-language lyrics for a track, if the database has a version of it
/// in English with about the same length. Returns candidates, best first.
pub fn english_versions(title: &str, artist: &str, secs: u32) -> Vec<String> {
    if title.trim().is_empty() {
        return Vec::new();
    }
    let search = format!("{BASE}/search?track_name={}&artist_name={}", encode(title), encode(artist));
    let Some(body) = get(&search) else { return Vec::new() };
    english_among(&body, secs)
}

/// The English entries in a search reply, timed ones first.
fn english_among(body: &str, secs: u32) -> Vec<String> {
    let Ok(entries) = serde_json::from_str::<Vec<Entry>>(body) else { return Vec::new() };
    let mut found: Vec<(bool, String)> = entries
        .into_iter()
        .filter(|e| secs == 0 || e.duration.is_none_or(|d| (d - secs as f32).abs() <= 5.))
        .filter_map(|e| {
            let timed = e.synced_lyrics.is_some();
            Some((timed, e.text()?))
        })
        .filter(|(_, text)| {
            let lines: Vec<String> =
                crate::library::parse_lyrics(text).into_iter().map(|l| l.text).filter(|t| !t.is_empty()).collect();
            // English means the language check finds nothing to translate.
            lines.len() >= 4 && super::translate::source_language(&lines, false).is_none()
        })
        .collect();
    found.sort_by_key(|(timed, _)| !timed);
    found.into_iter().map(|(_, text)| text).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prefers_timed_lyrics_of_the_right_length() {
        let json = r#"[
            {"duration": 200, "plainLyrics": "plain", "syncedLyrics": null},
            {"duration": 260, "plainLyrics": "p", "syncedLyrics": "[00:01.00]other cut"},
            {"duration": 201, "plainLyrics": "p", "syncedLyrics": "[00:01.00]right"},
            {"duration": 200, "instrumental": true}
        ]"#;
        let entries: Vec<Entry> = serde_json::from_str(json).unwrap();
        assert_eq!(pick(entries, 200).as_deref(), Some("[00:01.00]right"));
    }

    #[test]
    fn rejects_a_recording_of_a_different_length() {
        let entries: Vec<Entry> =
            serde_json::from_str(r#"[{"duration": 400, "plainLyrics": "long live version"}]"#).unwrap();
        assert_eq!(pick(entries, 200), None);
        assert_eq!(pick(Vec::new(), 200), None);
    }

    #[test]
    fn finds_only_english_versions_of_the_right_length() {
        let english = "I walk alone tonight\\nAnd you are in my mind\\nWe never said goodbye\\nSo I will wait for you";
        let finnish = "Olin kurja kulkemassa\\nVillinä vaeltamassa\\nNäin mä pahan painajaisen\\nVellon vanhan vainajaisen";
        let body = format!(
            r#"[{{"duration":154,"plainLyrics":"{finnish}"}},
                {{"duration":155,"plainLyrics":"{english}"}},
                {{"duration":300,"plainLyrics":"{english}"}}]"#
        );
        let found = english_among(&body, 154);
        assert_eq!(found.len(), 1);
        assert!(found[0].starts_with("I walk alone"));
        assert!(english_among("oops", 154).is_empty());
    }

    #[test]
    fn instrumental_has_no_text() {
        let entry: Entry = serde_json::from_str(r#"{"instrumental": true, "plainLyrics": "x"}"#).unwrap();
        assert_eq!(entry.text(), None);
    }
}
