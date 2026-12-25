//! Music sources. Each kind turns a `SourceConfig` into tracks for the library
//! and knows how to fetch audio and covers. Everything here blocks: call it
//! from a background thread.

pub mod jellyfin;
pub mod coverart;
pub mod local;
pub mod lrclib;
mod original;
pub mod subsonic;
pub mod translate;

use std::path::{Path, PathBuf};

use anyhow::{Context as _, Result, bail};

use crate::config::{SourceConfig, SourceKind};
use crate::library::{Locator, Track};

/// The kinds of server the Add server form offers.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ServerKind {
    Subsonic,
    Jellyfin,
}

/// Check the address and sign-in. Returns the source to save and its secret.
/// The password is used once here and never stored.
pub fn connect(kind: ServerKind, id: &str, url: &str, username: &str, password: &str) -> Result<(SourceKind, String)> {
    let url = normalize_url(url)?;
    let username = username.trim();
    if username.is_empty() {
        bail!("Enter a username");
    }
    if password.is_empty() {
        bail!("Enter a password");
    }
    match kind {
        ServerKind::Subsonic => {
            let credentials = subsonic::Credentials::from_password(password);
            subsonic::Client::new(&url, username, credentials.clone()).ping()?;
            Ok((SourceKind::Subsonic { url, username: username.to_string() }, credentials.to_secret()))
        }
        ServerKind::Jellyfin => {
            let (user_id, token) = jellyfin::sign_in(&url, id, username, password)?;
            Ok((SourceKind::Jellyfin { url, username: username.to_string(), user_id }, token))
        }
    }
}

/// Fetch every track of a source.
pub fn sync(source: &SourceConfig) -> Result<Vec<Track>> {
    match &source.kind {
        SourceKind::Local { path } => local::scan(&source.id, path),
        SourceKind::Subsonic { url, username } => {
            let tracks = subsonic::Client::for_source(&source.id, url, username)?.all_tracks(&source.id)?;
            drop_cached_placeholders(tracks.iter().filter_map(|t| t.cover.as_deref()).collect());
            Ok(tracks)
        }
        SourceKind::Jellyfin { url, user_id, .. } => {
            jellyfin::Client::for_source(&source.id, url, user_id)?.all_tracks(&source.id)
        }
    }
}

/// The playlists a source's server keeps. Only Subsonic servers are asked.
pub fn playlists(source: &SourceConfig) -> Result<Vec<subsonic::PlaylistInfo>> {
    match &source.kind {
        SourceKind::Subsonic { url, username } => {
            subsonic::Client::for_source(&source.id, url, username)?.playlists()
        }
        SourceKind::Local { .. } | SourceKind::Jellyfin { .. } => Ok(Vec::new()),
    }
}

/// One of those playlists and its songs, or `None` when there is no such one.
pub fn playlist(source: &SourceConfig, id: &str) -> Result<Option<(subsonic::PlaylistInfo, Vec<Track>)>> {
    match &source.kind {
        SourceKind::Subsonic { url, username } => {
            subsonic::Client::for_source(&source.id, url, username)?.playlist(id, &source.id)
        }
        SourceKind::Local { .. } | SourceKind::Jellyfin { .. } => Ok(None),
    }
}

/// Download a remote track's audio.
pub fn download(source: &SourceConfig, locator: &Locator) -> Result<Vec<u8>> {
    match (&source.kind, locator) {
        (SourceKind::Subsonic { url, username }, Locator::Subsonic(id)) => {
            subsonic::Client::for_source(&source.id, url, username)?.download(id)
        }
        (SourceKind::Jellyfin { url, user_id, .. }, Locator::Jellyfin(id)) => {
            jellyfin::Client::for_source(&source.id, url, user_id)?.download(id)
        }
        _ => bail!("This track does not belong to its source any more. Rescan the source."),
    }
}

/// Where a track's fetched lyrics are kept on disk: `own` for what its
/// server gave, `online` for what LRCLIB gave.
fn lyrics_cache(track: &Track, kind: &str) -> Result<PathBuf> {
    let dir = crate::config::cache_dir()?.join("lyrics");
    std::fs::create_dir_all(&dir).with_context(|| format!("creating {}", dir.display()))?;
    let key = format!("{}\n{:?}", track.source_id, track.locator);
    Ok(dir.join(format!("{:x}.{kind}.lrc", md5::compute(key))))
}

/// How long a "this track has no lyrics" answer is trusted before asking again.
const NO_LYRICS_FOR: std::time::Duration = std::time::Duration::from_secs(24 * 3600);

/// File extension marking such an answer. Change it when the lookup gets
/// better at finding songs, so that earlier misses are asked again.
const NO_LYRICS_MARK: &str = "none3";

/// Where the lyrics being shown came from.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum LyricsOrigin {
    /// The file itself, or the server it lives on.
    Provided,
    /// LRCLIB.
    Online,
}

pub struct FoundLyrics {
    /// LRC when timed, plain text otherwise.
    pub text: String,
    pub origin: LyricsOrigin,
    /// Whether switching to the other origin could show something else:
    /// always possible from provided lyrics, since online may not have been asked.
    pub other: bool,
}

/// Read a cached answer, or work it out with `fetch` and remember it. A
/// "nothing there" answer is remembered for a day too; a failure is not.
fn remembered(track: &Track, kind: &str, fetch: impl FnOnce() -> Result<Option<String>>) -> Result<Option<String>> {
    let cache = lyrics_cache(track, kind).ok();
    if let Some(text) = cache.as_ref().and_then(|path| std::fs::read_to_string(path).ok()) {
        if !text.trim().is_empty() {
            return Ok(Some(text));
        }
    }
    let marker = cache.as_ref().map(|path| path.with_extension(NO_LYRICS_MARK));
    let recently_none = marker
        .as_ref()
        .and_then(|path| std::fs::metadata(path).ok()?.modified().ok()?.elapsed().ok())
        .is_some_and(|age| age < NO_LYRICS_FOR);
    if recently_none {
        return Ok(None);
    }
    let found = fetch()?;
    match (&found, cache, marker) {
        (Some(text), Some(path), marker) => {
            let _ = write_atomically(&path, text.as_bytes());
            if let Some(marker) = marker {
                let _ = std::fs::remove_file(marker);
            }
        }
        (None, _, Some(marker)) => {
            let _ = std::fs::write(marker, b"");
        }
        _ => {}
    }
    Ok(found)
}

/// Forget that a track had no lyrics, so that the next lookup really asks
/// again. Lyrics that were found stay.
pub fn forget_missing_lyrics(track: &Track) {
    for kind in ["own", "online"] {
        if let Ok(path) = lyrics_cache(track, kind) {
            let _ = std::fs::remove_file(path.with_extension(NO_LYRICS_MARK));
        }
    }
}

/// A track's lyrics from LRCLIB, asked with `look_up` once and then remembered.
fn online_lyrics(track: &Track, look_up: impl Fn() -> Result<Option<String>>) -> Result<Option<String>> {
    let cache = lyrics_cache(track, "online").ok();
    // Marks an answer from a lookup that prefers the original script, the
    // version with the same guests, and timed lyrics under the song's original
    // title. One saved before it did may be worse, so that is asked again.
    // For slowed and sped-up songs it also tells the normal version's times.
    let changed_speed = [&track.title, &track.album].into_iter().any(|name| lrclib::changed_speed(name));
    let mark = if changed_speed { "checked4" } else { "checked3" };
    let marker = cache.as_ref().map(|path| path.with_extension(mark));
    let ask = || {
        let found = look_up()?;
        if let Some(marker) = &marker {
            let _ = std::fs::write(marker, b"");
        }
        Ok(found)
    };
    let found = remembered(track, "online", ask)?;
    let checked = marker.as_ref().is_none_or(|marker| marker.exists());
    let doubtful = |text: &str| {
        changed_speed
            || !is_timed(text)
            || lrclib::may_be_romanised(text)
            || lrclib::names_guests(&track.title, &track.artist)
    };
    // Saved before line times were compared with the song's length.
    let mistimed = found.as_deref().is_some_and(|text| crate::library::runs_past(text, track.secs));
    if !mistimed && (checked || !found.as_deref().is_some_and(doubtful)) {
        return Ok(found);
    }
    let found = found.map(|text| for_length(text, track.secs));
    let Ok(better) = ask() else { return Ok(found) };
    // Keep what there was when there is nothing better.
    let text = better.or(found);
    if let (Some(path), Some(text)) = (&cache, &text) {
        let _ = write_atomically(path, text.as_bytes());
    }
    Ok(text)
}

/// Lyrics with only their words left when they are timed to a longer version
/// than a song of this length.
fn for_length(text: String, secs: u32) -> String {
    if crate::library::runs_past(&text, secs) { crate::library::words(&text) } else { text }
}

/// Lyrics for a track, or `None` if there are none.
///
/// A track can have lyrics in two places: its own (in the file, or from its
/// server) and online (LRCLIB, asked only with `online`, or when the user
/// chose the online ones for this track). Left on `Auto`, the track's own win
/// unless they are untimed and the online ones are timed: files often carry
/// plain text while a timed version exists online.
///
/// Lyrics fetched from a server or online are saved on this computer and
/// read from there afterwards. Local files are read directly each time, so
/// edits to a `.lrc` file show up at once.
pub fn lyrics(
    source: &SourceConfig,
    track: &Track,
    online: bool,
    choice: crate::config::LyricsChoice,
) -> Result<Option<FoundLyrics>> {
    use crate::config::LyricsChoice;
    let provided = match (&source.kind, &track.locator) {
        (SourceKind::Local { .. }, Locator::File(path)) => local::lyrics(path),
        (SourceKind::Subsonic { url, username }, Locator::Subsonic(id)) => {
            remembered(track, "own", || subsonic::Client::for_source(&source.id, url, username)?.lyrics(id))?
        }
        (SourceKind::Jellyfin { url, user_id, .. }, Locator::Jellyfin(id)) => {
            remembered(track, "own", || jellyfin::Client::for_source(&source.id, url, user_id)?.lyrics(id))?
        }
        _ => None,
    };
    let provided = provided.map(|text| for_length(text, track.secs));
    let has_own = provided.is_some();
    let from_online = || {
        let look_up = || lrclib::lyrics(&track.title, &track.artist, &track.album, track.secs);
        match online_lyrics(track, look_up) {
            // Being offline is no reason to hide the lyrics the track has.
            Err(err) if has_own => {
                log::warn!("online lyrics: {err:#}");
                Ok(None)
            }
            found => found,
        }
    };
    let own = |text: String| FoundLyrics { text, origin: LyricsOrigin::Provided, other: true };
    let fetched = |text: String, other: bool| FoundLyrics { text, origin: LyricsOrigin::Online, other };
    Ok(match choice {
        LyricsChoice::Provided if has_own => provided.map(own),
        // Asking for the online ones by hand works even with automatic lookups off.
        LyricsChoice::Online => match from_online()? {
            Some(text) => Some(fetched(text, has_own)),
            None => provided.map(own),
        },
        _ if provided.as_deref().is_some_and(is_timed) || !online => provided.map(own),
        _ => match (provided, from_online()?) {
            // Untimed either way: the track's own are the ones to trust.
            (Some(mine), Some(theirs)) if !is_timed(&theirs) => Some(own(mine)),
            (_, Some(theirs)) => Some(fetched(theirs, has_own)),
            (mine, None) => mine.map(own),
        },
    })
}

/// Whether lyrics text carries a time for its lines.
fn is_timed(text: &str) -> bool {
    crate::library::parse_lyrics(text).iter().any(|line| line.at.is_some())
}

/// English for a track's lyrics, asked for by the user. First an English
/// version of the song's lyrics by name (LRCLIB), when one lines up with the
/// original and really is English; otherwise a machine translation
/// (MyMemory). `machine_only` skips the lookup by name.
pub fn english(
    track: &Track,
    original: &[crate::library::LyricLine],
    language: &str,
    machine_only: bool,
) -> Result<translate::Translation> {
    let texts: Vec<String> = original.iter().map(|l| l.text.clone()).collect();
    // A translation done before costs nothing; use it without looking further.
    if let Some(done) = translate::cached(&texts, language) {
        return Ok(done);
    }
    if !machine_only {
        for version in lrclib::english_versions(&track.title, &track.artist, track.secs) {
            let aligned = crate::library::align(original, &crate::library::parse_lyrics(&version));
            // Some "English" entries are the same lyrics in Latin letters; skip those.
            if let Some(lines) = aligned.filter(|lines| translate::is_real_english(&texts, lines)) {
                return Ok(translate::Translation { lines, from_lyrics: true, cut_short: false });
            }
        }
    }
    translate::translate(&texts, language)
}

/// The pictures Navidrome sends, as if they were covers, for albums that have
/// none: size in bytes and MD5. It sends the file as it is, never resized, so
/// an exact match is enough. (Jellyfin says outright when there is no cover.)
const PLACEHOLDERS: [(usize, &str); 3] = [
    // Blue record, 0.55 and later.
    (69228, "83d193cefca2810f217cffd533241508"),
    // 0.54.
    (17464, "4b0f367782816e4fc2f30c1fb2ecbf06"),
    // PNG, up to 0.53.
    (300162, "7aa122cd523ed1f6a77aa512df21644d"),
];

/// Whether a server sent its stand-in picture instead of a real cover.
fn is_placeholder(bytes: &[u8]) -> bool {
    PLACEHOLDERS.iter().any(|(size, _)| *size == bytes.len()) && {
        let hash = format!("{:x}", md5::compute(bytes));
        PLACEHOLDERS.iter().any(|(_, md5)| *md5 == hash)
    }
}

/// Remove placeholders that were cached as covers before they were
/// recognised, so those albums can get a real one.
fn drop_cached_placeholders(covers: std::collections::HashSet<&Path>) {
    for path in covers {
        // Only a file of exactly the right size is worth reading.
        let suspect = std::fs::metadata(path)
            .is_ok_and(|m| PLACEHOLDERS.iter().any(|(size, _)| *size as u64 == m.len()));
        if suspect && std::fs::read(path).is_ok_and(|bytes| is_placeholder(&bytes)) {
            let _ = std::fs::remove_file(path);
            mark_no_cover(path);
        }
    }
}

/// How long a "there is no cover" answer is trusted before asking again.
const NO_COVER_FOR: std::time::Duration = std::time::Duration::from_secs(7 * 24 * 3600);

/// File extension marking such an answer. Change it when the lookup gets
/// better at finding albums, so that earlier misses are asked again.
const NO_COVER_MARK: &str = "none3";

fn mark_no_cover(cover: &Path) {
    let _ = std::fs::write(cover.with_extension(NO_COVER_MARK), b"");
}

/// Whether the cover cached at `path` should be fetched: it isn't there, and
/// wasn't found to be missing in the last week.
pub fn wants_cover(path: &Path) -> bool {
    let recently_none = std::fs::metadata(path.with_extension(NO_COVER_MARK))
        .ok()
        .and_then(|m| m.modified().ok()?.elapsed().ok())
        .is_some_and(|age| age < NO_COVER_FOR);
    !recently_none && !path.exists()
}

/// Download covers `(server cover id, destination)` for a remote source.
/// Failures are logged and skipped: a missing cover is not an error. A
/// server's placeholder is not kept, which leaves the album to the online lookup.
pub fn fetch_covers(source: &SourceConfig, covers: &[(String, PathBuf)]) -> Result<()> {
    enum Remote {
        Subsonic(subsonic::Client),
        Jellyfin(jellyfin::Client),
    }
    let remote = match &source.kind {
        SourceKind::Local { .. } => return Ok(()),
        SourceKind::Subsonic { url, username } => {
            Remote::Subsonic(subsonic::Client::for_source(&source.id, url, username)?)
        }
        SourceKind::Jellyfin { url, user_id, .. } => {
            Remote::Jellyfin(jellyfin::Client::for_source(&source.id, url, user_id)?)
        }
    };
    // A few downloads at a time: quick, without hammering the server.
    let next = std::sync::atomic::AtomicUsize::new(0);
    std::thread::scope(|scope| {
        for _ in 0..4.min(covers.len()) {
            scope.spawn(|| {
                while let Some((cover_id, dest)) = covers.get(next.fetch_add(1, std::sync::atomic::Ordering::Relaxed)) {
                    let result = match &remote {
                        Remote::Subsonic(c) => c.cover(cover_id),
                        Remote::Jellyfin(c) => c.cover(cover_id),
                    }
                    .and_then(|bytes| {
                        if is_placeholder(&bytes) {
                            mark_no_cover(dest);
                            return Ok(());
                        }
                        write_atomically(dest, &bytes)
                    });
                    if let Err(err) = result {
                        log::warn!("cover {cover_id} not fetched: {err}");
                    }
                }
            });
        }
    });
    Ok(())
}

/// Where an album's online-fetched cover is cached.
pub fn online_cover_path(artist: &str, album: &str) -> Result<PathBuf> {
    cover_path(&format!("online\n{}\n{}", artist.to_lowercase(), album.to_lowercase()))
}

/// Look an album's cover up online and cache it at `dest`. When nothing is
/// found, a marker is left so it isn't asked for again for a week; a lookup
/// that failed leaves none.
pub fn fetch_online_cover(artist: &str, album: &str, dest: &Path) -> bool {
    match coverart::fetch(artist, album) {
        Ok(Some(bytes)) => write_atomically(dest, &bytes).is_ok(),
        Ok(None) => {
            mark_no_cover(dest);
            false
        }
        Err(err) => {
            log::warn!("online cover for {album} not fetched: {err:#}");
            false
        }
    }
}

fn write_atomically(dest: &Path, bytes: &[u8]) -> Result<()> {
    let tmp = dest.with_extension("tmp");
    std::fs::write(&tmp, bytes)?;
    std::fs::rename(&tmp, dest)?;
    Ok(())
}

/// The smallest and largest size the song cache can be set to, in megabytes.
pub const SONG_CACHE_MB: (u32, u32) = (100, 30 * 1024);

fn song_cache_dir() -> Result<PathBuf> {
    let dir = crate::config::cache_dir()?.join("songs");
    std::fs::create_dir_all(&dir).with_context(|| format!("creating {}", dir.display()))?;
    Ok(dir)
}

/// A remote track's audio, ready to play.
pub enum Song {
    /// In the song cache on disk.
    File(PathBuf),
    /// Downloaded and held in memory for as long as it plays.
    Memory(Vec<u8>),
}

/// The most audio held in memory at once when the song cache is off: the
/// playing track always, and the next one only while both fit. A long
/// high-resolution FLAC is 100 to 150 MB, so two ordinary tracks fit with
/// room to spare, and two very large ones don't pile up.
pub const SONG_MEMORY_BUDGET: usize = 256 * 1024 * 1024;

/// Fetch a remote track's audio: into the song cache when `cache_mb` gives
/// its size, otherwise into memory.
pub fn song(source: &SourceConfig, locator: &Locator, cache_mb: Option<u32>, keep: &[PathBuf]) -> Result<Song> {
    match cache_mb {
        Some(limit) => song_file(source, locator, limit, keep).map(Song::File),
        None => download(source, locator).map(Song::Memory),
    }
}

/// A remote track's audio as a file on this computer, downloading it first
/// if it is not in the song cache. Playing from the file keeps a whole
/// track's audio out of memory, and a track played again needs no download.
///
/// The cache is kept under `limit_mb` by removing the songs played longest
/// ago; `keep` names files that must stay (the ones playing or about to).
fn song_file(
    source: &SourceConfig,
    locator: &Locator,
    limit_mb: u32,
    keep: &[PathBuf],
) -> Result<PathBuf> {
    let dir = song_cache_dir()?;
    let path = dir.join(format!("{:x}.audio", md5::compute(format!("{}\n{locator:?}", source.id))));
    if path.is_file() {
        // Played again: it becomes the newest, so the last to be removed.
        if let Ok(file) = std::fs::OpenOptions::new().write(true).open(&path) {
            let _ = file.set_modified(std::time::SystemTime::now());
        }
        return Ok(path);
    }
    let bytes = download(source, locator)?;
    write_atomically(&path, &bytes)?;
    drop(bytes);
    let mut staying = keep.to_vec();
    staying.push(path.clone());
    trim_songs(&dir, limit_mb as u64 * 1024 * 1024, &staying);
    Ok(path)
}

/// Delete the least recently played songs in `dir` until what is left fits
/// in `limit` bytes. Files in `keep`, and any the system won't let go of
/// (one being played, on Windows), stay. Returns the bytes still used.
fn trim_songs(dir: &Path, limit: u64, keep: &[PathBuf]) -> u64 {
    let Ok(entries) = std::fs::read_dir(dir) else { return 0 };
    let mut songs: Vec<(std::time::SystemTime, u64, PathBuf)> = entries
        .flatten()
        .filter_map(|entry| {
            let meta = entry.metadata().ok()?;
            let path = entry.path();
            // Half-written downloads are not songs yet.
            (meta.is_file() && path.extension().is_some_and(|e| e == "audio"))
                .then(|| (meta.modified().unwrap_or(std::time::UNIX_EPOCH), meta.len(), path))
        })
        .collect();
    songs.sort();
    let mut used: u64 = songs.iter().map(|(_, size, _)| size).sum();
    for (_, size, path) in &songs {
        if used <= limit {
            break;
        }
        if !keep.contains(path) && std::fs::remove_file(path).is_ok() {
            used -= size;
        }
    }
    used
}

/// How much the song cache holds now, in bytes.
pub fn song_cache_used() -> u64 {
    song_cache_dir().map(|dir| trim_songs(&dir, u64::MAX, &[])).unwrap_or(0)
}

/// Bring the song cache down to `limit_mb` (0 empties it), sparing `keep`.
pub fn shrink_song_cache(limit_mb: u32, keep: &[PathBuf]) {
    if let Ok(dir) = song_cache_dir() {
        trim_songs(&dir, limit_mb as u64 * 1024 * 1024, keep);
    }
}

/// Where the cover with this key is cached. The file may not exist yet.
pub fn cover_path(key: &str) -> Result<PathBuf> {
    let dir = crate::config::cache_dir()?.join("covers");
    std::fs::create_dir_all(&dir).with_context(|| format!("creating {}", dir.display()))?;
    Ok(dir.join(format!("{:x}", md5::compute(key.as_bytes()))))
}

/// Tidy a server address. The scheme must be explicit so we never guess
/// plain http for someone's credentials.
pub fn normalize_url(input: &str) -> Result<String> {
    let url = input.trim().trim_end_matches('/');
    if !(url.starts_with("https://") || url.starts_with("http://")) {
        bail!("Server address must start with https:// or http://");
    }
    if url.split_once("://").is_none_or(|(_, rest)| rest.is_empty()) {
        bail!("Server address is missing a host");
    }
    Ok(url.trim_end_matches("/rest").to_string())
}

/// Seconds since the Unix epoch for `YYYY-MM-DDTHH:MM:SS...` (taken as UTC).
pub(crate) fn parse_iso8601(s: &str) -> Option<i64> {
    let num = |range: std::ops::Range<usize>| s.get(range)?.parse::<i64>().ok();
    let (y, m, d) = (num(0..4)?, num(5..7)?, num(8..10)?);
    let (h, min, sec) = (num(11..13).unwrap_or(0), num(14..16).unwrap_or(0), num(17..19).unwrap_or(0));
    if !(1..=12).contains(&m) || !(1..=31).contains(&d) {
        return None;
    }
    // Days from civil date (Howard Hinnant's algorithm).
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y.rem_euclid(400);
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146097 + doe - 719468;
    Some(days * 86400 + h * 3600 + min * 60 + sec)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_and_validates_urls() {
        assert_eq!(normalize_url(" https://m.example/ ").unwrap(), "https://m.example");
        assert_eq!(normalize_url("http://10.0.0.2:4533/rest").unwrap(), "http://10.0.0.2:4533");
        assert!(normalize_url("m.example").is_err());
        assert!(normalize_url("https://").is_err());
    }

    #[test]
    fn parses_dates() {
        assert_eq!(parse_iso8601("1970-01-01T00:00:00Z"), Some(0));
        assert_eq!(parse_iso8601("2000-02-29T00:00:00Z"), Some(951782400));
        assert_eq!(parse_iso8601("2024-03-01T12:00:00.0000000Z"), Some(1709294400));
        assert_eq!(parse_iso8601("garbage"), None);
    }

    #[test]
    fn missing_lyrics_are_asked_for_again_on_request() {
        let track: Track = serde_json::from_value(serde_json::json!({
            "source_id": format!("lyrics-test-{}", std::process::id()), "locator": {"Subsonic": "1"},
            "title": "", "artist": "", "album": "", "album_artist": "",
            "disc": 1, "number": 1, "secs": 0, "added": 0, "cover": null, "cover_id": null,
        }))
        .unwrap();
        let ask = |reply: Option<&str>| remembered(&track, "online", || Ok(reply.map(str::to_string))).unwrap();
        assert_eq!(ask(None), None);
        // Remembered as missing, though it is there by now.
        assert_eq!(ask(Some("made up")), None);
        forget_missing_lyrics(&track);
        assert_eq!(ask(Some("made up")).as_deref(), Some("made up"));
        // Found lyrics are not forgotten.
        forget_missing_lyrics(&track);
        assert_eq!(ask(None).as_deref(), Some("made up"));
        std::fs::remove_file(lyrics_cache(&track, "online").unwrap()).unwrap();
    }

    /// Timed to a song of over four minutes.
    const LONGER: &str = "[00:10.00]one\n[02:00.00]two\n[04:05.79]three";

    fn short_track(name: &str, locator: serde_json::Value) -> Track {
        serde_json::from_value(serde_json::json!({
            "source_id": format!("{name}-{}", std::process::id()), "locator": locator,
            "title": "Song", "artist": "First", "album": "", "album_artist": "",
            "disc": 1, "number": 1, "secs": 98, "added": 0, "cover": null, "cover_id": null,
        }))
        .unwrap()
    }

    #[test]
    fn saved_lyrics_of_a_longer_version_are_asked_for_again() {
        let track = short_track("lyrics-longer-test", serde_json::json!({"Subsonic": "1"}));
        let path = lyrics_cache(&track, "online").unwrap();
        std::fs::write(&path, LONGER).unwrap();
        std::fs::write(path.with_extension("checked3"), b"").unwrap();
        // Offline: the words will do, and the next time asks again.
        let offline = online_lyrics(&track, || anyhow::bail!("offline")).unwrap();
        assert_eq!(offline.as_deref(), Some("one\ntwo\nthree"));
        let right = "[00:05.00]one\n[00:40.00]two";
        let ask = |reply: &str| online_lyrics(&track, || Ok(Some(reply.to_string()))).unwrap();
        assert_eq!(ask(right).as_deref(), Some(right));
        // Asked once, then remembered.
        assert_eq!(ask("something else").as_deref(), Some(right));
        for file in [path.with_extension("checked3"), path] {
            std::fs::remove_file(file).unwrap();
        }
    }

    #[test]
    fn saved_lyrics_of_a_slowed_song_are_checked_once() {
        let mut track = short_track("lyrics-slowed-test", serde_json::json!({"Subsonic": "1"}));
        track.title = "Song (Slowed)".into();
        let path = lyrics_cache(&track, "online").unwrap();
        let saved = "[00:05.00]I walk alone\n[00:40.00]and you are in my mind";
        std::fs::write(&path, saved).unwrap();
        std::fs::write(path.with_extension("checked3"), b"").unwrap();
        let ask = |reply: &str| online_lyrics(&track, || Ok(Some(reply.to_string()))).unwrap();
        let first = ask("better");
        let second = ask("something else");
        for entry in std::fs::read_dir(path.parent().unwrap()).unwrap().flatten() {
            let stem = path.file_stem().unwrap().to_string_lossy().into_owned();
            if entry.file_name().to_string_lossy().starts_with(&stem) {
                std::fs::remove_file(entry.path()).unwrap();
            }
        }
        assert_eq!(first.as_deref(), Some("better"));
        assert_eq!(second.as_deref(), Some("better"));
    }

    #[test]
    fn a_files_own_lyrics_lose_times_that_outlast_it() {
        let dir = std::env::temp_dir().join(format!("symphh-longer-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("song.flac"), b"").unwrap();
        std::fs::write(dir.join("song.lrc"), LONGER).unwrap();
        let track = short_track("local", serde_json::json!({"File": dir.join("song.flac")}));
        let source: SourceConfig = serde_json::from_value(serde_json::json!({
            "id": track.source_id, "kind": {"type": "local", "path": dir},
        }))
        .unwrap();
        let found = lyrics(&source, &track, false, crate::config::LyricsChoice::Auto).unwrap().unwrap();
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!(found.text, "one\ntwo\nthree");
    }

    #[test]
    fn a_missing_cover_is_asked_for_again_after_a_week() {
        let dir = std::env::temp_dir().join(format!("symphh-covers-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("cover");
        assert!(wants_cover(&path));
        mark_no_cover(&path);
        assert!(!wants_cover(&path));
        let marker = std::fs::OpenOptions::new().write(true).open(path.with_extension(NO_COVER_MARK)).unwrap();
        marker.set_modified(std::time::SystemTime::now() - NO_COVER_FOR * 2).unwrap();
        assert!(wants_cover(&path));
        std::fs::write(&path, b"image").unwrap();
        assert!(!wants_cover(&path));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn only_the_exact_placeholder_is_rejected() {
        assert!(!is_placeholder(b""));
        // The right size alone is not enough.
        assert!(!is_placeholder(&vec![0u8; PLACEHOLDERS[0].0]));
    }

    /// Needs Navidrome's own files: put them in a folder and name it in
    /// SYMPHH_PLACEHOLDERS, then run with `--ignored`.
    #[test]
    #[ignore]
    fn recognises_navidromes_placeholders() {
        let dir = std::env::var("SYMPHH_PLACEHOLDERS").unwrap();
        let cached = std::env::temp_dir().join(format!("symphh-placeholder-test-{}", std::process::id()));
        for file in std::fs::read_dir(dir).unwrap() {
            let path = file.unwrap().path();
            assert!(is_placeholder(&std::fs::read(&path).unwrap()), "{}", path.display());
            // One cached earlier is removed and not asked for again.
            std::fs::copy(&path, &cached).unwrap();
            drop_cached_placeholders([cached.as_path()].into());
            assert!(!cached.exists() && !wants_cover(&cached));
            std::fs::remove_file(cached.with_extension(NO_COVER_MARK)).unwrap();
        }
    }

    #[test]
    fn connect_validates_before_touching_the_network() {
        let err = |url, user, pass| connect(ServerKind::Jellyfin, "id", url, user, pass).err().unwrap().to_string();
        assert!(err("example.org", "u", "p").contains("https://"));
        assert_eq!(err("https://example.org", " ", "p"), "Enter a username");
        assert_eq!(err("https://example.org", "u", ""), "Enter a password");
    }

    #[test]
    fn the_song_cache_drops_the_oldest_first_and_spares_what_is_kept() {
        let dir = std::env::temp_dir().join(format!("symphh-songs-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let start = std::time::SystemTime::now() - std::time::Duration::from_secs(1000);
        let song = |name: &str, age: u64| {
            let path = dir.join(name);
            std::fs::write(&path, vec![0u8; 1000]).unwrap();
            let file = std::fs::OpenOptions::new().write(true).open(&path).unwrap();
            file.set_modified(start + std::time::Duration::from_secs(age)).unwrap();
            path
        };
        let (oldest, old, new, newest) =
            (song("a.audio", 1), song("b.audio", 2), song("c.audio", 3), song("d.audio", 4));
        let partial = song("e.tmp", 0);
        // Room for two songs; the oldest is being played, so it stays and the next oldest go.
        let used = trim_songs(&dir, 2500, &[oldest.clone()]);
        assert_eq!(used, 2000);
        assert!(oldest.exists() && newest.exists());
        assert!(!old.exists() && !new.exists());
        assert!(partial.exists(), "a download in progress is left alone");
        // Nothing to do when it already fits.
        assert_eq!(trim_songs(&dir, 5000, &[]), 2000);
        // Emptying it.
        assert_eq!(trim_songs(&dir, 0, &[]), 0);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
