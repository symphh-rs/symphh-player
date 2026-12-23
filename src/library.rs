//! The merged library: tracks from every source, plus the albums and artists
//! derived from them.

use std::collections::HashMap;
use std::path::PathBuf;

/// Where a track's audio comes from.
#[derive(Clone, Debug, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub enum Locator {
    /// A file on this machine.
    File(PathBuf),
    /// A song id on the Subsonic server of the track's source.
    Subsonic(String),
    /// An item id on the Jellyfin server of the track's source.
    Jellyfin(String),
}

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct Track {
    /// Id of the source (see `config::SourceConfig`) this track came from.
    pub source_id: String,
    pub locator: Locator,
    pub title: String,
    pub artist: String,
    pub album: String,
    /// Album artist; falls back to `artist` when the tags have none.
    pub album_artist: String,
    pub disc: u32,
    pub number: u32,
    pub secs: u32,
    /// Seconds since the Unix epoch when the track was added, 0 if unknown.
    pub added: i64,
    /// Where this track's cover is (or will be) cached. The file may not exist.
    pub cover: Option<PathBuf>,
    /// Server-side cover id to download into `cover`, for remote sources.
    pub cover_id: Option<String>,
    /// Audio bitrate in kbit/s, when the source reports it.
    #[serde(default)]
    pub bitrate: Option<u32>,
    /// File type in capitals ("FLAC", "MP3"), when known.
    #[serde(default)]
    pub format: Option<String>,
    /// Bits per sample (16, 24), for formats that have one.
    #[serde(default)]
    pub bit_depth: Option<u8>,
    /// Samples per second, when the source reports it.
    #[serde(default)]
    pub sample_rate: Option<u32>,
    /// ReplayGain in decibels: for this track on its own, and for its album.
    #[serde(default)]
    pub gain_track: Option<f32>,
    #[serde(default)]
    pub gain_album: Option<f32>,
}

impl Track {
    /// The audio's quality on one line: "FLAC / 16 bit / 989 kbps / 44.1 kHz".
    /// Parts the source did not report are left out; `playing_rate` (from the
    /// player) fills in a missing sample rate.
    pub fn quality(&self, playing_rate: Option<u32>) -> Option<String> {
        let parts = self.quality_parts(playing_rate);
        (!parts.is_empty()).then(|| parts.join(" / "))
    }

    /// The pieces of `quality`, in order: file type, bit depth, bitrate, sample rate.
    pub fn quality_parts(&self, playing_rate: Option<u32>) -> Vec<String> {
        let rate = self.sample_rate.or(playing_rate).filter(|r| *r > 0);
        [
            self.format.clone(),
            self.bit_depth.filter(|b| *b > 0).map(|bits| format!("{bits} bit")),
            self.bitrate.map(|kbps| format!("{kbps} kbps")),
            // 44100 reads as 44.1, 48000 as 48.
            rate.map(|hz| format!("{} kHz", (hz as f32 / 100.).round() / 10.)),
        ]
        .into_iter()
        .flatten()
        .collect()
    }
}

#[derive(Clone, Debug)]
pub struct Album {
    pub title: String,
    pub artist: String,
    /// The cover on disk, once one of `cover_candidates` exists.
    pub cover: Option<PathBuf>,
    /// Where its tracks say the cover is (or will be) cached.
    pub cover_candidates: Vec<PathBuf>,
    /// Newest `added` among its tracks.
    pub added: i64,
    /// Indices into `Library::tracks`, in disc/track order.
    pub tracks: Vec<usize>,
}

#[derive(Clone, Debug)]
pub struct Artist {
    pub name: String,
    /// Indices into `Library::albums`.
    pub albums: Vec<usize>,
}

/// What identifies a track across launches: its source and where in it.
#[derive(Clone, Debug, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub struct TrackKey {
    pub source_id: String,
    pub locator: Locator,
}

impl Track {
    pub fn key(&self) -> TrackKey {
        TrackKey { source_id: self.source_id.clone(), locator: self.locator.clone() }
    }
}

#[derive(Default)]
pub struct Library {
    /// Where each track is in `tracks`.
    pub by_key: HashMap<TrackKey, usize>,
    pub tracks: Vec<Track>,
    pub albums: Vec<Album>,
    pub artists: Vec<Artist>,
    /// For each track, the index of its album.
    pub album_of: Vec<usize>,
    /// Track indices, newest first.
    pub recent_tracks: Vec<usize>,
    /// Album indices, newest first.
    pub recent_albums: Vec<usize>,
    /// What search looks through for each track; worked out on the first search.
    search_text: std::sync::OnceLock<Vec<SearchText>>,
}

/// A track's words as search sees them: folded (see `fold`), with a reading
/// in Latin letters added for Chinese, Japanese and Korean.
struct SearchText {
    title: String,
    artist: String,
    album: String,
}

/// Text as search compares it: lower case, accents removed (so "jaa" finds
/// "Jää"), and punctuation turned into spaces (so "dont stop" finds "Don't Stop").
pub(crate) fn fold(text: &str) -> String {
    use unicode_normalization::UnicodeNormalization;
    let mut out = String::with_capacity(text.len());
    for c in text.nfkd() {
        if unicode_normalization::char::is_combining_mark(c) || c == '\'' || c == '\u{2019}' {
            continue;
        }
        if c.is_alphanumeric() {
            out.extend(c.to_lowercase());
        } else if !out.ends_with(' ') {
            out.push(' ');
        }
    }
    out.trim().to_string()
}

/// How many single-letter slips separate two words, if no more than `most`.
fn slips(a: &str, b: &str, most: usize) -> Option<usize> {
    let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    if a.len().abs_diff(b.len()) > most {
        return None;
    }
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for i in 1..=a.len() {
        let mut diagonal = row[0];
        row[0] = i;
        for j in 1..=b.len() {
            let above = row[j];
            row[j] = (diagonal + (a[i - 1] != b[j - 1]) as usize).min(above + 1).min(row[j - 1] + 1);
            diagonal = above;
        }
    }
    (row[b.len()] <= most).then_some(row[b.len()])
}

/// How well one typed word matches a field, higher being better; `None` when
/// it doesn't. Exact words beat the start of a word, which beats the middle
/// of one, which beats a near miss (a typo or two in a longer word).
fn word_score(word: &str, field: &str) -> Option<u32> {
    let mut best = None;
    for candidate in field.split(' ') {
        let score = if candidate == word {
            Some(4)
        } else if candidate.starts_with(word) {
            Some(3)
        } else if candidate.contains(word) {
            Some(2)
        } else {
            // One slip in a word of five letters or more, two from nine.
            // Shorter words have to be right: too many others are one letter away.
            let allowed = match word.chars().count() {
                0..=4 => 0,
                5..=8 => 1,
                _ => 2,
            };
            (allowed > 0 && slips(word, candidate, allowed).is_some()).then_some(1)
        };
        best = best.max(score);
    }
    // Words run together ("daftpunk") or split differently still count.
    if best.is_none() && field.replace(' ', "").contains(word) {
        best = Some(2);
    }
    best
}

impl Library {
    /// Build the library from every source's tracks.
    pub fn build(mut tracks: Vec<Track>) -> Self {
        let key = |s: &str| s.to_lowercase();
        tracks.sort_by(|a, b| {
            (key(&a.album_artist), key(&a.album), a.disc, a.number, key(&a.title)).cmp(&(
                key(&b.album_artist),
                key(&b.album),
                b.disc,
                b.number,
                key(&b.title),
            ))
        });

        let mut albums: Vec<Album> = Vec::new();
        let mut album_index: HashMap<(String, String), usize> = HashMap::new();
        let mut album_of = Vec::with_capacity(tracks.len());
        for (i, t) in tracks.iter().enumerate() {
            let k = (key(&t.album_artist), key(&t.album));
            let ai = *album_index.entry(k).or_insert_with(|| {
                albums.push(Album {
                    title: t.album.clone(),
                    artist: t.album_artist.clone(),
                    cover: None,
                    cover_candidates: Vec::new(),
                    added: 0,
                    tracks: Vec::new(),
                });
                albums.len() - 1
            });
            album_of.push(ai);
            let album = &mut albums[ai];
            album.tracks.push(i);
            album.added = album.added.max(t.added);
            if let Some(path) = &t.cover {
                if !album.cover_candidates.contains(path) {
                    album.cover_candidates.push(path.clone());
                }
            }
        }

        let mut artists: Vec<Artist> = Vec::new();
        let mut artist_index: HashMap<String, usize> = HashMap::new();
        for (ai, album) in albums.iter().enumerate() {
            let idx = *artist_index.entry(key(&album.artist)).or_insert_with(|| {
                artists.push(Artist { name: album.artist.clone(), albums: Vec::new() });
                artists.len() - 1
            });
            artists[idx].albums.push(ai);
        }

        let mut recent_tracks: Vec<usize> = (0..tracks.len()).collect();
        recent_tracks.sort_by_key(|&i| std::cmp::Reverse(tracks[i].added));
        let mut recent_albums: Vec<usize> = (0..albums.len()).collect();
        recent_albums.sort_by_key(|&i| std::cmp::Reverse(albums[i].added));

        // Each album can also get a cover fetched online; it is tried last.
        for album in &mut albums {
            if let Ok(path) = crate::sources::online_cover_path(&album.artist, &album.title) {
                album.cover_candidates.push(path);
            }
        }
        let by_key = tracks.iter().enumerate().map(|(i, t)| (t.key(), i)).collect();
        let mut library = Self {
            by_key,
            tracks,
            albums,
            artists,
            album_of,
            recent_tracks,
            recent_albums,
            search_text: Default::default(),
        };
        library.refresh_covers();
        library
    }

    /// Pick up covers that have appeared on disk since the last look. Only
    /// albums still without a cover are checked. Returns true if any changed.
    pub fn refresh_covers(&mut self) -> bool {
        let mut changed = false;
        for album in self.albums.iter_mut().filter(|a| a.cover.is_none()) {
            album.cover = album.cover_candidates.iter().find(|p| p.exists()).cloned();
            changed |= album.cover.is_some();
        }
        changed
    }

    /// Cover for a track: its album's cover, when one is on disk.
    pub fn cover_of(&self, track: usize) -> Option<&PathBuf> {
        self.albums[self.album_of[track]].cover.as_ref()
    }

    fn search_text(&self) -> &[SearchText] {
        self.search_text.get_or_init(|| {
            self.tracks
                .iter()
                .map(|t| {
                    // Kana anywhere on the track means its kanji are Japanese, not Chinese.
                    let japanese = crate::romanize::looks_japanese([t.title.as_str(), t.artist.as_str(), t.album.as_str()]);
                    let with_reading = |text: &str| match crate::romanize::romanize(text, japanese) {
                        Some(reading) => format!("{} {}", fold(text), fold(&reading)),
                        None => fold(text),
                    };
                    SearchText {
                        title: with_reading(&t.title),
                        artist: format!("{} {}", with_reading(&t.artist), with_reading(&t.album_artist)),
                        album: with_reading(&t.album),
                    }
                })
                .collect()
        })
    }

    /// Tracks matching `query`, best first.
    ///
    /// Every word typed has to be found somewhere in the track's title,
    /// artist or album, in any order, so "artist title" works. Case, accents
    /// and punctuation don't matter, a typo in a longer word is forgiven, and
    /// Chinese, Japanese and Korean names can be typed in Latin letters.
    pub fn search(&self, query: &str) -> Vec<usize> {
        let query = fold(query);
        let words: Vec<&str> = query.split(' ').filter(|w| !w.is_empty()).collect();
        if words.is_empty() {
            return Vec::new();
        }
        let mut found: Vec<(u32, usize)> = self
            .search_text()
            .iter()
            .enumerate()
            .filter_map(|(index, text)| {
                let mut total = 0;
                for word in &words {
                    // A match in the title counts most, then the artist, then the album.
                    let score = [(&text.title, 3), (&text.artist, 2), (&text.album, 1)]
                        .into_iter()
                        .filter_map(|(field, weight)| Some(word_score(word, field)? * 10 + weight))
                        .max()?;
                    total += score;
                }
                // The whole query appearing as typed is the strongest sign.
                if text.title.contains(&query) {
                    total += 20;
                }
                Some((total, index))
            })
            .collect();
        // Best first; equal scores keep the library's own order.
        found.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
        found.into_iter().map(|(_, index)| index).collect()
    }
}

/// A ReplayGain tag value such as "-6.54 dB" as decibels.
pub fn parse_gain(text: &str) -> Option<f32> {
    let number = text.trim().trim_end_matches(|c: char| c.is_alphabetic() || c.is_whitespace());
    number.parse::<f32>().ok().filter(|gain| gain.is_finite() && gain.abs() <= 40.)
}

/// One line of lyrics; `at` is its start in seconds when the lyrics are timed.
#[derive(Clone, Debug, PartialEq)]
pub struct LyricLine {
    pub at: Option<f32>,
    pub text: String,
}

/// Parse lyrics text: LRC (`[mm:ss.xx]line`, possibly several stamps per line)
/// or plain text. LRC metadata tags like `[ar:...]` are dropped.
pub fn parse_lyrics(text: &str) -> Vec<LyricLine> {
    let mut lines = Vec::new();
    for raw in text.lines() {
        let mut rest = raw.trim();
        let mut stamps = Vec::new();
        let mut metadata = false;
        while let Some(end) = rest.strip_prefix('[').and_then(|r| r.find(']')) {
            let tag = &rest[1..=end];
            match parse_stamp(tag) {
                Some(at) => stamps.push(at),
                None if tag.contains(':') && stamps.is_empty() => metadata = true,
                None => break,
            }
            rest = rest[end + 2..].trim_start();
        }
        if metadata && stamps.is_empty() {
            continue;
        }
        let text = rest.trim().to_string();
        if stamps.is_empty() {
            lines.push(LyricLine { at: None, text });
        } else {
            lines.extend(stamps.into_iter().map(|at| LyricLine { at: Some(at), text: text.clone() }));
        }
    }
    if lines.iter().any(|l| l.at.is_some()) {
        lines.retain(|l| l.at.is_some());
        lines.sort_by(|a, b| a.at.partial_cmp(&b.at).unwrap_or(std::cmp::Ordering::Equal));
    }
    // Trim blank lines at both ends.
    while lines.last().is_some_and(|l| l.text.is_empty()) {
        lines.pop();
    }
    let first = lines.iter().position(|l| !l.text.is_empty()).unwrap_or(lines.len());
    lines.drain(..first);
    lines
}

/// Whether timed lyrics go on after a song of this length has ended, which
/// means they were timed to a longer version of it.
pub fn runs_past(text: &str, secs: u32) -> bool {
    // Lengths are rounded, and a single line far out is usually a credit.
    let end = secs as f32 + 2.;
    let late = |line: &LyricLine| !line.text.is_empty() && line.at.is_some_and(|at| at > end);
    secs > 0 && parse_lyrics(text).iter().filter(|line| late(line)).count() > 1
}

/// Lyrics without their line times.
pub fn words(text: &str) -> String {
    let lines: Vec<String> = parse_lyrics(text).into_iter().map(|line| line.text).collect();
    lines.join("\n")
}

/// `mm:ss`, `mm:ss.xx` or `hh:mm:ss.xx` to seconds.
fn parse_stamp(tag: &str) -> Option<f32> {
    let mut total = 0.;
    let parts: Vec<&str> = tag.split(':').collect();
    if !(2..=3).contains(&parts.len()) {
        return None;
    }
    for part in parts {
        let value: f32 = part.trim().parse().ok()?;
        if value < 0. {
            return None;
        }
        total = total * 60. + value;
    }
    Some(total)
}

/// Match an English version of some lyrics to the original, line by line.
/// Timed lyrics are paired by timestamp (within 1.5 s); untimed ones by
/// position when both have the same number of sung lines. `None` when they
/// don't line up well enough to show one under the other.
pub fn align(original: &[LyricLine], english: &[LyricLine]) -> Option<Vec<Option<String>>> {
    let sung = |lines: &[LyricLine]| lines.iter().filter(|l| !l.text.trim().is_empty()).count();
    let wanted = sung(original);
    if wanted == 0 {
        return None;
    }
    let timed = |lines: &[LyricLine]| lines.iter().any(|l| l.at.is_some());
    let out: Vec<Option<String>> = if timed(original) && timed(english) {
        original
            .iter()
            .map(|line| {
                let at = line.at?;
                if line.text.trim().is_empty() {
                    return None;
                }
                english
                    .iter()
                    .filter(|e| !e.text.trim().is_empty())
                    .filter_map(|e| Some(((e.at? - at).abs(), e)))
                    .filter(|(gap, _)| *gap <= 1.5)
                    .min_by(|a, b| a.0.total_cmp(&b.0))
                    .map(|(_, e)| e.text.clone())
            })
            .collect()
    } else if sung(english) == wanted {
        let mut next = english.iter().filter(|l| !l.text.trim().is_empty());
        original
            .iter()
            .map(|line| if line.text.trim().is_empty() { None } else { next.next().map(|e| e.text.clone()) })
            .collect()
    } else {
        return None;
    };
    // Good enough only if nearly every sung line found its partner.
    let matched = out.iter().filter(|l| l.is_some()).count();
    (matched * 10 >= wanted * 8).then_some(out)
}

/// Index of the line being sung at `position` seconds, for timed lyrics.
pub fn current_lyric(lines: &[LyricLine], position: f32) -> Option<usize> {
    lines.iter().rposition(|l| l.at.is_some_and(|at| at <= position))
}

/// Where a lyrics view should scroll to: a line, or the top (`Some(None)`).
/// `None` when it can stay as it is. `shown` is where it last went, if anywhere.
pub fn lyric_move(lines: &[LyricLine], position: f32, shown: Option<Option<usize>>) -> Option<Option<usize>> {
    // Lyrics without times can't be followed: whoever reads them scrolls.
    if lines.iter().all(|line| line.at.is_none()) {
        return None;
    }
    let now = current_lyric(lines, position);
    (shown != Some(now)).then_some(now)
}

/// When the first line after `position` starts, for timed lyrics.
pub fn next_lyric_at(lines: &[LyricLine], position: f32) -> Option<f32> {
    lines.iter().filter_map(|l| l.at).find(|at| *at > position)
}

pub fn format_time(secs: u32) -> String {
    if secs >= 3600 {
        format!("{}:{:02}:{:02}", secs / 3600, secs / 60 % 60, secs % 60)
    } else {
        format!("{}:{:02}", secs / 60, secs % 60)
    }
}

/// A stable hue (0.0..1.0) for placeholder art, derived from a name.
pub fn hue_of(name: &str) -> f32 {
    let mut h: u32 = 2166136261;
    for b in name.bytes() {
        h = (h ^ b as u32).wrapping_mul(16777619);
    }
    (h % 360) as f32 / 360.
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lyrics_rest_at_the_top_until_the_first_line() {
        let line = |at| LyricLine { at, text: String::new() };
        let timed = [line(Some(14.)), line(Some(20.)), line(Some(90.))];
        assert_eq!(lyric_move(&timed, 0., None), Some(None), "a new song starts at the top");
        assert_eq!(lyric_move(&timed, 1., Some(None)), None, "and stays there");
        assert_eq!(lyric_move(&timed, 15., Some(None)), Some(Some(0)));
        assert_eq!(lyric_move(&timed, 16., Some(Some(0))), None);
        assert_eq!(lyric_move(&timed, 21., Some(Some(0))), Some(Some(1)));
        // Back to before the first line, by seeking or starting over.
        assert_eq!(lyric_move(&timed, 2., Some(Some(2))), Some(None));
        // Without times there is nothing to follow, so whoever reads is left alone.
        let plain = [line(None), line(None)];
        assert_eq!(lyric_move(&plain, 30., None), None);
    }

    #[test]
    fn finds_when_the_next_line_starts() {
        let line = |at| LyricLine { at, text: String::new() };
        let lines = [line(Some(2.)), line(Some(5.)), line(None), line(Some(9.))];
        assert_eq!(next_lyric_at(&lines, 0.), Some(2.));
        // On a line's own start, that line is already the current one.
        assert_eq!(next_lyric_at(&lines, 2.), Some(5.));
        assert_eq!(next_lyric_at(&lines, 6.), Some(9.), "lines without a time are skipped");
        assert_eq!(next_lyric_at(&lines, 9.), None);
        assert_eq!(next_lyric_at(&[line(None)], 0.), None);
    }

    fn track(artist: &str, album: &str, n: u32, title: &str, added: i64) -> Track {
        Track {
            source_id: "s".into(),
            locator: Locator::Subsonic(title.into()),
            title: title.into(),
            artist: artist.into(),
            album: album.into(),
            album_artist: artist.into(),
            disc: 1,
            number: n,
            secs: 60,
            added,
            cover: None,
            cover_id: None,
            bitrate: None,
            format: None,
            bit_depth: None,
            sample_rate: None,
            gain_track: None,
            gain_album: None,
        }
    }

    #[test]
    fn groups_albums_and_artists_in_order() {
        let lib = Library::build(vec![
            track("B", "Two", 2, "b2", 5),
            track("A", "One", 1, "a1", 1),
            track("B", "Two", 1, "b1", 9),
            track("b", "Three", 1, "c1", 3),
        ]);
        assert_eq!(lib.albums.len(), 3);
        assert_eq!(lib.artists.len(), 2, "artist names group case-insensitively");
        let two = lib.albums.iter().find(|a| a.title == "Two").unwrap();
        let titles: Vec<_> = two.tracks.iter().map(|&i| lib.tracks[i].title.as_str()).collect();
        assert_eq!(titles, ["b1", "b2"]);
        assert_eq!(two.added, 9);
        assert_eq!(lib.tracks[lib.recent_tracks[0]].title, "b1");
        assert_eq!(lib.albums[lib.recent_albums[0]].title, "Two");
    }

    #[test]
    fn search_matches_any_field_case_insensitively() {
        let lib = Library::build(vec![track("Mira", "Tide", 1, "Harbour", 0), track("Oak", "North", 1, "Pine", 0)]);
        assert_eq!(lib.search("  ").len(), 0);
        assert_eq!(lib.search("harb").len(), 1);
        assert_eq!(lib.search("OAK").len(), 1);
        assert_eq!(lib.search("north").len(), 1);
        assert_eq!(lib.search("zzz").len(), 0);
    }

    #[test]
    fn search_is_forgiving() {
        let lib = Library::build(vec![
            track("CONTROL Resonant", "Zoe's Mixtape", 1, "Manalan Mailla", 0),
            track("Vilma Jää", "Kosto", 1, "Don't Stop", 0),
            track("Daft Punk", "Discovery", 1, "Harder, Better, Faster, Stronger", 0),
            track("MOB CHOIR", "99", 1, "99.9", 0),
        ]);
        let titles = |query: &str| -> Vec<&str> {
            lib.search(query).into_iter().map(|i| lib.tracks[i].title.as_str()).collect()
        };
        // Words from different fields, in any order.
        assert_eq!(titles("resonant manalan"), ["Manalan Mailla"]);
        assert_eq!(titles("mailla control"), ["Manalan Mailla"]);
        // Accents and punctuation don't have to be typed.
        assert_eq!(titles("jaa"), ["Don't Stop"]);
        assert_eq!(titles("dont stop"), ["Don't Stop"]);
        assert_eq!(titles("zoes mixtape"), ["Manalan Mailla"]);
        assert_eq!(titles("harder better faster"), ["Harder, Better, Faster, Stronger"]);
        // A typo in a longer word is forgiven; short words must be right.
        assert_eq!(titles("manalan maila"), ["Manalan Mailla"]);
        assert_eq!(titles("discovry"), ["Harder, Better, Faster, Stronger"]);
        assert_eq!(titles("daftpunk"), ["Harder, Better, Faster, Stronger"]);
        assert!(titles("dafx").is_empty());
        assert!(titles("resonant kosto").is_empty(), "every word has to match the same track");
        assert_eq!(titles("99 9"), ["99.9"]);
    }

    #[test]
    fn search_ranks_titles_first_and_reads_other_scripts() {
        let lib = Library::build(vec![
            track("Stop", "Halt", 1, "Go", 0),
            track("Mira", "Tide", 1, "Stop", 0),
            track("Mira", "Tide", 2, "Unstoppable", 0),
            track("女王蜂", "十", 1, "火炎", 0),
            track("アイナ", "夜", 1, "きえないで", 0),
        ]);
        let titles = |query: &str| -> Vec<&str> {
            lib.search(query).into_iter().map(|i| lib.tracks[i].title.as_str()).collect()
        };
        // The exact title first, then a title that contains it, then the artist of that name.
        assert_eq!(titles("stop"), ["Stop", "Unstoppable", "Go"]);
        // Typed in Latin letters.
        assert_eq!(titles("kienaide"), ["きえないで"]);
        assert_eq!(titles("火炎"), ["火炎"]);
    }

    #[test]
    fn parses_timed_and_plain_lyrics() {
        let timed = parse_lyrics("[ar:Someone]\n[00:12.50]Second\n[00:01.00][01:05]First\n\n");
        let got: Vec<_> = timed.iter().map(|l| (l.at, l.text.as_str())).collect();
        assert_eq!(got, [(Some(1.0), "First"), (Some(12.5), "Second"), (Some(65.0), "First")]);
        assert_eq!(current_lyric(&timed, 0.5), None);
        assert_eq!(current_lyric(&timed, 12.5), Some(1));
        assert_eq!(current_lyric(&timed, 999.), Some(2));

        let plain = parse_lyrics("\nLine one\n\n[Chorus]\nLine two\n");
        let got: Vec<_> = plain.iter().map(|l| (l.at, l.text.as_str())).collect();
        assert_eq!(got, [(None, "Line one"), (None, ""), (None, "[Chorus]"), (None, "Line two")]);
        assert_eq!(current_lyric(&plain, 10.), None);
        assert!(parse_lyrics("").is_empty());
    }

    #[test]
    fn aligns_english_versions() {
        let line = |at: Option<f32>, text: &str| LyricLine { at, text: text.into() };
        let original = [line(Some(1.), "uno"), line(Some(5.), "dos"), line(Some(9.), "tres")];
        let english = [line(Some(1.2), "one"), line(Some(4.8), "two"), line(Some(9.9), "three")];
        let texts = |v: Option<Vec<Option<String>>>| v.map(|v| v.into_iter().map(|l| l.unwrap_or_default()).collect::<Vec<_>>());
        assert_eq!(texts(align(&original, &english)).unwrap(), ["one", "two", "three"]);
        // Too few lines land near a timestamp: not the same arrangement.
        let off = [line(Some(30.), "x"), line(Some(40.), "y"), line(Some(1.), "one")];
        assert_eq!(align(&original, &off), None);
        // Untimed: same number of sung lines pairs up in order, blanks stay blank.
        let plain = [line(None, "uno"), line(None, ""), line(None, "dos")];
        let plain_en = [line(None, "one"), line(None, "two")];
        assert_eq!(align(&plain, &plain_en).unwrap(), [Some("one".to_string()), None, Some("two".to_string())]);
        assert_eq!(align(&plain, &[line(None, "only one")]), None);
    }

    #[test]
    fn describes_quality() {
        let mut t = track("A", "B", 1, "c", 0);
        assert_eq!(t.quality(None), None);
        assert_eq!(t.quality(Some(48_000)).as_deref(), Some("48 kHz"));
        (t.format, t.bit_depth, t.bitrate, t.sample_rate) = (Some("FLAC".into()), Some(16), Some(989), Some(44_100));
        assert_eq!(t.quality(Some(48_000)).as_deref(), Some("FLAC / 16 bit / 989 kbps / 44.1 kHz"));
        // Lossy files have no bit depth.
        (t.format, t.bit_depth, t.bitrate) = (Some("MP3".into()), None, Some(320));
        assert_eq!(t.quality(None).as_deref(), Some("MP3 / 320 kbps / 44.1 kHz"));
    }

    #[test]
    fn parses_replaygain_tags() {
        assert_eq!(parse_gain("-6.54 dB"), Some(-6.54));
        assert_eq!(parse_gain("+2.1dB"), Some(2.1));
        assert_eq!(parse_gain(" 0.00 "), Some(0.));
        assert_eq!(parse_gain("loud"), None);
        assert_eq!(parse_gain("999 dB"), None);
    }

    #[test]
    fn formats_time() {
        assert_eq!(format_time(0), "0:00");
        assert_eq!(format_time(214), "3:34");
        assert_eq!(format_time(3723), "1:02:03");
    }

    #[test]
    fn notices_lyrics_that_outlast_the_song() {
        let text = "[00:10.00]one\n[01:30.00]two\n[02:00.00]three\n[04:05.79]four";
        assert!(runs_past(text, 98));
        assert!(!runs_past(text, 252));
        // Rounded lengths, and lines with nothing to sing.
        assert!(!runs_past("[01:38.50]one\n[01:39.90]two\n[02:30.00]\n[02:40.00]", 98));
        // One line out there is a credit, not another version.
        assert!(!runs_past("[00:10.00]one\n[99:59.00]typed in by someone", 98));
        // Nothing to compare.
        assert!(!runs_past(text, 0));
        assert!(!runs_past("one\ntwo", 98));
    }

    #[test]
    fn takes_the_times_off_lyrics() {
        assert_eq!(words("[ti:Song]\n[00:05.00]two\n[00:01.00][00:09.00]one\n[00:07.00]"), "one\ntwo\n\none");
        assert_eq!(words("one\ntwo"), "one\ntwo");
    }
}
