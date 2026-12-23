//! Online cover art for albums whose source has none: MusicBrainz finds the
//! album, the Cover Art Archive serves its front cover. Both are free, open
//! services. Only the album's artist and title are sent.

use std::time::Duration;

use anyhow::{Context as _, Result};
use serde::Deserialize;

use super::lrclib::{bare, same};
use super::subsonic::encode;

/// MusicBrainz asks clients to stay at or under one request a second.
pub const PAUSE: Duration = Duration::from_millis(1100);

#[derive(Deserialize)]
struct Search {
    #[serde(rename = "release-groups", default)]
    release_groups: Vec<ReleaseGroup>,
}

#[derive(Deserialize)]
struct ReleaseGroup {
    id: String,
    #[serde(default)]
    title: String,
    #[serde(default)]
    score: u32,
}

fn agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(20)))
        .user_agent(concat!("symphh/", env!("CARGO_PKG_VERSION")))
        .build()
        .into()
}

/// Everyone credited, the whole credit first: servers join several artists
/// into one text ("A • B, C"), which as a single name matches nothing. Some
/// names contain these separators too, so the whole is always kept.
fn artists(credit: &str) -> Vec<&str> {
    let mut names = vec![credit.trim()];
    let mut parts = vec![credit];
    for separator in ["•", ";", ",", "/", " & ", " feat. ", " ft. ", " x "] {
        parts = parts.into_iter().flat_map(|p| p.split(separator)).collect();
    }
    for part in parts.into_iter().map(str::trim) {
        if !part.is_empty() && !names.contains(&part) {
            names.push(part);
        }
    }
    // The first few are plenty, and keep the address short.
    names.truncate(8);
    names
}

/// The search URL for an album: its title, with or without an edition note
/// such as "(Deluxe)", by any of its artists. Quotes are dropped so names
/// can't break the query.
fn search_url(artist: &str, album: &str) -> String {
    let any = |field: &str, names: &[&str]| {
        let terms: Vec<String> =
            names.iter().map(|n| format!(r#"{field}:"{}""#, n.replace(['"', '\\'], " "))).collect();
        format!("({})", terms.join(" OR "))
    };
    let mut titles = vec![album];
    let short = bare(album);
    if !short.is_empty() && short != album {
        titles.push(short);
    }
    let query = format!("{} AND {}", any("releasegroup", &titles), any("artist", &artists(artist)));
    format!("https://musicbrainz.org/ws/2/release-group/?query={}&fmt=json&limit=5", encode(&query))
}

/// Ids of confident matches for `album`, best first: the same title, then the
/// title without its edition note, then a high-scoring longer title.
fn matches(body: &str, album: &str) -> Result<Vec<String>> {
    let search: Search = serde_json::from_str(body).context("unexpected reply from MusicBrainz")?;
    let mut found: Vec<(u8, String)> = search
        .release_groups
        .into_iter()
        .filter_map(|g| {
            let rank = if same(&g.title, album) {
                0
            } else if same(&g.title, bare(album)) {
                1
            } else if g.score >= 90 && g.title.to_lowercase().contains(&album.to_lowercase()) {
                2
            } else {
                return None;
            };
            Some((rank, g.id))
        })
        .collect();
    found.sort_by_key(|(rank, _)| *rank);
    Ok(found.into_iter().map(|(_, id)| id).collect())
}

/// Ask for `url`, trying again on trouble that soon passes: MusicBrainz is
/// often briefly too busy (503), and some of the Cover Art Archive's servers
/// answer with the wrong certificate, where another connection works.
fn get(agent: &ureq::Agent, url: &str) -> Result<ureq::http::Response<ureq::Body>, ureq::Error> {
    for _ in 0..9 {
        let wait = match agent.get(url).call() {
            Err(ureq::Error::StatusCode(503)) => 2000,
            Err(ureq::Error::Io(_) | ureq::Error::Tls(_) | ureq::Error::Rustls(_)) => 400,
            reply => return reply,
        };
        std::thread::sleep(Duration::from_millis(wait));
    }
    agent.get(url).call()
}

/// The front cover for an album, or `None` if no confident match has one.
/// An error means the services could not be asked, which says nothing about
/// whether a cover exists.
pub fn fetch(artist: &str, album: &str) -> Result<Option<Vec<u8>>> {
    let agent = agent();
    let body = get(&agent, &search_url(artist, album))?.body_mut().read_to_string()?;
    for id in matches(&body, album)? {
        let url = format!("https://coverartarchive.org/release-group/{id}/front-500");
        let bytes = match get(&agent, &url) {
            Ok(mut reply) => reply.body_mut().with_config().limit(16 * 1024 * 1024).read_to_vec()?,
            // This release has no front cover; the next match may.
            Err(ureq::Error::StatusCode(404)) => continue,
            Err(err) => return Err(err.into()),
        };
        if !bytes.is_empty() {
            return Ok(Some(bytes));
        }
    }
    Ok(None)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_a_safe_search_url() {
        let url = search_url("AC/DC", r#"Back "in" Black"#);
        assert!(url.starts_with("https://musicbrainz.org/ws/2/release-group/?query=%28releasegroup%3A%22Back%20%20in%20%20Black%22%29"));
        assert!(url.contains("artist%3A%22AC%2FDC%22"));
        assert!(url.ends_with("&fmt=json&limit=5"));
    }

    #[test]
    fn looks_for_each_credited_artist() {
        assert_eq!(artists("Tame Impala"), ["Tame Impala"]);
        assert_eq!(artists("A Band • B, C & D"), ["A Band • B, C & D", "A Band", "B", "C", "D"]);
        assert_eq!(artists("Simon & Garfunkel")[0], "Simon & Garfunkel");
        assert!(search_url("A Band • B", "Title").contains("OR%20artist%3A%22B%22"));
    }

    #[test]
    fn keeps_only_confident_matches_best_first() {
        let body = r#"{"release-groups":[
            {"id":"longer","title":"Discovery (Deluxe) Extras","score":100},
            {"id":"other","title":"Rediscovery Tour","score":95},
            {"id":"plain","title":"Discovery","score":80},
            {"id":"exact","title":"discovery (deluxe)","score":70}]}"#;
        assert_eq!(matches(body, "Discovery (Deluxe)").unwrap(), ["exact", "plain", "longer"]);
        assert!(matches(r#"{"release-groups":[]}"#, "x").unwrap().is_empty());
        assert!(matches("not json", "x").is_err());
    }

    /// Asks the real services; run with `--ignored`.
    #[test]
    #[ignore]
    fn finds_real_covers() {
        let albums = [
            ("Daft Punk", "Discovery"),
            ("VALORANT Music • Grabbitz • Oli Sykes • Courtney LaPlante", "If The Sun Burns Out Tonight"),
        ];
        for (artist, album) in albums {
            let bytes = fetch(artist, album).unwrap().unwrap_or_else(|| panic!("nothing for {album}"));
            assert!(image::load_from_memory(&bytes).is_ok());
            std::thread::sleep(PAUSE);
        }
    }
}
