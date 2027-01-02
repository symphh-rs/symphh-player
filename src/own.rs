//! Settings that only the desktop app has, in a file of their own beside the
//! engine's `settings.json`, as the phone app keeps its own. An older version
//! of sympHH does not know the file and leaves it as it is.

use std::io::ErrorKind;
use std::ops::RangeInclusive;
use std::path::{Path, PathBuf};

use anyhow::Result;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::app::View;
use crate::config::{self, Playback};
use crate::equal::{Curve, Tuned};
use crate::kept::{self, Files};
use crate::player::LONGEST_CUT;
use crate::sorting::{AlbumSort, ArtistSort, TrackSort};
use crate::window_place::WindowPlace;

/// What a click on a song in a list does. Spelled as in the phone app.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TapPlays {
    /// The list plays from there.
    List,
    /// Only the song does.
    One,
    /// The song goes in the queue, after the one that is on.
    Next,
}

/// The page that shows when the app opens.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OpensOn {
    #[default]
    Home,
    Tracks,
    Albums,
    Artists,
    Playlists,
    Liked,
    /// The one that was open last.
    Last,
}

/// What is missing in the file, or not there at all, is as here.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Own {
    /// Equaliser curves that were given a name, and profiles for headphones.
    pub curves: Vec<Curve>,
    /// Each output has an equaliser of its own.
    pub each_output: bool,
    pub tuned: Vec<Tuned>,
    /// With a crossfade, songs that follow each other on an album are joined.
    pub albums_whole: bool,
    /// Other songs of the library follow the last one of the queue.
    pub goes_on: bool,
    /// Shuffle plays every song of the queue before one comes again.
    pub shuffle_once: bool,
    /// The sleep timer lets the song end.
    pub sleep_finishes: bool,
    /// How many seconds the music fades before the sleep timer ends. 0: it
    /// does not.
    pub sleep_fade: u32,
    /// How many seconds the short fades take, where there are any: on a pause,
    /// a skip or a jump.
    pub fade_secs: f32,
    /// A jump within a song fades out and in.
    pub fade_seek: bool,
    /// A song that is skipped fades out.
    pub fade_skip: bool,
    /// Pause when headphones come out.
    pub unplug_pauses: bool,
    /// Previous starts a song over that has played for a few seconds.
    pub previous_restarts: bool,
    pub tap_plays: TapPlays,
    /// The music goes on when the app starts.
    pub plays_on_start: bool,
    /// How many seconds later all lyrics come, besides each song's own timing.
    pub lyrics_delay: f32,
    /// How strongly the visualiser answers to the sound, in percent.
    pub visual_strength: u32,
    /// How much more gently it moves than it has to, in percent.
    pub visual_smoothness: u32,
    /// How large it is drawn, in percent of the room there is.
    pub visual_size: u32,
    /// The lyrics stand in the middle, over a drawing that has the whole
    /// window, with the styles that can have them there. With the others they
    /// are at the side that the engine's settings name.
    pub visual_lyrics_centred: bool,
    /// After how many seconds its controls go. 0: they stay.
    pub visual_hides_after: u32,
    /// It opens in full screen, and not in the window as it is.
    pub visual_fullscreen: bool,
    /// What the Tracks, Albums and Artists pages are sorted by, and whether
    /// that is turned round.
    pub track_sort: TrackSort,
    pub track_sort_back: bool,
    pub album_sort: AlbumSort,
    pub album_sort_back: bool,
    pub artist_sort: ArtistSort,
    pub artist_sort_back: bool,
    /// The window opens as large and where it was, which is kept beside it.
    pub keeps_window: bool,
    pub window: Option<WindowPlace>,
    pub opens_on: OpensOn,
    /// The page that was open last, while that is the one to open on.
    pub last_page: Option<View>,
}

impl Default for Own {
    fn default() -> Self {
        Self {
            curves: Vec::new(),
            each_output: false,
            tuned: Vec::new(),
            albums_whole: true,
            goes_on: false,
            shuffle_once: false,
            sleep_finishes: true,
            sleep_fade: 0,
            fade_secs: 0.15,
            fade_seek: false,
            fade_skip: false,
            unplug_pauses: true,
            previous_restarts: true,
            tap_plays: TapPlays::List,
            plays_on_start: false,
            lyrics_delay: 0.,
            visual_strength: 100,
            visual_smoothness: 0,
            visual_size: 100,
            visual_lyrics_centred: false,
            visual_hides_after: 3,
            visual_fullscreen: true,
            track_sort: TrackSort::default(),
            track_sort_back: false,
            album_sort: AlbumSort::default(),
            album_sort_back: false,
            artist_sort: ArtistSort::default(),
            artist_sort_back: false,
            keeps_window: false,
            window: None,
            opens_on: OpensOn::Home,
            last_page: None,
        }
    }
}

/// The most that lyrics are moved for every song: Bluetooth takes up to about
/// a third of a second, a television some more.
pub const DELAY_MOST: f32 = 2.;

/// How long the short fades can be. The player takes no longer for a cut.
pub const FADE: RangeInclusive<f32> = 0.05..=LONGEST_CUT;

/// What the visualiser's strength, smoothness and size go from and to. At 100
/// it has all of its room: larger, it would be cut off or cover the lyrics.
pub const VISUAL_STRENGTH: RangeInclusive<u32> = 50..=200;
pub const VISUAL_SMOOTHNESS: RangeInclusive<u32> = 0..=100;
pub const VISUAL_SIZE: RangeInclusive<u32> = 50..=100;

impl Own {
    pub fn load(files: &mut Files) -> Self {
        file().map(|file| Self::load_from(&file, files)).unwrap_or_default()
    }

    /// Only to look, before the window is there. What is wrong with the file is
    /// said and mended by `load`.
    pub fn at_start() -> Self {
        file().and_then(|file| Ok(std::fs::read(file)?)).map(|bytes| read(&bytes).0).unwrap_or_default()
    }

    pub fn save(&self) -> Result<()> {
        self.save_to(&file()?)
    }

    fn load_from(file: &Path, files: &mut Files) -> Self {
        let bytes = match std::fs::read(file) {
            Ok(bytes) => bytes,
            Err(err) => {
                if err.kind() != ErrorKind::NotFound {
                    files.leave_alone(kept::MORE_SETTINGS, format!("reading {}: {err}", file.display()));
                }
                return Self::default();
            }
        };
        let (own, left_out) = read(&bytes);
        if left_out {
            // It may hold curves that took an evening to make.
            match config::set_aside(file) {
                Ok(kept) => {
                    files.set_aside(kept::MORE_SETTINGS, &kept);
                    // What could be read of them is in no file now.
                    if let Err(err) = own.save_to(file) {
                        log::warn!("{err:#}");
                    }
                }
                Err(err) => files.leave_alone(kept::MORE_SETTINGS, format!("{}: {err}", file.display())),
            }
        }
        own
    }

    fn save_to(&self, file: &Path) -> Result<()> {
        kept::write(file, &serde_json::to_string_pretty(self)?)
    }

    /// These with what the Playback tab sets as `of` has it.
    pub fn with_playback_of(&self, of: &Self) -> Self {
        Self {
            albums_whole: of.albums_whole,
            goes_on: of.goes_on,
            shuffle_once: of.shuffle_once,
            sleep_finishes: of.sleep_finishes,
            sleep_fade: of.sleep_fade,
            fade_secs: of.fade_secs,
            fade_seek: of.fade_seek,
            fade_skip: of.fade_skip,
            unplug_pauses: of.unplug_pauses,
            previous_restarts: of.previous_restarts,
            tap_plays: of.tap_plays,
            plays_on_start: of.plays_on_start,
            ..self.clone()
        }
    }

    /// These with what the visualiser's Reset puts back as `of` has it.
    pub fn with_visual_of(&self, of: &Self) -> Self {
        Self {
            visual_strength: of.visual_strength,
            visual_smoothness: of.visual_smoothness,
            visual_size: of.visual_size,
            visual_lyrics_centred: of.visual_lyrics_centred,
            visual_hides_after: of.visual_hides_after,
            visual_fullscreen: of.visual_fullscreen,
            ..self.clone()
        }
    }

    /// How many seconds the player is to soften a skip and a jump by.
    pub fn cuts(&self) -> (f32, f32) {
        let secs = |on: bool| if on { self.fade_secs } else { 0. };
        (secs(self.fade_skip), secs(self.fade_seek))
    }

    /// Whether any of the short fades is on, so that their length counts.
    pub fn fades(&self, playback: &Playback) -> bool {
        playback.fade_on_pause || self.fade_skip || self.fade_seek
    }

    pub fn visual_is_default(&self) -> bool {
        *self == self.with_visual_of(&Self::default())
    }

    /// With what is out of range brought into it.
    fn tidied(mut self) -> Self {
        let within = |value: u32, range: RangeInclusive<u32>| value.clamp(*range.start(), *range.end());
        self.visual_strength = within(self.visual_strength, VISUAL_STRENGTH);
        self.visual_smoothness = within(self.visual_smoothness, VISUAL_SMOOTHNESS);
        self.visual_size = within(self.visual_size, VISUAL_SIZE);
        self.visual_hides_after = self.visual_hides_after.min(60);
        let fade = self.fade_secs;
        self.fade_secs = if fade.is_finite() { fade.clamp(*FADE.start(), *FADE.end()) } else { Self::default().fade_secs };
        let delay = self.lyrics_delay;
        self.lyrics_delay = if delay.is_finite() { delay.clamp(-DELAY_MOST, DELAY_MOST) } else { 0. };
        let bands = self.curves.iter_mut().map(|curve| &mut curve.bands).chain(self.tuned.iter_mut().map(|tuned| &mut tuned.bands));
        bands.flatten().for_each(|band| *band = band.tidied());
        self
    }
}

fn file() -> Result<PathBuf> {
    Ok(config::config_dir()?.join("desktop.json"))
}

/// The settings in their file, and whether something there made no sense. That
/// costs itself alone, one curve of several for one: the others are as they
/// were set.
fn read(bytes: &[u8]) -> (Own, bool) {
    if let Ok(own) = serde_json::from_slice::<Own>(bytes) {
        return (own.tidied(), false);
    }
    let mut fields: Map<String, Value> = serde_json::from_slice(bytes).unwrap_or_default();
    fields.retain(|name, value| {
        let reads = |value: &Value| {
            let alone = Map::from_iter([(name.clone(), value.clone())]);
            serde_json::from_value::<Own>(alone.into()).is_ok()
        };
        if let Value::Array(items) = value {
            items.retain(|item| reads(&Value::Array(vec![item.clone()])));
        }
        reads(value)
    });
    (serde_json::from_value::<Own>(fields.into()).unwrap_or_default().tidied(), true)
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::{OpensOn, Own, Playback, TapPlays, View, WindowPlace, read};
    use crate::equal::Curve;
    use crate::kept::{Files, Folder, MORE_SETTINGS};
    use crate::sorting::{AlbumSort, ArtistSort, TrackSort};

    fn load(file: &Path) -> (Own, Files) {
        let mut files = Files::default();
        (Own::load_from(file, &mut files), files)
    }

    #[test]
    fn a_file_with_less_in_it_keeps_what_it_says() {
        let folder = Folder::new("less");
        let file = folder.0.join("desktop.json");
        assert_eq!(load(&file).0, Own::default());
        std::fs::write(&file, r#"{"goes_on": true, "lyrics_delay": 90, "of_a_later_version": 1}"#).unwrap();
        assert_eq!(load(&file).0, Own { goes_on: true, lyrics_delay: 2., ..Own::default() });
    }

    #[test]
    fn what_is_written_is_read_again() {
        let folder = Folder::new("again");
        let file = folder.0.join("desktop.json");
        let own = Own { each_output: true, albums_whole: false, sleep_finishes: false, lyrics_delay: -0.3, ..Own::default() };
        own.save_to(&file).unwrap();
        assert_eq!(load(&file).0, own);
        assert_eq!(folder.holds(), ["desktop.json"], "nothing is left beside it");
    }

    #[test]
    fn playing_is_as_before_until_something_is_chosen() {
        let (own, left_out) = read(b"{}");
        assert!(!left_out && own.previous_restarts && own.tap_plays == TapPlays::List);
        assert!(!own.plays_on_start && own.sleep_fade == 0 && !own.shuffle_once);
        let chosen = Own {
            previous_restarts: false,
            tap_plays: TapPlays::Next,
            plays_on_start: true,
            shuffle_once: true,
            sleep_fade: 30,
            ..Own::default()
        };
        let text = serde_json::to_string(&chosen).unwrap();
        assert!(text.contains(r#""tap_plays":"next""#), "as the phone spells it: {text}");
        assert_eq!(read(text.as_bytes()), (chosen.clone(), false));
        // The Playback tab's Reset takes them back, and leaves the rest.
        let mine = Own { lyrics_delay: 1., ..chosen };
        assert_eq!(mine.with_playback_of(&Own::default()), Own { lyrics_delay: 1., ..Own::default() });
    }

    #[test]
    fn skips_and_jumps_are_cuts_until_a_fade_is_chosen() {
        let (own, left_out) = read(br#"{"goes_on": true}"#);
        assert!(!left_out);
        assert_eq!((own.fade_secs, own.cuts()), (0.15, (0., 0.)));
        let chosen = Own { fade_secs: 0.3, fade_skip: true, ..own.clone() };
        assert_eq!(chosen.cuts(), (0.3, 0.));
        let chosen = Own { fade_seek: true, ..chosen };
        assert_eq!(chosen.cuts(), (0.3, 0.3));
        assert_eq!(read(serde_json::to_string(&chosen).unwrap().as_bytes()), (chosen.clone(), false));
        // The Playback tab's Reset takes them back, and leaves the rest.
        let mine = Own { lyrics_delay: 1., ..chosen };
        assert_eq!(mine.with_playback_of(&Own::default()), Own { lyrics_delay: 1., ..Own::default() });
        // The length counts for a pause too, which fades as it comes.
        let pause = |fade_on_pause| Playback { fade_on_pause, ..Playback::default() };
        assert!(own.fades(&Playback::default()) && !own.fades(&pause(false)) && mine.fades(&pause(false)));
        let long = |secs: &str| read(format!(r#"{{"fade_secs": {secs}}}"#).as_bytes()).0.fade_secs;
        assert_eq!([long("9"), long("0"), long("0.25")], [0.5, 0.05, 0.25]);
    }

    #[test]
    fn the_visualiser_is_as_before_until_something_is_chosen() {
        let (own, left_out) = read(br#"{"goes_on": true}"#);
        assert!(!left_out && own.visual_fullscreen && !own.visual_lyrics_centred);
        let numbers = |own: &Own| [own.visual_strength, own.visual_smoothness, own.visual_size, own.visual_hides_after];
        assert_eq!(numbers(&own), [100, 0, 100, 3]);
        let chosen = Own {
            visual_strength: 150,
            visual_smoothness: 40,
            visual_size: 60,
            visual_lyrics_centred: true,
            visual_hides_after: 0,
            visual_fullscreen: false,
            ..own.clone()
        };
        assert_eq!(read(serde_json::to_string(&chosen).unwrap().as_bytes()), (chosen.clone(), false));
        // Its Reset takes them back, and leaves the rest.
        assert_eq!(chosen.with_visual_of(&Own::default()), own);
        let over = read(br#"{"visual_strength": 900, "visual_smoothness": 101, "visual_size": 150, "visual_hides_after": 999}"#).0;
        assert_eq!(numbers(&over), [200, 100, 100, 60]);
        assert_eq!(numbers(&read(br#"{"visual_strength": 1, "visual_size": 0}"#).0), [50, 0, 50, 3]);
    }

    #[test]
    fn the_lists_are_sorted_as_before_until_something_is_chosen() {
        let (own, left_out) = read(br#"{"goes_on": true}"#);
        assert!(!left_out);
        let sorts = |own: &Own| (own.track_sort, own.album_sort, own.artist_sort);
        assert_eq!(sorts(&own), (TrackSort::Title, AlbumSort::Added, ArtistSort::Name));
        assert!(!own.track_sort_back && !own.album_sort_back && !own.artist_sort_back);
        let chosen = Own {
            track_sort: TrackSort::Plays,
            track_sort_back: true,
            album_sort: AlbumSort::Year,
            album_sort_back: true,
            artist_sort: ArtistSort::Songs,
            artist_sort_back: true,
            ..own
        };
        let text = serde_json::to_string(&chosen).unwrap();
        assert!(text.contains(r#""track_sort":"plays""#), "{text}");
        assert_eq!(read(text.as_bytes()), (chosen, false));
        // A word nobody knows costs itself alone.
        let (own, left_out) = read(br#"{"track_sort": "mood", "album_sort": "title", "track_sort_back": true}"#);
        assert!(left_out && own.track_sort_back);
        assert_eq!(sorts(&own), (TrackSort::Title, AlbumSort::Title, ArtistSort::Name));
    }

    #[test]
    fn the_window_opens_as_before_until_something_is_chosen() {
        let (own, left_out) = read(br#"{"goes_on": true}"#);
        assert!(!left_out && !own.keeps_window);
        assert_eq!((own.window, own.opens_on, own.last_page.clone()), (None, OpensOn::Home, None));
        let chosen = Own {
            keeps_window: true,
            window: Some(WindowPlace { x: -1900., y: 30.5, width: 1300., height: 900., maximised: true }),
            opens_on: OpensOn::Last,
            last_page: Some(View::Album { artist: "Mira".into(), title: "Tide".into() }),
            ..own
        };
        let text = serde_json::to_string(&chosen).unwrap();
        assert!(text.contains(r#""opens_on":"last""#), "{text}");
        assert_eq!(read(text.as_bytes()), (chosen, false));
        // What nobody knows costs itself alone.
        let (own, left_out) = read(br#"{"opens_on": "radio", "window": {"x": null}, "last_page": "Radio", "keeps_window": true}"#);
        assert!(left_out);
        assert_eq!(own, Own { keeps_window: true, ..Own::default() });
    }

    #[test]
    fn a_broken_file_is_set_aside_and_not_written_over() {
        let folder = Folder::new("broken");
        let file = folder.0.join("desktop.json");
        for (torn, kept) in [("{\"curves\": [", "desktop.json.broken"), ("[1]", "desktop.json.broken-2"), ("", "desktop.json.broken-3")] {
            std::fs::write(&file, torn).unwrap();
            let (own, mut files) = load(&file);
            assert_eq!(own, Own::default());
            assert!(files.said().is_some_and(|said| said.contains(kept)), "{kept}");
            Own::default().save_to(&file).unwrap();
            assert_eq!(std::fs::read_to_string(folder.0.join(kept)).unwrap(), torn, "{kept}");
        }
        assert_eq!(folder.holds().len(), 4, "the older ones are still there");
    }

    #[test]
    fn what_makes_no_sense_costs_itself_alone() {
        let folder = Folder::new("alone");
        let file = folder.0.join("desktop.json");
        let curve = Curve { name: "Evenings".into(), gains: [1.; 10], bands: Vec::new(), preamp: None };
        let own = Own { curves: vec![curve], goes_on: true, ..Own::default() };
        let text = serde_json::to_string(&own).unwrap().replace(r#""sleep_finishes":true"#, r#""sleep_finishes":"sometimes""#);
        std::fs::write(&file, &text).unwrap();
        let (read, mut files) = load(&file);
        assert_eq!(read, own);
        assert!(files.said().is_some() && !files.leaves(MORE_SETTINGS));
        assert_eq!(std::fs::read_to_string(folder.0.join("desktop.json.broken")).unwrap(), text);
        // At the next start it is all there, and nothing more to say.
        let (again, mut files) = load(&file);
        assert_eq!((again, files.said()), (own, None));
    }

    #[test]
    fn a_curve_that_makes_no_sense_does_not_take_the_others_with_it() {
        let curve = |name: &str| Curve { name: name.into(), gains: [1.; 10], bands: Vec::new(), preamp: None };
        let own = Own { curves: ["Mornings", "Noon", "Evenings"].map(curve).into(), each_output: true, ..Own::default() };
        let mut file = serde_json::to_value(&own).unwrap();
        file["curves"][1]["gains"] = "flat".into();
        let curves = vec![curve("Mornings"), curve("Evenings")];
        assert_eq!(read(file.to_string().as_bytes()), (Own { curves, ..own }, true));
    }

    #[test]
    fn a_file_that_cannot_be_read_is_left_alone() {
        let folder = Folder::new("unread");
        // A folder is there and no file, as good as one without permission.
        let file = folder.0.join("desktop.json");
        std::fs::create_dir(&file).unwrap();
        let (own, files) = load(&file);
        assert_eq!(own, Own::default());
        assert!(files.leaves(MORE_SETTINGS));
        assert_eq!(folder.holds(), ["desktop.json"]);
    }
}
