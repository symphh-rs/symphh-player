//! LRCLIB (lrclib.net): a free, open lyrics database. Used as a fallback when
//! a track's own source has no lyrics, if the user allows online lookups.
//! Only the track's title, artist, album and length are sent.

use std::time::Duration;

use anyhow::{Context as _, Result};
use serde::Deserialize;

use super::subsonic::encode;
use crate::library::{fold, parse_lyrics, runs_past, words};

const BASE: &str = "https://lrclib.net/api";

#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Entry {
    track_name: Option<String>,
    artist_name: Option<String>,
    #[serde(default)]
    instrumental: bool,
    synced_lyrics: Option<String>,
    plain_lyrics: Option<String>,
    duration: Option<f32>,
}

impl Entry {
    fn title(&self) -> &str {
        self.track_name.as_deref().unwrap_or_default()
    }

    /// Timed lyrics when there are any, else plain ones.
    fn text(self) -> Option<String> {
        if self.instrumental {
            return None;
        }
        [self.synced_lyrics, self.plain_lyrics].into_iter().flatten().find(|t| !t.trim().is_empty())
    }
}

/// What a title or album says when the song has been slowed down or sped up.
const CHANGED_SPEED: [&str; 6] = ["slowed", "sped up", "spedup", "speed up", "nightcore", "daycore"];

/// Whether a title or an album's name says that the speed was changed.
pub fn changed_speed(name: &str) -> bool {
    let name = format!(" {} ", fold(name));
    CHANGED_SPEED.iter().any(|mark| name.contains(&format!(" {mark} ")))
}

/// Tells a recording's own line times from another version's. People file one
/// version's lyrics under another, and an entry's length does not show it.
struct Recording {
    secs: u32,
    /// Whether its title says that the speed was changed.
    changed: bool,
    /// Every version LRCLIB has under the plain title. Only looked up when
    /// the title or album says that the speed was changed.
    versions: Vec<Entry>,
}

impl Recording {
    fn new(
        title: &str,
        artist: &str,
        album: &str,
        secs: u32,
        fetch: impl Fn(&str) -> Result<Option<String>>,
    ) -> Result<Self> {
        let changed = changed_speed(title);
        let mut versions = Vec::new();
        // The shortest name finds the most.
        if secs > 0
            && (changed || changed_speed(album))
            && let Some(artist) = main_artists(artist).last()
            && let Some(body) = fetch(&search_url(bare(title), artist))?
        {
            versions = serde_json::from_str(&body).context("reading LRCLIB's reply")?;
        }
        Ok(Self { secs, changed, versions })
    }

    /// Whether an entry's line times belong to another version.
    fn mistimed(&self, entry: &Entry) -> bool {
        let Some(text) = entry.synced_lyrics.as_deref() else { return false };
        runs_past(text, self.secs) || self.at_normal_speed(text)
    }

    /// Whether these are the times of the song at its normal speed: those are
    /// filed under its plain title at other lengths, and at least as often as
    /// under this title at this length.
    fn at_normal_speed(&self, text: &str) -> bool {
        let (mut here, mut elsewhere) = (0, 0);
        for entry in &self.versions {
            let (Some(times), Some(length)) = (entry.synced_lyrics.as_deref(), entry.duration) else { continue };
            if !same_times(times, text) {
                continue;
            }
            // Closer than any change of speed worth making.
            let near = (length - self.secs as f32).abs() <= self.secs as f32 * 0.04;
            let changed = changed_speed(entry.title());
            here += u32::from(near && changed == self.changed);
            elsewhere += u32::from(!near && !changed);
        }
        elsewhere > 0 && elsewhere >= here
    }

    /// The entry with only its words left when its line times are wrong.
    fn check(&self, mut entry: Entry) -> Entry {
        if self.mistimed(&entry) {
            entry.plain_lyrics = entry.synced_lyrics.take().map(|text| words(&text));
        }
        entry
    }
}

/// Whether two timed lyrics have their lines at the same times. Copies are
/// often shifted by a fraction of a second.
fn same_times(a: &str, b: &str) -> bool {
    let times = |text: &str| -> Vec<f32> {
        parse_lyrics(text).into_iter().filter(|line| !line.text.is_empty()).filter_map(|line| line.at).collect()
    };
    let (a, b) = (times(a), times(b));
    a.len() == b.len() && a.iter().zip(&b).all(|(a, b)| (a - b).abs() <= 0.5)
}

/// The reply to a request, or `None` when the database has no such song.
fn get(url: &str) -> Result<Option<String>> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(15)))
        .user_agent(concat!("symphh/", env!("CARGO_PKG_VERSION")))
        .build()
        .into();
    match agent.get(url).call() {
        Ok(mut reply) => Ok(Some(reply.body_mut().read_to_string().context("reading LRCLIB's reply")?)),
        Err(ureq::Error::StatusCode(404)) => Ok(None),
        Err(err) => Err(err).context("asking LRCLIB"),
    }
}

/// Where a guest credit ("feat. Someone") starts in a name, bracket included.
fn guest_at(name: &str) -> Option<usize> {
    // Changing only ASCII letters keeps every position the same.
    let lower = name.to_ascii_lowercase();
    lower.char_indices().map(|(at, _)| at).find(|&at| {
        let Some(rest) = lower[at..].strip_prefix([' ', '(', '[']) else { return false };
        let word = rest.split([' ', '.']).next().unwrap_or_default();
        word.len() < rest.len() && matches!(word, "feat" | "ft" | "featuring")
    })
}

/// A title without its guest credit: "Song (feat. Someone) (Remix)" is "Song (Remix)".
pub(super) fn without_guest(title: &str) -> String {
    let Some(start) = guest_at(title) else { return title.trim().to_string() };
    let (before, credit) = title.split_at(start);
    let after = if credit.starts_with(['(', '[']) {
        credit.find([')', ']']).map_or("", |end| &credit[end + 1..])
    } else {
        credit.find(['(', '[']).map_or("", |next| &credit[next..])
    };
    format!("{} {}", before.trim(), after.trim()).trim().to_string()
}

/// A title without anything in brackets or after a dash: "Song (Theme from
/// a Film)" and "Song - Remastered" are both "Song".
pub(super) fn bare(title: &str) -> &str {
    let end = [title.find(['(', '[']), title.find(" - ")].into_iter().flatten().min();
    title[..end.unwrap_or(title.len())].trim()
}

/// What splits a list of artists. Some names contain these too ("AC/DC"), so
/// a name is always tried whole first.
const BETWEEN_ARTISTS: [&str; 8] = [";", ",", "/", "&", " x ", " X ", "×", "•"];

/// The names to look a track up under, likeliest first. Servers join everyone
/// credited, songwriters included, into one long text ("A feat. B • C • D"),
/// which matches nothing; the song is filed under whoever comes first.
pub(super) fn main_artists(credit: &str) -> Vec<String> {
    let first = credit.split(" • ").next().unwrap_or(credit);
    let lead = first[..guest_at(first).unwrap_or(first.len())].trim();
    let before = |separators: &[&str]| {
        let end = separators.iter().filter_map(|s| lead.find(s)).min();
        lead[..end.unwrap_or(lead.len())].trim().to_string()
    };
    let mut names: Vec<String> = Vec::new();
    for name in [lead.to_string(), before(&BETWEEN_ARTISTS[..3]), before(&BETWEEN_ARTISTS)] {
        if !name.is_empty() && !names.contains(&name) {
            names.push(name);
        }
    }
    names
}

/// The lead artist and guests, when a track names any ("A feat. B & C", or a
/// guest in its title); empty when it doesn't. Whoever follows a bullet is
/// left out: that is often a songwriter, whom LRCLIB doesn't list.
fn with_guests(title: &str, credit: &str) -> Vec<String> {
    let first = credit.split(" • ").next().unwrap_or(credit);
    let mut names: Vec<String> = Vec::new();
    let mut guests = false;
    for (text, is_title) in [(first, false), (title, true)] {
        let start = guest_at(text);
        if !is_title {
            names.push(text[..start.unwrap_or(text.len())].trim().to_string());
        }
        let Some(start) = start else { continue };
        // Past the bracket or space, then past the word itself.
        let listed = text[start + 1..].split_once([' ', '.']).map_or("", |(_, listed)| listed);
        let listed = listed.trim_start_matches(['.', ' ']);
        let listed = &listed[..listed.find(['(', ')', '[', ']']).unwrap_or(listed.len())];
        let mut each = vec![listed];
        for separator in BETWEEN_ARTISTS {
            each = each.into_iter().flat_map(|part| part.split(separator)).collect();
        }
        for name in each.into_iter().map(str::trim).filter(|name| !name.is_empty()) {
            guests = true;
            if !names.iter().any(|known| same(known, name)) {
                names.push(name.to_string());
            }
        }
    }
    if guests { names } else { Vec::new() }
}

/// Whether a track names guests, so that lyrics looked up by its lead artist
/// alone may be another version's.
pub fn names_guests(title: &str, artist: &str) -> bool {
    !with_guests(title, artist).is_empty()
}

/// Whether two names are the same but for case, accents, spaces and punctuation.
pub(super) fn same(a: &str, b: &str) -> bool {
    let plain = |name: &str| match fold(name).replace(' ', "") {
        // Nothing but punctuation, such as "!!!".
        folded if folded.is_empty() => name.trim().to_string(),
        folded => folded,
    };
    plain(a) == plain(b)
}

/// Whether `artist` is one of those credited in `credit`.
pub(super) fn credits(credit: &str, artist: &str) -> bool {
    let mut parts = vec![credit.to_string()];
    let mut rest = credit;
    while let Some(at) = guest_at(rest) {
        parts.push(rest[..at].to_string());
        // Past the bracket or space, then past the word itself.
        rest = rest[at + 1..].split_once([' ', '.']).map_or("", |(_, guests)| guests);
        parts.push(rest.to_string());
    }
    for separator in BETWEEN_ARTISTS.into_iter().chain(["(", ")", "[", "]"]) {
        let split: Vec<String> = parts.iter().flat_map(|p| p.split(separator)).map(str::to_string).collect();
        parts.extend(split.into_iter().filter(|p| !p.trim().is_empty()));
        parts.sort();
        parts.dedup();
    }
    parts.iter().any(|part| same(part, artist))
}

/// Whether lyrics are written in a script other than Latin. Some English
/// lines among them don't change that.
pub(super) fn in_original_script(text: &str) -> bool {
    let letters = || text.chars().filter(|c| c.is_alphabetic());
    letters().filter(|&c| c as u32 >= 0x250).count() * 10 > letters().count()
}

/// Whether lyrics might be a romanised copy: in Latin letters, and not
/// clearly English. Spanish and the like can't be told apart from one here.
pub fn may_be_romanised(text: &str) -> bool {
    !in_original_script(text) && !is_english(text)
}

fn is_english(text: &str) -> bool {
    let lines: Vec<String> = crate::library::parse_lyrics(text).into_iter().map(|l| l.text).collect();
    super::translate::is_clearly_english(&lines)
}

/// The best match among versions of one song, in its original script when
/// the first choice may be a romanised copy. At least half the versions have
/// to be in that script: one alone among many is somebody's translation.
fn best(entries: Vec<Entry>, recording: &Recording) -> Option<String> {
    let secs = recording.secs;
    let fitting: Vec<Entry> = entries.into_iter().filter(|e| fits(e, secs)).map(|e| recording.check(e)).collect();
    let first = pick(fitting.clone(), secs)?;
    if !may_be_romanised(&first) {
        return Some(first);
    }
    let all = fitting.len();
    let originals: Vec<Entry> =
        fitting.into_iter().filter(|e| e.clone().text().is_some_and(|t| in_original_script(&t))).collect();
    if originals.len() * 2 < all {
        return Some(first);
    }
    Some(pick(originals, secs).filter(|original| keeps_timing(&first, original)).unwrap_or(first))
}

/// Whether going from one version to another does not lose the line times.
fn keeps_timing(from: &str, to: &str) -> bool {
    super::is_timed(to) || !super::is_timed(from)
}

/// Whether a search result has lyrics, for a recording of about this length.
/// A very different length is most likely another recording.
fn fits(entry: &Entry, secs: u32) -> bool {
    !entry.instrumental
        && (entry.synced_lyrics.is_some() || entry.plain_lyrics.is_some())
        && (secs == 0 || entry.duration.is_none_or(|d| (d - secs as f32).abs() <= 10.))
}

/// Best match among search results: the one closest in length to the track.
fn pick(entries: Vec<Entry>, secs: u32) -> Option<String> {
    let mut candidates: Vec<Entry> = entries.into_iter().filter(|e| fits(e, secs)).collect();
    let distance = |e: &Entry| e.duration.map(|d| (d - secs as f32).abs()).unwrap_or(f32::MAX);
    candidates.sort_by(|a, b| {
        // Timed lyrics first, then the closest length.
        (a.synced_lyrics.is_none(), distance(a))
            .partial_cmp(&(b.synced_lyrics.is_none(), distance(b)))
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    candidates.into_iter().next()?.text()
}

/// Look a track up: first an exact match, then a search, then an exact match
/// on any album. `artist` is the whole credit, as the track has it. An error
/// means the database could not be asked, not that it lacks the song.
pub fn lyrics(title: &str, artist: &str, album: &str, secs: u32) -> Result<Option<String>> {
    by_any_name(title, artist, album, secs, get)
}

/// [`look_up`], and when that gives no timed lyrics, again under the title the
/// song has where it comes from.
fn by_any_name(
    title: &str,
    artist: &str,
    album: &str,
    secs: u32,
    fetch: impl Fn(&str) -> Result<Option<String>>,
) -> Result<Option<String>> {
    let found = look_up(title, artist, album, secs, &fetch)?;
    // A song in English has no other title to look under.
    if found.as_deref().is_some_and(|text| super::is_timed(text) || is_english(text)) {
        return Ok(found);
    }
    // LRCLIB has answered, so a refusal here only means no other name.
    let Ok(Some(original)) = super::original::name(title, artist, secs, &fetch) else { return Ok(found) };
    let elsewhere = || {
        let there = look_up(&original.title, &original.artist, album, secs, &fetch)?;
        if there.is_some() || same(&original.artist, artist) {
            return Ok(there);
        }
        look_up(&original.title, artist, album, secs, &fetch)
    };
    let Some(mine) = found else { return elsewhere() };
    // Line times are worth switching for, unless they come romanised.
    let timed = elsewhere().ok().flatten();
    let timed = timed.filter(|t| super::is_timed(t) && (in_original_script(t) || !in_original_script(&mine)));
    Ok(Some(timed.unwrap_or(mine)))
}

/// [`lyrics`], with the request left to `fetch`.
fn look_up(
    title: &str,
    artist: &str,
    album: &str,
    secs: u32,
    fetch: impl Fn(&str) -> Result<Option<String>>,
) -> Result<Option<String>> {
    if title.trim().is_empty() {
        return Ok(None);
    }
    let recording = Recording::new(title, artist, album, secs, &fetch)?;
    // The same song often exists without the guests, just as long but with
    // other words, so a version crediting everyone comes first.
    let everyone = with_everyone(title, artist, &recording, &fetch)?;
    if everyone.as_deref().is_some_and(|text| !may_be_romanised(text)) {
        return Ok(everyone);
    }
    let by_lead = by_lead_artist(title, artist, album, &recording, &fetch);
    let Some(mine) = everyone else { return by_lead };
    // Only the same song in its original script is better.
    let original = by_lead.ok().flatten().filter(|t| in_original_script(t) && keeps_timing(&mine, t));
    Ok(Some(original.unwrap_or(mine)))
}

/// Lyrics of a version that credits every guest the track names.
fn with_everyone(
    title: &str,
    artist: &str,
    recording: &Recording,
    fetch: impl Fn(&str) -> Result<Option<String>>,
) -> Result<Option<String>> {
    let names = with_guests(title, artist);
    if names.is_empty() {
        return Ok(None);
    }
    let short_title = without_guest(title);
    let Some(body) = fetch(&search_url(&short_title, &names.join(" ")))? else { return Ok(None) };
    let entries: Vec<Entry> = serde_json::from_str(&body).context("reading LRCLIB's reply")?;
    let entries = entries
        .into_iter()
        .filter(|e| same(&without_guest(e.title()), &short_title))
        .filter(|e| {
            let credit = e.artist_name.as_deref().unwrap_or_default();
            names.iter().all(|name| credits(credit, name))
        })
        .collect();
    Ok(best(entries, recording))
}

/// Lyrics of a version by the track's lead artist, whoever else is on it.
fn by_lead_artist(
    title: &str,
    artist: &str,
    album: &str,
    recording: &Recording,
    fetch: impl Fn(&str) -> Result<Option<String>>,
) -> Result<Option<String>> {
    let secs = recording.secs;
    let short_title = without_guest(title);
    for artist in main_artists(artist) {
        let any_album = format!(
            "{BASE}/get?track_name={}&artist_name={}&duration={secs}",
            encode(title),
            encode(&artist),
        );
        // It refuses a length outside this range; the search takes none.
        let can_ask = (1..=3600).contains(&secs);
        let reply = if can_ask { fetch(&format!("{any_album}&album_name={}", encode(album)))? } else { None };
        let missed = can_ask && reply.is_none();
        // Lyrics the search may have better ones for: in the original script,
        // or with line times that are this recording's.
        let mut doubtful = None;
        let mut mistimed = false;
        if let Some(body) = reply {
            let entry: Entry = serde_json::from_str(&body).context("reading LRCLIB's reply")?;
            mistimed = recording.mistimed(&entry);
            match recording.check(entry).text() {
                Some(text) if mistimed || may_be_romanised(&text) => doubtful = Some(text),
                Some(text) => return Ok(Some(text)),
                None => {}
            }
        }
        let searched = fetch(&search_url(&short_title, &artist)).and_then(|body| {
            let entries = body.map(|body| serde_json::from_str::<Vec<Entry>>(&body)).transpose();
            Ok(entries.context("reading LRCLIB's reply")?.unwrap_or_default())
        });
        let entries = match (searched, &doubtful) {
            (Ok(entries), _) => entries,
            // What there is already will do.
            (Err(_), Some(_)) => return Ok(doubtful),
            (Err(err), None) => return Err(err),
        };
        // The search finds its words anywhere in a name, so "Love" brings up
        // every song with love in its title. Keep only this song, preferring
        // entries that name it exactly over "Song (Theme from a Film)".
        let (exact, others): (Vec<Entry>, Vec<Entry>) = entries
            .into_iter()
            .filter(|e| credits(e.artist_name.as_deref().unwrap_or_default(), &artist))
            .partition(|e| same(&without_guest(e.title()), &short_title));
        let others = others.into_iter().filter(|e| same(bare(e.title()), &short_title)).collect();
        let found = best(exact, recording).or_else(|| best(others, recording));
        let better = |mine: &str, text: &str| {
            let original = in_original_script(text);
            (original && keeps_timing(mine, text))
                || (mistimed && super::is_timed(text) && (original || !in_original_script(mine)))
        };
        let found = match doubtful {
            Some(mine) => Some(found.filter(|text| better(&mine, text)).unwrap_or(mine)),
            None => found,
        };
        if found.is_some() {
            return Ok(found);
        }
        // It may be filed under another album, and too new for the search.
        if missed && let Some(body) = fetch(&any_album)? {
            let entry: Entry = serde_json::from_str(&body).context("reading LRCLIB's reply")?;
            if let Some(text) = recording.check(entry).text() {
                return Ok(Some(text));
            }
        }
    }
    Ok(None)
}

fn search_url(title: &str, artist: &str) -> String {
    format!("{BASE}/search?track_name={}&artist_name={}", encode(title), encode(artist))
}

/// English-language lyrics for a track, if the database has a version of it
/// in English with about the same length. Returns candidates, best first.
pub fn english_versions(title: &str, artist: &str, secs: u32) -> Vec<String> {
    english_by(title, artist, secs, get)
}

fn english_by(
    title: &str,
    artist: &str,
    secs: u32,
    fetch: impl Fn(&str) -> Result<Option<String>>,
) -> Vec<String> {
    if title.trim().is_empty() {
        return Vec::new();
    }
    let short_title = without_guest(title);
    let entries = |title: &str, artist: &str| -> Vec<Entry> {
        let body = fetch(&search_url(title, artist)).ok().flatten();
        body.and_then(|body| serde_json::from_str(&body).ok()).unwrap_or_default()
    };
    main_artists(artist)
        .iter()
        .map(|artist| {
            // Translations are filed as "Song (English Translation)". The
            // search gives 20 results at most, which a well-known song fills
            // without them, so they are asked for by that word first.
            let mut labelled = entries(&format!("{short_title} English"), artist);
            labelled.retain(|e| same(bare(e.title()), bare(&short_title)));
            let mut found = english_among(labelled, secs);
            for text in english_among(entries(&short_title, artist), secs) {
                if !found.contains(&text) {
                    found.push(text);
                }
            }
            found
        })
        .find(|found| !found.is_empty())
        .unwrap_or_default()
}

/// The English entries among search results, timed ones first.
fn english_among(entries: Vec<Entry>, secs: u32) -> Vec<String> {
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
        let finnish = "Talo seisoo mäen päällä\\nKissa nukkuu portahalla\\nAurinko jo laskee hiljaa\\nLapset juoksee rantaan päin";
        let body = format!(
            r#"[{{"duration":154,"plainLyrics":"{finnish}"}},
                {{"duration":155,"plainLyrics":"{english}"}},
                {{"duration":300,"plainLyrics":"{english}"}}]"#
        );
        let found = english_among(serde_json::from_str(&body).unwrap(), 154);
        assert_eq!(found.len(), 1);
        assert!(found[0].starts_with("I walk alone"));
        assert!(english_by("Song", "First", 154, |_| Ok(Some("oops".into()))).is_empty());
    }

    #[test]
    fn instrumental_has_no_text() {
        let entry: Entry = serde_json::from_str(r#"{"instrumental": true, "plainLyrics": "x"}"#).unwrap();
        assert_eq!(entry.text(), None);
    }

    /// A stand-in for LRCLIB: `(title, artist, seconds, lyrics)` rows,
    /// searched the way it does, by words found anywhere in a name.
    fn database(rows: &[(&str, &str, u32, &str)], url: &str) -> Result<Option<String>> {
        let param = |name: &str| {
            let value = url.split(['?', '&']).find_map(|p| p.strip_prefix(name)?.strip_prefix('=')).unwrap();
            let mut bytes = Vec::new();
            let mut rest = value.bytes();
            while let Some(b) = rest.next() {
                bytes.push(if b == b'%' {
                    let hex = [rest.next().unwrap(), rest.next().unwrap()];
                    u8::from_str_radix(std::str::from_utf8(&hex).unwrap(), 16).unwrap()
                } else {
                    b
                });
            }
            String::from_utf8(bytes).unwrap()
        };
        let (title, artist) = (fold(&param("track_name")), fold(&param("artist_name")));
        let has = |name: &str, wanted: &str| wanted.split(' ').all(|w| fold(name).split(' ').any(|n| n == w));
        let json = |(t, a, secs, text): &(&str, &str, u32, &str)| {
            let kind = if crate::sources::is_timed(text) { "syncedLyrics" } else { "plainLyrics" };
            serde_json::json!({"trackName": t, "artistName": a, "duration": secs, kind: text})
        };
        if url.contains("/get?") {
            let secs: u32 = param("duration").parse().unwrap();
            let row = rows.iter().find(|r| fold(r.0) == title && fold(r.1) == artist && r.2.abs_diff(secs) <= 2);
            return Ok(row.map(|r| json(r).to_string()));
        }
        let found: Vec<_> = rows.iter().filter(|r| has(r.0, &title) && has(r.1, &artist)).map(json).collect();
        Ok(Some(serde_json::Value::from(found).to_string()))
    }

    fn found(rows: &[(&str, &str, u32, &str)], title: &str, artist: &str, secs: u32) -> Option<String> {
        look_up(title, artist, "Album", secs, |url| database(rows, url)).unwrap()
    }

    #[test]
    fn finds_songs_credited_to_several_artists() {
        // Navidrome joins everyone credited, writers included, with bullets.
        let long = "Pitbull feat. Chris Brown • Armando C. Perez • Carsten Shack • Sean Hurley";
        for credited in ["Pitbull", "Pitbull feat. Chris Brown", "Pitbull/Chris Brown", "Chris Brown & Pitbull"] {
            let rows = [("International Love", credited, 228, "made up")];
            assert_eq!(found(&rows, "International Love", long, 227).as_deref(), Some("made up"), "{credited}");
        }
        let rows = [("Some Song", "First", 200, "made up")];
        for artist in [
            "First",
            "First • Second",
            "First; Second",
            "First, Second & Third",
            "First/ Second",
            "First & Second",
            "First x Second",
            "First×Second",
            "First ft. Second",
            "First Featuring Second",
            "First (feat. Second)",
        ] {
            assert_eq!(found(&rows, "Some Song", artist, 200).as_deref(), Some("made up"), "{artist}");
        }
    }

    #[test]
    fn prefers_the_version_with_the_same_guests() {
        let rows = [
            ("Song", "First", 210, "without them"),
            ("Song", "First & Second", 210, "one of them"),
            ("Song", "First, Second, Third & FOURTH", 206, "remix"),
            ("Song", "First/Second/Third/Fourth", 211, "everyone"),
        ];
        let find = |title, artist| found(&rows, title, artist, 210);
        assert_eq!(find("Song", "First feat. Second, Third & Fourth • Writer").as_deref(), Some("everyone"));
        assert_eq!(find("Song (feat. Second, Third & Fourth)", "First").as_deref(), Some("everyone"));
        // Nobody else named: the version by the artist alone.
        assert_eq!(find("Song", "First").as_deref(), Some("without them"));
        // No version credits this guest, so the lead artist's will do.
        assert_eq!(find("Song", "First feat. Someone").as_deref(), Some("without them"));
    }

    #[test]
    fn reads_who_the_guests_are() {
        assert_eq!(with_guests("Song", "A feat. B, C & D • Writer"), ["A", "B", "C", "D"]);
        assert_eq!(with_guests("Song (ft. B) [Remix]", "A"), ["A", "B"]);
        assert_eq!(with_guests("Song (feat. B)", "A featuring B"), ["A", "B"]);
        assert!(with_guests("Song", "A • Writer").is_empty());
        assert!(!names_guests("Song", "AC/DC"));
    }

    /// Asks the real service; run with `--ignored`.
    #[test]
    #[ignore]
    fn finds_the_full_ignite() {
        let text = lyrics("Ignite", "K‐391 feat. Alan Walker, Julie Bergan & SeungRi", "Ignite", 210).unwrap().unwrap();
        // The version without the singers has half as many lines.
        assert!(text.lines().count() > 40, "{} lines", text.lines().count());
    }

    #[test]
    fn keeps_names_that_contain_a_separator_whole() {
        for name in ["Fear, and Loathing in Las Vegas", "AC/DC", "Soap&Skin", "Daisy×Daisy", "Daft Punk"] {
            let rows = [("Some Song", name, 200, "made up")];
            assert_eq!(found(&rows, "Some Song", &format!("{name} • Writer"), 200).as_deref(), Some("made up"));
        }
    }

    #[test]
    fn finds_titles_that_name_the_guest() {
        for (ours, theirs) in [
            ("Some Song (feat. Guest)", "Some Song"),
            ("Some Song", "Some Song (feat. Guest)"),
            ("Some Song [ft. Guest] (Remix)", "Some Song (Remix) [feat. Guest]"),
            ("Some Song feat. Guest", "Some Song"),
            ("Some Song", "Some Song (Theme from a Film)"),
        ] {
            let rows = [(theirs, "First", 200, "made up")];
            assert_eq!(found(&rows, ours, "First • Guest", 200).as_deref(), Some("made up"), "{ours} / {theirs}");
        }
    }

    #[test]
    fn rejects_other_songs_that_share_words() {
        let rows = [
            ("International Love", "Pitbull", 200, "another title"),
            ("Love", "Pitbull Terriers", 200, "another artist"),
            ("Love", "Pitbull", 260, "another length"),
        ];
        assert_eq!(found(&rows, "Love", "Pitbull feat. Chris Brown • Writer", 200), None);
        // A writer's own song of the same name is not this one.
        let rows = [("Love", "Writer", 200, "the writer's")];
        assert_eq!(found(&rows, "Love", "Pitbull • Writer", 200), None);
    }

    #[test]
    fn searches_when_the_length_is_one_the_exact_lookup_refuses() {
        let rows = [("Song", "First", 4000, "made up")];
        for secs in [0, 4000] {
            let text = look_up("Song", "First • Second", "Album", secs, |url| {
                anyhow::ensure!(!url.contains("/get?"), "400");
                database(&rows, url)
            });
            assert_eq!(text.unwrap().as_deref(), Some("made up"));
        }
    }

    #[test]
    fn finds_a_song_filed_under_another_album() {
        // The search does not list new songs for a while.
        let entry = r#"{"trackName":"Song","artistName":"First","duration":201,"syncedLyrics":"[00:01.00]made up"}"#;
        let reply = |url: &str| match url.contains("/search?") {
            true => Ok(Some("[]".to_string())),
            false => Ok((!url.contains("album_name=")).then(|| entry.to_string())),
        };
        let text = look_up("Song", "First • Second", "Album", 200, reply).unwrap();
        assert_eq!(text.as_deref(), Some("[00:01.00]made up"));
        // Without a length there is nothing to tell recordings apart by.
        assert_eq!(look_up("Song", "First", "Album", 0, reply).unwrap(), None);
    }

    const ROMANISED: &str = "tooi sora ni hoshi ga hikaru\nboku wa hitori de aruite iku";
    const ORIGINAL: &str = "遠い空に星が光る\n僕は一人で歩いて行く";

    #[test]
    fn prefers_the_original_script_to_a_romanised_copy() {
        // The first row is what the exact lookup gives.
        let rows = [("Song", "First", 200, ROMANISED), ("Song", "First", 201, ORIGINAL)];
        assert_eq!(found(&rows, "Song", "First", 200).as_deref(), Some(ORIGINAL));
        // The same when only the search finds anything.
        let rows = [("Song", "First & Second", 200, ROMANISED), ("Song", "First & Second", 204, ORIGINAL)];
        assert_eq!(found(&rows, "Song", "First", 200).as_deref(), Some(ORIGINAL));
        // Romanised is better than nothing, or than another recording.
        let rows = [("Song", "First", 200, ROMANISED), ("Song", "First", 300, ORIGINAL)];
        assert_eq!(found(&rows, "Song", "First", 200).as_deref(), Some(ROMANISED));
    }

    #[test]
    fn a_lone_translation_does_not_replace_the_original() {
        let spanish = "camino solo por la noche\nbuscando una luz en el cielo";
        let rows =
            [("Song", "First", 200, spanish), ("Song", "First", 201, spanish), ("Song", "First", 200, ORIGINAL)];
        assert_eq!(found(&rows, "Song", "First", 200).as_deref(), Some(spanish));
        let english = "I walk alone in the night\nand you are in my mind";
        let rows = [("Song", "First", 200, english), ("Song", "First", 200, ORIGINAL)];
        assert_eq!(found(&rows, "Song", "First", 200).as_deref(), Some(english));
    }

    #[test]
    fn a_failed_request_is_not_a_missing_song() {
        assert!(look_up("Song", "First", "Album", 200, |_| anyhow::bail!("offline")).is_err());
        assert!(look_up("Song", "First", "Album", 200, |_| Ok(Some("<html>".into()))).is_err());
        assert_eq!(found(&[], "Song", "First", 200), None);
    }

    /// LRCLIB with `rows`, and Apple's catalogue with one song in it.
    fn everywhere(rows: &[(&str, &str, u32, &str)], url: &str) -> Result<Option<String>> {
        if !url.contains("itunes.apple.com") {
            return database(rows, url);
        }
        let (title, artist) = if url.contains("/search?") { ("Falling Star", "Hana") } else { ("流れる星", "花") };
        let song = serde_json::json!({"trackId": 4, "trackName": title, "artistName": artist,
            "trackTimeMillis": 200_400, "primaryGenreName": "J-Pop"});
        Ok(Some(serde_json::json!({ "results": [song] }).to_string()))
    }

    #[test]
    fn finds_a_translated_title_under_its_original_one() {
        let ask = |rows: &[(&str, &str, u32, &str)]| {
            by_any_name("Falling Star", "Hana", "Album", 200, |url| everywhere(rows, url)).unwrap()
        };
        assert_eq!(ask(&[("流れる星", "花", 200, ORIGINAL)]).as_deref(), Some(ORIGINAL));
        // Filed with the artist's name as the file has it.
        assert_eq!(ask(&[("流れる星", "Hana", 200, ORIGINAL)]).as_deref(), Some(ORIGINAL));
        // Someone else's song of that name, and another recording.
        assert_eq!(ask(&[("流れる星", "Taro", 200, ORIGINAL), ("流れる星", "花", 300, ORIGINAL)]), None);
    }

    #[test]
    fn asks_apple_only_when_lrclib_has_no_timed_lyrics() {
        let timed = "[00:01.00]made up";
        let rows = [("Falling Star", "Hana", 200, timed)];
        let found = by_any_name("Falling Star", "Hana", "Album", 200, |url| {
            assert!(!url.contains("apple"), "{url}");
            database(&rows, url)
        });
        assert_eq!(found.unwrap().as_deref(), Some(timed));
        // Apple failing is no worse than Apple not knowing the song.
        let found = by_any_name("Falling Star", "Hana", "Album", 200, |url| match url.contains("apple") {
            true => anyhow::bail!("refused"),
            false => database(&[], url),
        });
        assert_eq!(found.unwrap(), None);
    }

    #[test]
    fn prefers_timed_lyrics_under_the_original_title() {
        let ask = |rows: &[(&str, &str, u32, &str)]| {
            by_any_name("Falling Star", "Hana", "Album", 200, |url| everywhere(rows, url)).unwrap()
        };
        let timed = "[00:01.00]遠い空に星が光る\n[00:05.00]僕は一人で歩いて行く";
        let here = ("Falling Star", "Hana", 200, ORIGINAL);
        assert_eq!(ask(&[here, ("流れる星", "花", 200, timed)]).as_deref(), Some(timed));
        // Nothing gained from another untimed copy, or a romanised one.
        assert_eq!(ask(&[here, ("流れる星", "花", 200, "別の言葉")]).as_deref(), Some(ORIGINAL));
        let romanised = "[00:01.00]tooi sora ni hoshi ga hikaru\n[00:05.00]boku wa hitori de aruite iku";
        assert_eq!(ask(&[here, ("流れる星", "花", 200, romanised)]).as_deref(), Some(ORIGINAL));
        // Failing to look further does not lose what there is.
        let found = by_any_name("Falling Star", "Hana", "Album", 200, |url| match url.contains("%E6") {
            true => anyhow::bail!("offline"),
            false => everywhere(&[here], url),
        });
        assert_eq!(found.unwrap().as_deref(), Some(ORIGINAL));
    }

    /// LRCLIB with one entry for the exact lookup and any number for the search.
    fn timed_reply(exact: Option<&str>, search: &[&str], url: &str) -> Result<Option<String>> {
        let json = |text: &str| {
            serde_json::json!({"trackName": "Song (Short Mix)", "artistName": "First", "duration": 99,
                "syncedLyrics": text, "plainLyrics": ""})
        };
        if url.contains("/get?") {
            return Ok(exact.map(|text| json(text).to_string()));
        }
        Ok(Some(serde_json::Value::from_iter(search.iter().map(|text| json(text))).to_string()))
    }

    #[test]
    fn does_not_trust_times_that_outlast_the_song() {
        // Filed under the short mix, but timed to the full song.
        let copied = "[00:10.00]I walk alone in the night\n[02:00.00]and you are in my mind\n[04:05.79]we never said goodbye";
        let right = "[00:05.00]I walk alone in the night\n[00:40.00]and you are in my mind";
        let find = |exact: Option<&str>, search: &[&str]| {
            look_up("Song (Short Mix)", "First", "Album", 98, |url| timed_reply(exact, search, url)).unwrap()
        };
        let words = "I walk alone in the night\nand you are in my mind\nwe never said goodbye";
        assert_eq!(find(Some(copied), &[]).as_deref(), Some(words));
        assert_eq!(find(None, &[copied]).as_deref(), Some(words));
        // An entry with times that fit is better, wherever it turns up.
        assert_eq!(find(Some(copied), &[copied, right]).as_deref(), Some(right));
        assert_eq!(find(None, &[copied, right]).as_deref(), Some(right));
        assert_eq!(find(Some(right), &[copied]).as_deref(), Some(right));
    }

    /// The same words timed to a song of 100 seconds and to it slowed to 120.
    const NORMAL: &str = "[00:10.00]I walk alone in the night\n[01:20.00]and you are in my mind";
    const SLOWED: &str = "[00:12.00]I walk alone in the night\n[01:36.00]and you are in my mind";
    const WORDS: &str = "I walk alone in the night\nand you are in my mind";

    #[test]
    fn a_slowed_song_does_not_get_the_normal_versions_times() {
        let find = |rows: &[(&str, &str, u32, &str)]| found(rows, "Song (Slowed)", "First", 120);
        let normal = ("Song", "First", 100, NORMAL);
        let copied = ("Song (Slowed)", "First", 120, NORMAL);
        assert_eq!(find(&[normal, copied]).as_deref(), Some(WORDS));
        // Copies are often off by a little.
        let shifted = "[00:09.90]I walk alone in the night\n[01:20.30]and you are in my mind";
        assert_eq!(find(&[normal, ("Song (Slowed)", "First", 120, shifted)]).as_deref(), Some(WORDS));
        // Its own times are better, wherever they turn up.
        let own = ("Song (Slowed)", "First", 121, SLOWED);
        assert_eq!(find(&[normal, copied, own]).as_deref(), Some(SLOWED));
        // They stay its own when somebody files them under another length.
        let elsewhere = ("Song (Slowed)", "First", 90, SLOWED);
        assert_eq!(find(&[normal, own, elsewhere]).as_deref(), Some(SLOWED));
        // Nothing to compare with.
        assert_eq!(find(&[copied]).as_deref(), Some(NORMAL));
    }

    #[test]
    fn an_album_can_say_that_a_song_is_slowed() {
        let rows = [
            ("Song", "First", 100, NORMAL),
            ("Song", "First", 101, NORMAL),
            ("Song", "First", 120, NORMAL),
        ];
        let find = |album: &str, secs: u32| {
            look_up("Song", "First • Second", album, secs, |url| database(&rows, url)).unwrap()
        };
        assert_eq!(find("Song (Sped up + Slowed)", 120).as_deref(), Some(WORDS));
        // The normal version is on such albums too.
        assert_eq!(find("Song (Sped up + Slowed)", 100).as_deref(), Some(NORMAL));
        // Elsewhere, a longer version may just end later.
        assert_eq!(find("Album", 120).as_deref(), Some(NORMAL));
    }

    #[test]
    fn finds_a_labelled_translation_the_search_leaves_out() {
        let english = "I walk alone in the night\nand you are in my mind\nwe were the stars\nand I will be with you";
        // The search stops at 20 results, and the original fills them.
        let mut rows = vec![("Song", "First", 200, ORIGINAL); 25];
        rows.push(("Song (English Translation)", "First", 200, english));
        rows.push(("Another Song (English Version)", "First", 200, "you and I are the other song\nand\nthe\nyou"));
        let first_page = |url: &str| -> Result<Option<String>> {
            let body = database(&rows, url)?.unwrap();
            let mut found: Vec<serde_json::Value> = serde_json::from_str(&body)?;
            found.truncate(20);
            Ok(Some(serde_json::Value::from(found).to_string()))
        };
        assert_eq!(english_by("Song", "First & Second", 200, first_page), [english]);
        // A version under the plain title still counts.
        let rows = [("Song", "First", 200, english)];
        assert_eq!(english_by("Song", "First", 200, |url| database(&rows, url)), [english]);
    }
}
