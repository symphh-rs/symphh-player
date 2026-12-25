//! Subsonic / OpenSubsonic servers: Navidrome, Gonic, Airsonic and others.
//!
//! Auth uses the token scheme: `t = md5(password + salt)`. We keep only the
//! salt and token, so the password itself is never stored.

use std::time::Duration;

use anyhow::{Context as _, Result, anyhow, bail};

use super::parse_iso8601;
use serde::Deserialize;

use crate::library::{Locator, Track};

const API_VERSION: &str = "1.16.1";
const CLIENT_NAME: &str = "symphh";
const PAGE: usize = 500;
/// Largest audio file we will download to play.
const MAX_STREAM_BYTES: u64 = 1024 * 1024 * 1024;
/// How long the body of one JSON reply may take. Without a limit, a connection
/// that goes silent part-way would be waited for without end.
const JSON_BODY_TIME: Duration = Duration::from_secs(3 * 60);

#[derive(Clone, Debug, PartialEq)]
pub struct Credentials {
    pub salt: String,
    pub token: String,
}

impl Credentials {
    pub fn from_password(password: &str) -> Self {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let salt = format!("{:x}", md5::compute(format!("{nanos}-{}", std::process::id())));
        Self::with_salt(password, &salt[..16])
    }

    fn with_salt(password: &str, salt: &str) -> Self {
        Self { salt: salt.to_string(), token: format!("{:x}", md5::compute(format!("{password}{salt}"))) }
    }

    pub fn to_secret(&self) -> String {
        format!("{}:{}", self.salt, self.token)
    }

    pub fn from_secret(secret: &str) -> Result<Self> {
        let (salt, token) = secret.split_once(':').context("stored Subsonic secret is malformed")?;
        Ok(Self { salt: salt.to_string(), token: token.to_string() })
    }
}

pub(super) fn encode(value: &str) -> String {
    let mut out = String::new();
    for b in value.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => out.push(b as char),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

/// One of the playlists a server keeps.
#[derive(Clone, Debug, PartialEq)]
pub struct PlaylistInfo {
    pub id: String,
    pub name: String,
    /// How many songs the server says it has.
    pub songs: usize,
    /// Filled by the server from rules, as Navidrome's smart playlists are.
    pub smart: bool,
}

/// The server has no such thing any more (error 70), which is not a failure to reach it.
#[derive(Debug)]
pub struct Missing;

impl std::fmt::Display for Missing {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("The server no longer has this.")
    }
}

impl std::error::Error for Missing {}

pub struct Client {
    base: String,
    username: String,
    credentials: Credentials,
    agent: ureq::Agent,
}

impl Client {
    pub fn new(base: &str, username: &str, credentials: Credentials) -> Self {
        let agent = ureq::Agent::config_builder()
            .timeout_connect(Some(Duration::from_secs(15)))
            .timeout_recv_response(Some(Duration::from_secs(60)))
            .build()
            .into();
        Self { base: base.to_string(), username: username.to_string(), credentials, agent }
    }

    /// Client for a saved source, using its stored secret.
    pub fn for_source(source_id: &str, base: &str, username: &str) -> Result<Self> {
        let secret = crate::secrets::get(source_id)?
            .context("No saved sign-in for this server. Remove the source and add it again.")?;
        Ok(Self::new(base, username, Credentials::from_secret(&secret)?))
    }

    pub fn url(&self, endpoint: &str, params: &[(&str, &str)]) -> String {
        let mut url = format!(
            "{}/rest/{endpoint}.view?u={}&t={}&s={}&v={API_VERSION}&c={CLIENT_NAME}&f=json",
            self.base,
            encode(&self.username),
            encode(&self.credentials.token),
            encode(&self.credentials.salt),
        );
        for (k, v) in params {
            url.push_str(&format!("&{k}={}", encode(v)));
        }
        url
    }

    fn get_json(&self, endpoint: &str, params: &[(&str, &str)]) -> Result<Response> {
        let text = self
            .agent
            .get(&self.url(endpoint, params))
            .config()
            .timeout_recv_body(Some(JSON_BODY_TIME))
            .build()
            .call()
            .map_err(|e| anyhow!("Could not reach {}: {e}", self.base))?
            .body_mut()
            .with_config()
            .limit(64 * 1024 * 1024)
            .read_to_string()
            .map_err(|e| anyhow!("Reading the reply from {} failed: {e}", self.base))?;
        parse_response(&text)
    }

    /// Check the address and sign-in.
    pub fn ping(&self) -> Result<()> {
        self.get_json("ping", &[]).map(|_| ())
    }

    /// Every song on the server, via paged `search3` with an empty query.
    pub fn all_tracks(&self, source_id: &str) -> Result<Vec<Track>> {
        let mut tracks = Vec::new();
        let mut offset = 0usize;
        loop {
            let response = self.get_json(
                "search3",
                &[
                    ("query", "\"\""),
                    ("artistCount", "0"),
                    ("albumCount", "0"),
                    ("songCount", &PAGE.to_string()),
                    ("songOffset", &offset.to_string()),
                ],
            )?;
            let songs = response.search_result3.map(|r| r.song).unwrap_or_default();
            let count = songs.len();
            tracks.extend(songs.into_iter().map(|s| s.into_track(source_id)));
            if count < PAGE {
                return Ok(tracks);
            }
            offset += count;
        }
    }

    /// The playlists this user can see on the server.
    pub fn playlists(&self) -> Result<Vec<PlaylistInfo>> {
        self.get_json("getPlaylists", &[]).map(playlists_from)
    }

    /// One playlist and its songs in the server's order, or `None` when the
    /// server no longer has it.
    pub fn playlist(&self, id: &str, source_id: &str) -> Result<Option<(PlaylistInfo, Vec<Track>)>> {
        match self.get_json("getPlaylist", &[("id", id)]) {
            Ok(response) => Ok(playlist_from(response, source_id)),
            Err(err) if err.is::<Missing>() => Ok(None),
            Err(err) => Err(err),
        }
    }

    fn get_bytes(&self, endpoint: &str, params: &[(&str, &str)], limit: u64) -> Result<Vec<u8>> {
        let mut response = self
            .agent
            .get(&self.url(endpoint, params))
            .call()
            .map_err(|e| anyhow!("Could not reach {}: {e}", self.base))?;
        // Errors come back as JSON with a 200 status instead of the file.
        let is_json = response
            .headers()
            .get("content-type")
            .and_then(|v| v.to_str().ok())
            .is_some_and(|v| v.contains("json"));
        let bytes = response
            .body_mut()
            .with_config()
            .limit(limit)
            .read_to_vec()
            .map_err(|e| anyhow!("Download from {} failed: {e}", self.base))?;
        if is_json {
            parse_response(&String::from_utf8_lossy(&bytes))?;
            bail!("{} sent no data", self.base);
        }
        Ok(bytes)
    }

    /// Download a song's audio in its original format.
    pub fn download(&self, song_id: &str) -> Result<Vec<u8>> {
        self.get_bytes("stream", &[("id", song_id), ("format", "raw")], MAX_STREAM_BYTES)
    }

    /// Lyrics as LRC-style text (timed when the server has timings), or `None`.
    /// Uses OpenSubsonic's `getLyricsBySongId`; older servers have no lyrics.
    pub fn lyrics(&self, song_id: &str) -> Result<Option<String>> {
        let Ok(response) = self.get_json("getLyricsBySongId", &[("id", song_id)]) else {
            return Ok(None);
        };
        let Some(lyrics) = response.lyrics_list.and_then(|l| l.structured_lyrics.into_iter().next()) else {
            return Ok(None);
        };
        let text: Vec<String> = lyrics
            .line
            .into_iter()
            .map(|line| match line.start {
                Some(ms) => format!("[{}:{:05.2}]{}", ms / 60_000, (ms % 60_000) as f32 / 1000., line.value),
                None => line.value,
            })
            .collect();
        Ok((!text.is_empty()).then(|| text.join("\n")))
    }

    pub fn cover(&self, cover_id: &str) -> Result<Vec<u8>> {
        self.get_bytes("getCoverArt", &[("id", cover_id), ("size", "400")], 32 * 1024 * 1024)
    }
}

#[derive(Deserialize)]
struct Envelope {
    #[serde(rename = "subsonic-response")]
    response: Response,
}

#[derive(Deserialize)]
struct Response {
    status: String,
    error: Option<ApiError>,
    #[serde(rename = "searchResult3")]
    search_result3: Option<SearchResult>,
    #[serde(rename = "lyricsList")]
    lyrics_list: Option<LyricsList>,
    playlists: Option<Playlists>,
    playlist: Option<PlaylistReply>,
}

#[derive(Deserialize)]
struct Playlists {
    #[serde(default)]
    playlist: Vec<PlaylistReply>,
}

/// A playlist as sent: `getPlaylists` leaves out the songs.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct PlaylistReply {
    id: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    song_count: usize,
    /// Only sent for playlists the server fills from rules.
    valid_until: Option<String>,
    #[serde(default)]
    entry: Vec<Song>,
}

impl PlaylistReply {
    fn info(&self) -> PlaylistInfo {
        let name = self.name.trim();
        PlaylistInfo {
            id: self.id.clone(),
            name: if name.is_empty() { "Untitled playlist" } else { name }.to_string(),
            songs: self.song_count,
            smart: self.valid_until.is_some(),
        }
    }
}

#[derive(Deserialize)]
struct LyricsList {
    #[serde(rename = "structuredLyrics", default)]
    structured_lyrics: Vec<StructuredLyrics>,
}

#[derive(Deserialize)]
struct StructuredLyrics {
    #[serde(default)]
    line: Vec<LyricsLine>,
}

#[derive(Deserialize)]
struct LyricsLine {
    /// Milliseconds from the start, when the lyrics are synced.
    start: Option<u64>,
    #[serde(default)]
    value: String,
}

#[derive(Deserialize)]
struct ApiError {
    #[serde(default)]
    code: i64,
    #[serde(default)]
    message: String,
}

#[derive(Deserialize)]
struct SearchResult {
    #[serde(default)]
    song: Vec<Song>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Song {
    id: String,
    #[serde(default)]
    title: String,
    artist: Option<String>,
    album: Option<String>,
    display_album_artist: Option<String>,
    track: Option<u32>,
    disc_number: Option<u32>,
    duration: Option<u32>,
    created: Option<String>,
    cover_art: Option<String>,
    /// kbit/s.
    bit_rate: Option<u32>,
    /// File extension, such as "flac".
    suffix: Option<String>,
    /// Bits per sample and samples per second (OpenSubsonic servers).
    bit_depth: Option<u8>,
    sampling_rate: Option<u32>,
    replay_gain: Option<ReplayGain>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ReplayGain {
    track_gain: Option<f32>,
    album_gain: Option<f32>,
}

impl Song {
    fn into_track(self, source_id: &str) -> Track {
        let text = |v: Option<String>, fallback: &str| {
            v.map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).unwrap_or_else(|| fallback.to_string())
        };
        let artist = text(self.artist, "Unknown artist");
        let cover = self
            .cover_art
            .as_ref()
            .and_then(|id| crate::sources::cover_path(&format!("subsonic\n{source_id}\n{id}")).ok());
        Track {
            source_id: source_id.to_string(),
            locator: Locator::Subsonic(self.id),
            title: text(Some(self.title), "Untitled"),
            album: text(self.album, "Unknown album"),
            album_artist: text(self.display_album_artist, &artist),
            artist,
            disc: self.disc_number.unwrap_or(1),
            number: self.track.unwrap_or(0),
            secs: self.duration.unwrap_or(0),
            added: self.created.as_deref().and_then(parse_iso8601).unwrap_or(0),
            cover,
            cover_id: self.cover_art,
            bitrate: self.bit_rate.filter(|b| *b > 0),
            format: self.suffix.map(|s| s.to_uppercase()).filter(|s| !s.is_empty()),
            bit_depth: self.bit_depth.filter(|b| *b > 0),
            sample_rate: self.sampling_rate.filter(|r| *r > 0),
            gain_track: self.replay_gain.as_ref().and_then(|g| g.track_gain),
            gain_album: self.replay_gain.as_ref().and_then(|g| g.album_gain),
        }
    }
}

fn playlists_from(response: Response) -> Vec<PlaylistInfo> {
    response.playlists.map(|p| p.playlist.iter().map(PlaylistReply::info).collect()).unwrap_or_default()
}

fn playlist_from(response: Response, source_id: &str) -> Option<(PlaylistInfo, Vec<Track>)> {
    let playlist = response.playlist?;
    let info = playlist.info();
    Some((info, playlist.entry.into_iter().map(|s| s.into_track(source_id)).collect()))
}

fn parse_response(text: &str) -> Result<Response> {
    let envelope: Envelope = serde_json::from_str(text)
        .map_err(|_| anyhow!("The server did not answer like a Subsonic server. Check the address."))?;
    let response = envelope.response;
    if response.status != "ok" {
        let (code, message) = response.error.map(|e| (e.code, e.message)).unwrap_or((0, String::new()));
        return Err(match code {
            40 | 41 => anyhow!("Wrong username or password."),
            70 => anyhow::Error::new(Missing),
            _ if message.is_empty() => anyhow!("The server refused the request (code {code})."),
            _ => anyhow!("Server error: {message}"),
        });
    }
    Ok(response)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn token_matches_the_subsonic_spec_example() {
        // From the Subsonic API docs: password "sesame", salt "c19b2d".
        let c = Credentials::with_salt("sesame", "c19b2d");
        assert_eq!(c.token, "26719a1196d2a940705a59634eb18eab");
        assert_eq!(Credentials::from_secret(&c.to_secret()).unwrap(), c);
    }

    #[test]
    fn builds_encoded_urls() {
        let client = Client::new("https://m.example", "a b", Credentials { salt: "s".into(), token: "t".into() });
        assert_eq!(
            client.url("stream", &[("id", "x/1&y")]),
            "https://m.example/rest/stream.view?u=a%20b&t=t&s=s&v=1.16.1&c=symphh&f=json&id=x%2F1%26y"
        );
    }

    #[test]
    fn parses_songs() {
        let json = r#"{"subsonic-response":{"status":"ok","version":"1.16.1","searchResult3":{"song":[
            {"id":"42","title":"Song","artist":"Art","album":"Alb","track":3,"discNumber":2,
             "duration":215,"created":"2024-03-01T12:00:00.000Z","coverArt":"al-7","isDir":false,
             "bitRate":1411,"suffix":"flac","bitDepth":16,"samplingRate":44100,
             "replayGain":{"trackGain":-7.2,"albumGain":-6.1,"trackPeak":0.98}},
            {"id":"43","title":""}
        ]}}}"#;
        let songs = parse_response(json).unwrap().search_result3.unwrap().song;
        assert_eq!(songs.len(), 2);
        let mut it = songs.into_iter();
        let t = it.next().unwrap().into_track("src");
        assert_eq!(t.locator, Locator::Subsonic("42".into()));
        assert_eq!((t.title.as_str(), t.artist.as_str(), t.album.as_str()), ("Song", "Art", "Alb"));
        assert_eq!((t.disc, t.number, t.secs), (2, 3, 215));
        assert_eq!(t.album_artist, "Art");
        assert_eq!(t.added, 1709294400);
        assert_eq!(t.cover_id.as_deref(), Some("al-7"));
        assert_eq!((t.bitrate, t.format.as_deref()), (Some(1411), Some("FLAC")));
        assert_eq!(t.quality(None).as_deref(), Some("FLAC / 16 bit / 1411 kbps / 44.1 kHz"));
        assert_eq!((t.gain_track, t.gain_album), (Some(-7.2), Some(-6.1)));
        let bare = it.next().unwrap().into_track("src");
        assert_eq!((bare.title.as_str(), bare.artist.as_str()), ("Untitled", "Unknown artist"));
    }

    #[test]
    fn empty_result_and_errors() {
        let empty = r#"{"subsonic-response":{"status":"ok","searchResult3":{}}}"#;
        assert!(parse_response(empty).unwrap().search_result3.unwrap().song.is_empty());
        let wrong = r#"{"subsonic-response":{"status":"failed","error":{"code":40,"message":"Wrong username or password"}}}"#;
        assert_eq!(parse_response(wrong).err().unwrap().to_string(), "Wrong username or password.");
        assert!(parse_response("<html>").is_err());
    }

    #[test]
    fn parses_the_list_of_playlists() {
        let json = r#"{"subsonic-response":{"status":"ok","playlists":{"playlist":[
            {"id":"p1","name":"Recently added","songCount":50,"duration":12000,"readonly":true,
             "validUntil":"2026-12-26T10:00:05Z"},
            {"id":"p2","name":"Road trip","songCount":41,"owner":"someone","public":true,"readonly":false},
            {"id":"p3"}
        ]}}}"#;
        let info = |id: &str, name: &str, songs, smart| PlaylistInfo { id: id.into(), name: name.into(), songs, smart };
        assert_eq!(
            playlists_from(parse_response(json).unwrap()),
            vec![
                info("p1", "Recently added", 50, true),
                info("p2", "Road trip", 41, false),
                info("p3", "Untitled playlist", 0, false),
            ]
        );
        let none = r#"{"subsonic-response":{"status":"ok","playlists":{}}}"#;
        assert!(playlists_from(parse_response(none).unwrap()).is_empty());
        let absent = r#"{"subsonic-response":{"status":"ok"}}"#;
        assert!(playlists_from(parse_response(absent).unwrap()).is_empty());
    }

    #[test]
    fn a_playlist_keeps_the_servers_order_and_its_repeats() {
        let json = r#"{"subsonic-response":{"status":"ok","playlist":{"id":"p1","name":"Mix","songCount":3,
            "validUntil":"2026-12-26T10:00:05Z","entry":[
            {"id":"42","title":"One","artist":"Art","album":"Alb","duration":200},
            {"id":"43"},
            {"id":"42","title":"One","artist":"Art","album":"Alb","duration":200}
        ]}}}"#;
        let (info, tracks) = playlist_from(parse_response(json).unwrap(), "src").unwrap();
        assert_eq!(info, PlaylistInfo { id: "p1".into(), name: "Mix".into(), songs: 3, smart: true });
        let ids: Vec<_> = tracks.iter().map(|t| t.locator.clone()).collect();
        assert_eq!(ids, ["42", "43", "42"].map(|id| Locator::Subsonic(id.into())));
        assert_eq!(tracks[1].title, "Untitled");
        assert!(tracks.iter().all(|t| t.source_id == "src"));
    }

    #[test]
    fn an_empty_playlist_and_one_the_server_lost() {
        let empty = r#"{"subsonic-response":{"status":"ok","playlist":{"id":"p9","name":"Empty","songCount":0}}}"#;
        let (info, tracks) = playlist_from(parse_response(empty).unwrap(), "src").unwrap();
        assert_eq!((info.name.as_str(), info.smart, tracks.len()), ("Empty", false, 0));
        let gone = r#"{"subsonic-response":{"status":"failed","error":{"code":70,"message":"playlist not found"}}}"#;
        assert!(parse_response(gone).err().unwrap().is::<Missing>());
    }

    #[test]
    fn asks_a_server_for_its_playlists() {
        // A stand-in server on this machine: it answers each request with the
        // next reply and records what was asked.
        use std::io::{Read, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let replies = [
            r#"{"subsonic-response":{"status":"ok","playlists":{"playlist":[{"id":"p 1","name":"Mix","songCount":1}]}}}"#,
            r#"{"subsonic-response":{"status":"ok","playlist":{"id":"p 1","name":"Mix","songCount":1,"entry":[{"id":"42"}]}}}"#,
            r#"{"subsonic-response":{"status":"failed","error":{"code":70,"message":"not found"}}}"#,
        ];
        let server = std::thread::spawn(move || {
            let mut asked = Vec::new();
            for reply in replies {
                let (mut stream, _) = listener.accept().unwrap();
                let mut request = [0u8; 4096];
                let read = stream.read(&mut request).unwrap();
                asked.push(String::from_utf8_lossy(&request[..read]).lines().next().unwrap_or("").to_string());
                write!(
                    stream,
                    "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{reply}",
                    reply.len()
                )
                .unwrap();
            }
            asked
        });
        let mut client = Client::new(&base, "me", Credentials { salt: "s".into(), token: "t".into() });
        // A proxy set on this machine must not come between the two.
        client.agent = ureq::Agent::config_builder().proxy(None).build().into();
        assert_eq!(client.playlists().unwrap().len(), 1);
        let (_, tracks) = client.playlist("p 1", "src").unwrap().unwrap();
        assert_eq!(tracks.len(), 1);
        assert!(client.playlist("gone", "src").unwrap().is_none());
        let asked = server.join().unwrap();
        assert!(asked[0].starts_with("GET /rest/getPlaylists.view?"), "{}", asked[0]);
        assert!(asked[1].starts_with("GET /rest/getPlaylist.view?") && asked[1].contains("&id=p%201"), "{}", asked[1]);
        assert!(asked.iter().all(|line| line.starts_with("GET ")));
    }
}
