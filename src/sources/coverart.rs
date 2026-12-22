//! Online cover art for albums whose source has none: MusicBrainz finds the
//! album, the Cover Art Archive serves its front cover. Both are free, open
//! services. Only the album's artist and title are sent.

use std::time::Duration;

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
fn matches(body: &str) -> Vec<String> {
    serde_json::from_str::<Search>(body)
        .map(|s| s.release_groups.into_iter().filter(|g| g.score >= 90).map(|g| g.id).collect())
        .unwrap_or_default()
}

/// The front cover for an album, or `None` if no confident match has one.
pub fn fetch(artist: &str, album: &str) -> Option<Vec<u8>> {
    let agent = agent();
    let body = agent.get(&search_url(artist, album)).call().ok()?.body_mut().read_to_string().ok()?;
    for id in matches(&body) {
        let url = format!("https://coverartarchive.org/release-group/{id}/front-500");
        let image = agent
            .get(&url)
            .call()
            .ok()
            .and_then(|mut r| r.body_mut().with_config().limit(16 * 1024 * 1024).read_to_vec().ok());
        if let Some(bytes) = image.filter(|b| !b.is_empty()) {
            return Some(bytes);
        }
    }
    None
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
        assert_eq!(matches(body), ["a", "c"]);
        assert!(matches("not json").is_empty());
    }
}
