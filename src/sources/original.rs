//! What a song is called where it comes from. Shops sell Asian songs abroad
//! under translated titles, and files are tagged with those, while lyrics are
//! filed under the original. Apple's catalogue has the same recording in every
//! country's shop, so it links the two. Only the title and artist are sent.

use anyhow::{Context as _, Result};
use serde::Deserialize;

use super::lrclib::{credits, in_original_script, main_artists, same, without_guest};
use super::subsonic::encode;

const BASE: &str = "https://itunes.apple.com";

#[derive(Debug, PartialEq)]
pub(super) struct Name {
    pub title: String,
    pub artist: String,
}

#[derive(Deserialize)]
struct Reply {
    results: Vec<Song>,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct Song {
    track_id: u64,
    track_name: String,
    artist_name: String,
    track_time_millis: u32,
    primary_genre_name: String,
}

/// The original title and artist of a song known by a translated title, or
/// `None` when the catalogue lacks it or has no other name for it.
pub(super) fn name(
    title: &str,
    artist: &str,
    secs: u32,
    fetch: impl Fn(&str) -> Result<Option<String>>,
) -> Result<Option<Name>> {
    let short_title = without_guest(title);
    let artists = main_artists(artist);
    let Some(lead) = artists.first() else { return Ok(None) };
    if secs == 0 || short_title.is_empty() || in_original_script(&short_title) {
        return Ok(None);
    }
    let songs = |url: &str| -> Result<Vec<Song>> {
        let Some(body) = fetch(url)? else { return Ok(Vec::new()) };
        Ok(serde_json::from_str::<Reply>(&body).context("reading Apple's reply")?.results)
    };
    let off_by = |song: &Song| song.track_time_millis.abs_diff(secs.saturating_mul(1000));
    let term = encode(&format!("{short_title} {lead}"));
    let abroad = songs(&format!("{BASE}/search?term={term}&entity=song&limit=10&country=US"))?
        .into_iter()
        .filter(|song| same(&without_guest(&song.track_name), &short_title))
        .filter(|song| artists.iter().any(|artist| credits(&song.artist_name, artist) || swapped(&song.artist_name, artist)))
        .filter(|song| off_by(song) <= 5000)
        .min_by_key(off_by);
    let Some(abroad) = abroad else { return Ok(None) };
    let country = country(&abroad.primary_genre_name);
    let home = songs(&format!("{BASE}/lookup?id={}&country={country}", abroad.track_id))?
        .into_iter()
        .find(|song| song.track_id == abroad.track_id);
    // The same title there means that is its title.
    Ok(home
        .filter(|song| !song.track_name.is_empty() && !same(&song.track_name, &abroad.track_name))
        .map(|song| Name { title: song.track_name, artist: song.artist_name }))
}

/// Whether two names differ only in which part comes first: "Hana Mori" and
/// "MORI HANA".
fn swapped(a: &str, b: &str) -> bool {
    b.trim().split_once(' ').is_some_and(|(first, last)| same(a, &format!("{last} {first}")))
}

/// The country whose shop has a song's original title, going by its genre.
/// Japan's for anything unclear, as it files much under "Rock" or "Hip-Hop".
fn country(genre: &str) -> &'static str {
    let is = |words: &[&str]| words.iter().any(|word| genre.contains(word));
    // Before Korea's: "HK-Pop" has "K-Pop" in it.
    if is(&["Cantopop", "HK-Pop"]) {
        "HK"
    } else if is(&["K-Pop", "Korean"]) {
        "KR"
    } else if is(&["Mandopop", "Chinese", "Taiwan"]) {
        "TW"
    } else {
        "JP"
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ABROAD: &str = r#"{"results":[
        {"trackId":1,"trackName":"Falling Star","artistName":"Somebody Else","trackTimeMillis":200000,"primaryGenreName":"K-Pop"},
        {"trackId":2,"trackName":"Falling Star (Live)","artistName":"Hana","trackTimeMillis":200000,"primaryGenreName":"K-Pop"},
        {"trackId":3,"trackName":"Falling Star","artistName":"Hana","trackTimeMillis":260000,"primaryGenreName":"K-Pop"},
        {"trackId":4,"trackName":"Falling Star","artistName":"HANA","trackTimeMillis":200400,"primaryGenreName":"J-Pop"}]}"#;
    const AT_HOME: &str =
        r#"{"results":[{"trackId":4,"trackName":"流れる星","artistName":"花","trackTimeMillis":200400}]}"#;

    fn shop(url: &str) -> Result<Option<String>> {
        if url.contains("/search?") {
            return Ok(Some(ABROAD.into()));
        }
        // Only the right recording, in the right country.
        assert!(url.contains("id=4&") && url.contains("country=JP"), "{url}");
        Ok(Some(AT_HOME.into()))
    }

    #[test]
    fn finds_the_original_name_of_the_same_recording() {
        let found = name("Falling Star", "Hana • A Songwriter", 200, shop).unwrap().unwrap();
        assert_eq!((found.title.as_str(), found.artist.as_str()), ("流れる星", "花"));
    }

    #[test]
    fn takes_no_other_song_or_recording() {
        let search_only = |url: &str| {
            assert!(url.contains("/search?"), "{url}");
            shop(url)
        };
        assert_eq!(name("Falling Star", "Nobody", 200, search_only).unwrap(), None);
        assert_eq!(name("Falling", "Hana", 200, search_only).unwrap(), None);
        assert_eq!(name("Falling Star", "Hana", 230, search_only).unwrap(), None);
    }

    #[test]
    fn asks_nothing_when_it_could_not_help() {
        let never = |url: &str| -> Result<Option<String>> { panic!("asked {url}") };
        // Already the original, and no length to tell recordings apart by.
        assert_eq!(name("流れる星", "Hana", 200, never).unwrap(), None);
        assert_eq!(name("Falling Star", "Hana", 0, never).unwrap(), None);
    }

    #[test]
    fn the_same_name_at_home_is_no_news() {
        let same_everywhere = |_: &str| Ok(Some(ABROAD.to_string()));
        assert_eq!(name("Falling Star", "Hana", 200, same_everywhere).unwrap(), None);
    }

    #[test]
    fn genre_tells_the_country() {
        assert_eq!(country("K-Pop"), "KR");
        assert_eq!(country("Korean Hip-Hop"), "KR");
        assert_eq!(country("Mandopop"), "TW");
        assert_eq!(country("Cantopop/HK-Pop"), "HK");
        assert_eq!(country("J-Pop"), "JP");
        assert_eq!(country("Anime"), "JP");
    }

    #[test]
    fn family_name_may_come_first() {
        let swapped = |url: &str| Ok(shop(url)?.map(|body| body.replace("HANA", "MORI HANA")));
        assert!(name("Falling Star", "Hana Mori", 200, swapped).unwrap().is_some());
        assert_eq!(name("Falling Star", "Hana Mori Trio", 200, swapped).unwrap(), None);
    }
}
