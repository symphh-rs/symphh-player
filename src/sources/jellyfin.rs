//! Jellyfin servers. Sign-in exchanges the password for an access token; only
//! the token is stored.

use std::time::Duration;

use anyhow::{Context as _, Result, anyhow};
use serde::Deserialize;

use super::parse_iso8601;
use super::subsonic::encode;
use crate::library::{Locator, Track};

const PAGE: usize = 500;
const MAX_STREAM_BYTES: u64 = 1024 * 1024 * 1024;

fn agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_connect(Some(Duration::from_secs(15)))
        .timeout_recv_response(Some(Duration::from_secs(60)))
        .build()
        .into()
}

/// The `Authorization` header Jellyfin expects. `device_id` is the source id.
fn auth_header(device_id: &str, token: Option<&str>) -> String {
    let mut header = format!(
        r#"MediaBrowser Client="symphh", Device="Desktop", DeviceId="{device_id}", Version="{}""#,
        env!("CARGO_PKG_VERSION")
    );
    if let Some(token) = token {
        header.push_str(&format!(r#", Token="{token}""#));
    }
    header
}

fn describe(base: &str, err: ureq::Error) -> anyhow::Error {
    match err {
        ureq::Error::StatusCode(401) => anyhow!("Wrong username or password, or the sign-in has expired."),
        ureq::Error::StatusCode(404) => anyhow!("{base} did not answer like a Jellyfin server. Check the address."),
        ureq::Error::StatusCode(code) => anyhow!("{base} answered with error {code}."),
        other => anyhow!("Could not reach {base}: {other}"),
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct AuthResult {
    user: AuthUser,
    access_token: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct AuthUser {
    id: String,
}

/// Returns `(user id, access token)`.
pub fn sign_in(base: &str, device_id: &str, username: &str, password: &str) -> Result<(String, String)> {
    let body = serde_json::json!({ "Username": username, "Pw": password }).to_string();
    let text = agent()
        .post(&format!("{base}/Users/AuthenticateByName"))
        .header("Authorization", &auth_header(device_id, None))
        .header("Content-Type", "application/json")
        .send(body)
        .map_err(|e| describe(base, e))?
        .body_mut()
        .read_to_string()
        .map_err(|e| anyhow!("Reading the reply from {base} failed: {e}"))?;
    let auth: AuthResult = serde_json::from_str(&text)
        .map_err(|_| anyhow!("{base} did not answer like a Jellyfin server. Check the address."))?;
    Ok((auth.user.id, auth.access_token))
}

pub struct Client {
    base: String,
    user_id: String,
    auth: String,
    agent: ureq::Agent,
}

impl Client {
    /// Client for a saved source, using its stored token.
    pub fn for_source(source_id: &str, base: &str, user_id: &str) -> Result<Self> {
        let token = crate::secrets::get(source_id)?
            .context("No saved sign-in for this server. Remove the source and add it again.")?;
        Ok(Self {
            base: base.to_string(),
            user_id: user_id.to_string(),
            auth: auth_header(source_id, Some(&token)),
            agent: agent(),
        })
    }

    fn get(&self, path_and_query: &str, limit: u64) -> Result<Vec<u8>> {
        self.agent
            .get(&format!("{}{path_and_query}", self.base))
            .header("Authorization", &self.auth)
            .call()
            .map_err(|e| describe(&self.base, e))?
            .body_mut()
            .with_config()
            .limit(limit)
            .read_to_vec()
            .map_err(|e| anyhow!("Download from {} failed: {e}", self.base))
    }

    pub fn all_tracks(&self, source_id: &str) -> Result<Vec<Track>> {
        let mut tracks = Vec::new();
        loop {
            let bytes = self.get(
                &format!(
                    "/Items?userId={}&IncludeItemTypes=Audio&Recursive=true&Fields=DateCreated,MediaSources\
                     &SortBy=SortName&StartIndex={}&Limit={PAGE}",
                    encode(&self.user_id),
                    tracks.len(),
                ),
                64 * 1024 * 1024,
            )?;
            let items = parse_items(&bytes)?;
            let count = items.len();
            tracks.extend(items.into_iter().map(|i| i.into_track(source_id)));
            if count < PAGE {
                return Ok(tracks);
            }
        }
    }

    /// The original audio file, untranscoded.
    pub fn download(&self, item_id: &str) -> Result<Vec<u8>> {
        self.get(&format!("/Audio/{}/stream?static=true", encode(item_id)), MAX_STREAM_BYTES)
    }

    /// Lyrics as LRC-style text (timed when the server has timings), or `None`.
    pub fn lyrics(&self, item_id: &str) -> Result<Option<String>> {
        // The server answers 404 when a track has no lyrics.
        let Ok(bytes) = self.get(&format!("/Audio/{}/Lyrics", encode(item_id)), 8 * 1024 * 1024) else {
            return Ok(None);
        };
        let Ok(page) = serde_json::from_slice::<LyricsPage>(&bytes) else { return Ok(None) };
        let text: Vec<String> = page
            .lyrics
            .into_iter()
            .map(|line| match line.start {
                // One tick is 100 nanoseconds.
                Some(ticks) => {
                    let ms = ticks / 10_000;
                    format!("[{}:{:05.2}]{}", ms / 60_000, (ms % 60_000) as f32 / 1000., line.text)
                }
                None => line.text,
            })
            .collect();
        Ok((!text.is_empty()).then(|| text.join("\n")))
    }

    pub fn cover(&self, item_id: &str) -> Result<Vec<u8>> {
        self.get(&format!("/Items/{}/Images/Primary?maxWidth=400", encode(item_id)), 32 * 1024 * 1024)
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct LyricsPage {
    #[serde(default)]
    lyrics: Vec<LyricsRow>,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct LyricsRow {
    #[serde(default)]
    text: String,
    start: Option<u64>,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct ItemsPage {
    #[serde(default)]
    items: Vec<Item>,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Item {
    id: String,
    #[serde(default)]
    name: String,
    album: Option<String>,
    album_id: Option<String>,
    album_artist: Option<String>,
    #[serde(default)]
    artists: Vec<String>,
    index_number: Option<u32>,
    parent_index_number: Option<u32>,
    run_time_ticks: Option<u64>,
    date_created: Option<String>,
    album_primary_image_tag: Option<String>,
    #[serde(default)]
    image_tags: std::collections::HashMap<String, String>,
    #[serde(default)]
    media_sources: Vec<MediaSource>,
    /// The server's loudness correction for this track, in decibels.
    normalization_gain: Option<f32>,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct MediaSource {
    /// Bits per second.
    bitrate: Option<u64>,
    /// File type, such as "flac".
    container: Option<String>,
    #[serde(default)]
    media_streams: Vec<MediaStream>,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct MediaStream {
    /// "Audio" for the stream we care about.
    #[serde(rename = "Type")]
    kind: Option<String>,
    bit_depth: Option<u8>,
    sample_rate: Option<u32>,
}

impl Item {
    fn into_track(self, source_id: &str) -> Track {
        let text = |v: Option<String>, fallback: &str| {
            v.map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).unwrap_or_else(|| fallback.to_string())
        };
        let artist = if self.artists.is_empty() { "Unknown artist".to_string() } else { self.artists.join(", ") };
        // Prefer the album's image, so one download covers the whole album.
        let cover_id = match (&self.album_id, &self.album_primary_image_tag) {
            (Some(album_id), Some(_)) => Some(album_id.clone()),
            _ if self.image_tags.contains_key("Primary") => Some(self.id.clone()),
            _ => None,
        };
        let source = self.media_sources.first();
        let audio = source.and_then(|s| s.media_streams.iter().find(|m| m.kind.as_deref() == Some("Audio")));
        let cover = cover_id
            .as_ref()
            .and_then(|id| super::cover_path(&format!("jellyfin\n{source_id}\n{id}")).ok());
        Track {
            source_id: source_id.to_string(),
            locator: Locator::Jellyfin(self.id),
            title: text(Some(self.name), "Untitled"),
            album: text(self.album, "Unknown album"),
            album_artist: text(self.album_artist, &artist),
            artist,
            disc: self.parent_index_number.unwrap_or(1),
            number: self.index_number.unwrap_or(0),
            // One tick is 100 nanoseconds.
            secs: (self.run_time_ticks.unwrap_or(0) / 10_000_000) as u32,
            added: self.date_created.as_deref().and_then(parse_iso8601).unwrap_or(0),
            cover,
            cover_id,
            bitrate: source.and_then(|s| s.bitrate).map(|b| (b / 1000) as u32).filter(|b| *b > 0),
            format: source.and_then(|s| s.container.clone()).map(|c| c.to_uppercase()).filter(|c| !c.is_empty()),
            bit_depth: audio.and_then(|a| a.bit_depth).filter(|b| *b > 0),
            sample_rate: audio.and_then(|a| a.sample_rate).filter(|r| *r > 0),
            gain_track: self.normalization_gain,
            gain_album: None,
        }
    }
}

fn parse_items(bytes: &[u8]) -> Result<Vec<Item>> {
    let page: ItemsPage = serde_json::from_slice(bytes)
        .map_err(|_| anyhow!("The server did not answer like a Jellyfin server. Check the address."))?;
    Ok(page.items)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_the_auth_header() {
        let h = auth_header("src-1", Some("tok"));
        assert!(h.starts_with(r#"MediaBrowser Client="symphh", Device="Desktop", DeviceId="src-1""#));
        assert!(h.ends_with(r#", Token="tok""#));
        assert!(!auth_header("src-1", None).contains("Token"));
    }

    #[test]
    fn parses_sign_in() {
        let auth: AuthResult =
            serde_json::from_str(r#"{"User":{"Id":"u1","Name":"x"},"AccessToken":"t1","ServerId":"s"}"#).unwrap();
        assert_eq!((auth.user.id.as_str(), auth.access_token.as_str()), ("u1", "t1"));
    }

    #[test]
    fn parses_items() {
        let json = br#"{"Items":[
            {"Id":"i1","Name":"Song","Album":"Alb","AlbumId":"a1","AlbumArtist":"AA","Artists":["One","Two"],
             "IndexNumber":4,"ParentIndexNumber":2,"RunTimeTicks":2150000000,
             "DateCreated":"2024-03-01T12:00:00.0000000Z","AlbumPrimaryImageTag":"x","ImageTags":{},
             "MediaSources":[{"Bitrate":900000,"Container":"flac","MediaStreams":[
                {"Type":"EmbeddedImage"},{"Type":"Audio","BitDepth":24,"SampleRate":96000}]}]},
            {"Id":"i2","Name":"Solo","ImageTags":{"Primary":"y"}},
            {"Id":"i3"}
        ],"TotalRecordCount":3}"#;
        let mut items = parse_items(json).unwrap().into_iter();
        let t = items.next().unwrap().into_track("src");
        assert_eq!(t.locator, Locator::Jellyfin("i1".into()));
        assert_eq!((t.title.as_str(), t.artist.as_str(), t.album_artist.as_str()), ("Song", "One, Two", "AA"));
        assert_eq!((t.disc, t.number, t.secs, t.added), (2, 4, 215, 1709294400));
        assert_eq!(t.cover_id.as_deref(), Some("a1"));
        assert_eq!(t.quality(None).as_deref(), Some("FLAC / 24 bit / 900 kbps / 96 kHz"));
        let solo = items.next().unwrap().into_track("src");
        assert_eq!(solo.cover_id.as_deref(), Some("i2"));
        assert_eq!(solo.album_artist, "Unknown artist");
        let bare = items.next().unwrap().into_track("src");
        assert_eq!((bare.title.as_str(), bare.cover_id), ("Untitled", None));
        assert!(parse_items(b"<html>").is_err());
    }
}
