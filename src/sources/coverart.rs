//! Online cover art for albums whose source has none: MusicBrainz finds the
//! album, the Cover Art Archive serves its front cover. Both are free, open
//! services. Only the album's artist and title are sent.

use std::time::Duration;

use anyhow::{Context as _, Result};
use serde::Deserialize;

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
    score: u32,
}

fn agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(20)))
        .user_agent(concat!("symphh/", env!("CARGO_PKG_VERSION")))
        .build()
        .into()
}

/// The search URL for an album. Quotes are dropped so names can't break the query.
fn search_url(artist: &str, album: &str) -> String {
    let clean = |s: &str| s.replace(['"', '\\'], " ");
    let query = format!(r#"releasegroup:"{}" AND artist:"{}""#, clean(album), clean(artist));
    format!("https://musicbrainz.org/ws/2/release-group/?query={}&fmt=json&limit=3", encode(&query))
}

/// Ids of confident matches, best first.
fn matches(body: &str) -> Result<Vec<String>> {
    let search: Search = serde_json::from_str(body).context("unexpected reply from MusicBrainz")?;
    Ok(search.release_groups.into_iter().filter(|g| g.score >= 90).map(|g| g.id).collect())
}

/// Ask for `url`, trying again when the service says it is briefly too busy
/// (503), which MusicBrainz does often.
fn get(agent: &ureq::Agent, url: &str) -> Result<ureq::http::Response<ureq::Body>, ureq::Error> {
    for wait in [2, 4] {
        match agent.get(url).call() {
            Err(ureq::Error::StatusCode(503)) => std::thread::sleep(Duration::from_secs(wait)),
            reply => return reply,
        }
    }
    agent.get(url).call()
}

/// The front cover for an album, or `None` if no confident match has one.
/// An error means the services could not be asked, which says nothing about
/// whether a cover exists.
pub fn fetch(artist: &str, album: &str) -> Result<Option<Vec<u8>>> {
    let agent = agent();
    let body = get(&agent, &search_url(artist, album))?.body_mut().read_to_string()?;
    for id in matches(&body)? {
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
        assert!(url.starts_with("https://musicbrainz.org/ws/2/release-group/?query=releasegroup%3A%22Back%20%20in%20%20Black%22"));
        assert!(url.contains("artist%3A%22AC%2FDC%22"));
        assert!(url.ends_with("&fmt=json&limit=3"));
    }

    #[test]
    fn keeps_only_confident_matches() {
        let body = r#"{"release-groups":[{"id":"a","score":100},{"id":"b","score":62},{"id":"c","score":90}]}"#;
        assert_eq!(matches(body).unwrap(), ["a", "c"]);
        assert!(matches(r#"{"release-groups":[]}"#).unwrap().is_empty());
        assert!(matches("not json").is_err());
    }

    /// Asks the real services; run with `--ignored`.
    #[test]
    #[ignore]
    fn finds_a_real_cover() {
        let bytes = fetch("Daft Punk", "Discovery").unwrap().unwrap();
        assert!(image::load_from_memory(&bytes).is_ok());
    }
}
