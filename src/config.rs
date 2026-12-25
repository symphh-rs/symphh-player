//! Which sources the user has added. Saved as JSON in the user's config
//! directory. Secrets are never written here; see `secrets`.

use std::path::PathBuf;

use anyhow::{Context as _, Result};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum SourceKind {
    Local { path: PathBuf },
    Subsonic { url: String, username: String },
    Jellyfin { url: String, username: String, user_id: String },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SourceConfig {
    /// Unique, never reused. Also the key for this source's secret.
    pub id: String,
    pub kind: SourceKind,
    /// Off hides its songs everywhere, without forgetting the source.
    #[serde(default = "on")]
    pub enabled: bool,
}

fn on() -> bool {
    true
}

impl SourceConfig {
    pub fn label(&self) -> &'static str {
        match self.kind {
            SourceKind::Local { .. } => "Local",
            SourceKind::Subsonic { .. } => "Subsonic",
            SourceKind::Jellyfin { .. } => "Jellyfin",
        }
    }

    /// A server's address without the scheme, path or any sign-in typed into
    /// it, to name it briefly.
    pub fn host(&self) -> Option<String> {
        match &self.kind {
            SourceKind::Local { .. } => None,
            SourceKind::Subsonic { url, .. } | SourceKind::Jellyfin { url, .. } => {
                let address = url.split_once("://").map_or(url.as_str(), |(_, rest)| rest);
                let host = address.split('/').next()?;
                Some(host.rsplit_once('@').map_or(host, |(_, rest)| rest).to_string())
            }
        }
    }

    pub fn location(&self) -> String {
        match &self.kind {
            SourceKind::Local { path } => path.display().to_string(),
            SourceKind::Subsonic { url, username } | SourceKind::Jellyfin { url, username, .. } => {
                format!("{username} @ {url}")
            }
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ThemeChoice {
    #[default]
    System,
    Light,
    Dark,
    /// Dark with true-black surfaces, for OLED screens.
    Black,
}

/// How the now-playing visualiser draws the music.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Visualizer {
    /// A closed curve around the cover.
    #[default]
    Ring,
    /// Separate spokes around the cover.
    RingBands,
    /// Shapes in the cover's colours bursting out from behind it.
    Halo,
    Bars,
    Line,
    Fill,
    /// The sound's own waveform, vibrating around a centre line.
    Wave,
    /// Lines behind lines, the sound moving away into the distance.
    Ridges,
    /// A field of dots that swell with the sound.
    Dots,
    /// The lights of a hi-fi's level meter.
    Led,
    AsciiBars,
    AsciiWave,
}

/// A place from left to right.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Across {
    Left,
    Centre,
    Right,
}

/// Where the visualiser page shows the lyrics, seen from the drawing.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LyricPlace {
    Left,
    Right,
    Above,
    Below,
}

/// How the visualiser page is arranged.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct VisualLayout {
    /// The ring styles, with the cover in their middle.
    pub ring: Across,
    /// The small cover the other styles have along the top.
    pub cover: Across,
    pub lyrics: LyricPlace,
    /// How many lines of lyrics to show. Read it with `lines`.
    pub lyric_lines: u8,
}

impl Default for VisualLayout {
    fn default() -> Self {
        Self { ring: Across::Centre, cover: Across::Right, lyrics: LyricPlace::Below, lyric_lines: 1 }
    }
}

impl VisualLayout {
    /// How many lines of lyrics to show: 1, 3, 5 or 7, so that the one being
    /// sung has as many before it as after it.
    pub fn lines(&self) -> usize {
        (usize::from(self.lyric_lines).clamp(1, 7) - 1) / 2 * 2 + 1
    }
}

/// How strongly the palette colours the app (Material's scheme variants).
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ColorStyle {
    /// Calm, mostly neutral surfaces. Material's default.
    #[default]
    Tonal,
    Vibrant,
    Expressive,
    /// Stays closest to the source colour.
    Faithful,
    Mono,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LyricsSize {
    Small,
    #[default]
    Medium,
    Large,
    Huge,
}

impl LyricsSize {
    /// Text size in pixels.
    pub fn px(self) -> f32 {
        match self {
            LyricsSize::Small => 16.,
            LyricsSize::Medium => 20.,
            LyricsSize::Large => 26.,
            LyricsSize::Huge => 34.,
        }
    }
}

/// What sits beside the player on the now-playing page.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PlayerPanel {
    #[default]
    Queue,
    Lyrics,
    Visual,
    /// Nothing: the player alone, centred.
    None,
}

/// Evening out loudness between tracks, from ReplayGain data.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Levelling {
    #[default]
    Off,
    /// Every track at the same loudness.
    Track,
    /// Albums keep their own quiet and loud tracks.
    Album,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Repeat {
    #[default]
    Off,
    /// Start the queue again when it ends.
    All,
    /// Play the same track again and again.
    One,
}

/// How music is played. Saved with the other settings.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Playback {
    /// Equaliser, pre-amp, balance and mono.
    pub effects: crate::player::Effects,
    pub levelling: Levelling,
    /// Seconds one track overlaps the next; 0 turns crossfade off.
    pub crossfade: f32,
    /// Also crossfade when skipping by hand.
    pub crossfade_on_skip: bool,
    /// With crossfade off, join tracks with no gap.
    pub gapless: bool,
    /// 1.0 is normal speed. Pitch moves with it.
    pub speed: f32,
    /// Fade briefly when pausing and resuming instead of cutting.
    pub fade_on_pause: bool,
    pub repeat: Repeat,
    /// Seconds the arrow keys jump.
    pub seek_step: u32,
}

impl Default for Playback {
    fn default() -> Self {
        Self {
            effects: crate::player::Effects::default(),
            levelling: Levelling::Off,
            crossfade: 0.,
            crossfade_on_skip: false,
            gapless: true,
            speed: 1.,
            fade_on_pause: true,
            repeat: Repeat::Off,
            seek_step: 5,
        }
    }
}

/// The user's preferences. Unknown or missing fields fall back to defaults.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub theme: ThemeChoice,
    pub playback: Playback,
    /// Tint the app from the playing album's cover.
    pub cover_color: bool,
    /// Source colour (0xRRGGBB) used when not tinting from a cover.
    pub palette: u32,
    pub color_style: ColorStyle,
    pub player_panel: PlayerPanel,
    /// Fetch lyrics and album covers online when a track's own source has none.
    pub auto_fetch: bool,
    /// Look for a newer release when symphh starts, and download it.
    pub auto_update: bool,
    /// Keep songs from servers on disk after playing them. Off: they are held
    /// in memory only while they play.
    pub song_cache: bool,
    /// How much disk the cache of songs from servers may use, in megabytes.
    pub song_cache_mb: u32,
    pub visualizer: Visualizer,
    /// In the visualiser: show the track's name, file type and bitrate.
    pub visual_info: bool,
    /// Show the track's quality as separate pills instead of one line of type.
    pub visual_info_pills: bool,
    /// In the visualiser: show the symphh mark in the corner while the controls are hidden.
    pub visual_logo: bool,
    /// In the visualiser: show the line being sung, for timed lyrics.
    pub visual_lyrics: bool,
    /// In the visualiser: show the English translation under the lyric line.
    pub visual_translation: bool,
    /// Draw the visualisers that can in colours that flow along them. Off: in
    /// the theme's one colour.
    pub visual_gradient: bool,
    /// Behind the visualiser: the cover, blurred. Read it with `backdrop`.
    pub visual_backdrop: Option<bool>,
    /// Where the cover and the lyrics stand in the visualiser.
    pub visual_layout: VisualLayout,
    pub lyrics_size: LyricsSize,
    /// Show a Latin-script reading under Chinese, Japanese and Korean lyrics.
    pub romanize_lyrics: bool,
    /// Print the hiragana reading above kanji in Japanese lyrics.
    pub furigana: bool,
    /// Fade lyrics out at the top and bottom edges of their panel.
    pub lyrics_fade: bool,
    /// Draw the played part of the seek bar as a wave.
    pub wavy_seek: bool,
    /// Let the progress bar's colours flow along it while music plays.
    pub animate_progress: bool,
    /// Show albums as a grid (otherwise a list).
    pub albums_grid: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            theme: ThemeChoice::System,
            playback: Playback::default(),
            cover_color: true,
            palette: 0x6750A4,
            color_style: ColorStyle::Tonal,
            player_panel: PlayerPanel::Queue,
            auto_fetch: true,
            auto_update: true,
            song_cache: false,
            song_cache_mb: 1024,
            visualizer: Visualizer::Ring,
            visual_info: true,
            visual_info_pills: false,
            visual_logo: true,
            visual_lyrics: true,
            visual_translation: false,
            visual_gradient: true,
            visual_backdrop: None,
            visual_layout: VisualLayout::default(),
            lyrics_size: LyricsSize::Medium,
            romanize_lyrics: true,
            furigana: true,
            lyrics_fade: true,
            wavy_seek: true,
            animate_progress: true,
            albums_grid: true,
        }
    }
}

impl Settings {
    /// Put the visualiser's cover and lyrics back where they start out. The
    /// style and what else is shown stay as they are.
    pub fn reset_visual_layout(&mut self) {
        self.visual_layout = VisualLayout::default();
        self.visual_lyrics = true;
    }

    /// Whether the visualiser has the blurred cover behind it. Until that is
    /// chosen, it does, but not in the true-black theme, which is for black.
    pub fn backdrop(&self) -> bool {
        self.visual_backdrop.unwrap_or(self.theme != ThemeChoice::Black)
    }

    pub fn visual_layout_is_default(&self) -> bool {
        self.visual_layout == VisualLayout::default() && self.visual_lyrics
    }
}

pub fn load_settings() -> Settings {
    let Ok(dir) = config_dir() else { return Settings::default() };
    std::fs::read_to_string(dir.join("settings.json"))
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default()
}

pub fn save_settings(settings: &Settings) -> Result<()> {
    let path = config_dir()?.join("settings.json");
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, serde_json::to_string_pretty(settings)?)
        .with_context(|| format!("writing {}", tmp.display()))?;
    std::fs::rename(&tmp, &path).with_context(|| format!("replacing {}", path.display()))?;
    Ok(())
}

/// What was playing, kept between launches.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Session {
    pub queue: Vec<crate::library::Track>,
    pub position: usize,
    /// Seconds into the current track.
    pub elapsed: u32,
    pub shuffle: bool,
    pub repeat: bool,
    /// Volume slider position, 0.0..=1.0.
    pub volume: Option<f32>,
}

pub fn load_session() -> Session {
    let Ok(dir) = config_dir() else { return Session::default() };
    std::fs::read_to_string(dir.join("session.json"))
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default()
}

pub fn save_session(session: &Session) -> Result<()> {
    let path = config_dir()?.join("session.json");
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, serde_json::to_string(session)?).with_context(|| format!("writing {}", tmp.display()))?;
    std::fs::rename(&tmp, &path).with_context(|| format!("replacing {}", path.display()))?;
    Ok(())
}

/// A user-made list of tracks.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Playlist {
    pub id: String,
    pub name: String,
    pub tracks: Vec<crate::library::TrackKey>,
}

/// Liked songs and playlists. Kept on this computer, not on any server.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Collections {
    /// Newest like last.
    pub liked: Vec<crate::library::TrackKey>,
    pub playlists: Vec<Playlist>,
    /// Tracks whose lyrics the user chose a source for.
    pub lyrics: Vec<LyricsPick>,
}

/// Which lyrics to show for a track that may have them in two places.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LyricsChoice {
    /// The track's own, unless only the online ones are timed.
    #[default]
    Auto,
    /// The ones in the file or on its server.
    Provided,
    /// The ones found online.
    Online,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LyricsPick {
    pub track: crate::library::TrackKey,
    pub choice: LyricsChoice,
}

pub fn load_collections() -> Result<Collections> {
    let path = config_dir()?.join("collections.json");
    if !path.exists() {
        return Ok(Collections::default());
    }
    let text = std::fs::read_to_string(&path).with_context(|| format!("reading {}", path.display()))?;
    serde_json::from_str(&text).with_context(|| format!("parsing {}", path.display()))
}

pub fn save_collections(collections: &Collections) -> Result<()> {
    let path = config_dir()?.join("collections.json");
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, serde_json::to_string_pretty(collections)?)
        .with_context(|| format!("writing {}", tmp.display()))?;
    std::fs::rename(&tmp, &path).with_context(|| format!("replacing {}", path.display()))?;
    Ok(())
}

pub fn new_id() -> String {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    format!("src-{nanos:x}")
}

pub fn config_dir() -> Result<PathBuf> {
    let dir = dirs::config_dir().context("no config directory on this system")?.join("symphh");
    std::fs::create_dir_all(&dir).with_context(|| format!("creating {}", dir.display()))?;
    Ok(dir)
}

pub fn cache_dir() -> Result<PathBuf> {
    let dir = dirs::cache_dir().context("no cache directory on this system")?.join("symphh");
    std::fs::create_dir_all(&dir).with_context(|| format!("creating {}", dir.display()))?;
    Ok(dir)
}

fn sources_file() -> Result<PathBuf> {
    Ok(config_dir()?.join("sources.json"))
}

pub fn load_sources() -> Result<Vec<SourceConfig>> {
    let path = sources_file()?;
    if !path.exists() {
        return Ok(Vec::new());
    }
    let text = std::fs::read_to_string(&path).with_context(|| format!("reading {}", path.display()))?;
    serde_json::from_str(&text).with_context(|| format!("parsing {}", path.display()))
}

pub fn save_sources(sources: &[SourceConfig]) -> Result<()> {
    let path = sources_file()?;
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, serde_json::to_string_pretty(sources)?)
        .with_context(|| format!("writing {}", tmp.display()))?;
    std::fs::rename(&tmp, &path).with_context(|| format!("replacing {}", path.display()))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_tolerate_missing_and_unknown_fields() {
        let s: Settings = serde_json::from_str(r#"{"theme":"dark","future":1}"#).unwrap();
        assert_eq!(s, Settings { theme: ThemeChoice::Dark, ..Settings::default() });
        let round: Settings = serde_json::from_str(&serde_json::to_string(&s).unwrap()).unwrap();
        assert_eq!(round, s);
    }

    #[test]
    fn the_visualiser_is_multicoloured_until_turned_off() {
        let before: Settings = serde_json::from_str(r#"{"visualizer":"ring"}"#).unwrap();
        assert!(before.visual_gradient, "settings saved before this choice existed");
        let off = Settings { visual_gradient: false, ..Settings::default() };
        let read: Settings = serde_json::from_str(&serde_json::to_string(&off).unwrap()).unwrap();
        assert!(!read.visual_gradient);
    }

    #[test]
    fn the_visualiser_starts_as_a_ring_but_keeps_a_saved_choice() {
        assert_eq!(Settings::default().visualizer, Visualizer::Ring);
        let unset: Settings = serde_json::from_str(r#"{"theme":"dark"}"#).unwrap();
        assert_eq!(unset.visualizer, Visualizer::Ring);
        let chosen: Settings = serde_json::from_str(r#"{"visualizer":"bars"}"#).unwrap();
        assert_eq!(chosen.visualizer, Visualizer::Bars);
    }

    #[test]
    fn the_visualiser_page_starts_in_the_layout_it_always_had() {
        let before: Settings = serde_json::from_str(r#"{"visualizer":"line","visual_lyrics":true}"#).unwrap();
        assert_eq!(before.visual_layout, VisualLayout::default(), "settings saved before there was a choice");
        let layout = VisualLayout::default();
        assert_eq!((layout.ring, layout.cover), (Across::Centre, Across::Right));
        assert_eq!((layout.lyrics, layout.lines()), (LyricPlace::Below, 1));
    }

    #[test]
    fn the_visualiser_layout_is_remembered() {
        let layout =
            VisualLayout { ring: Across::Left, cover: Across::Centre, lyrics: LyricPlace::Right, lyric_lines: 5 };
        let saved = Settings { visual_layout: layout, ..Settings::default() };
        let read: Settings = serde_json::from_str(&serde_json::to_string(&saved).unwrap()).unwrap();
        assert_eq!(read, saved);
    }

    #[test]
    fn the_backdrop_leaves_a_black_theme_black() {
        let with = |theme, visual_backdrop| Settings { theme, visual_backdrop, ..Settings::default() }.backdrop();
        assert!(with(ThemeChoice::Dark, None) && with(ThemeChoice::System, None));
        assert!(!with(ThemeChoice::Black, None));
        assert!(with(ThemeChoice::Black, Some(true)), "unless it is asked for");
        assert!(!with(ThemeChoice::Dark, Some(false)));
    }

    #[test]
    fn lyric_lines_always_have_a_middle_one() {
        let lines = |lyric_lines| VisualLayout { lyric_lines, ..VisualLayout::default() }.lines();
        assert_eq!([0, 1, 2, 3, 4, 5, 6, 7, 200].map(lines), [1, 1, 1, 3, 3, 5, 5, 7, 7]);
    }

    #[test]
    fn resetting_the_visualiser_layout_leaves_the_rest_alone() {
        let mut settings = Settings {
            visualizer: Visualizer::Line,
            visual_gradient: false,
            visual_logo: false,
            visual_translation: true,
            visual_lyrics: false,
            visual_layout: VisualLayout { ring: Across::Left, lyric_lines: 7, ..VisualLayout::default() },
            ..Settings::default()
        };
        assert!(!settings.visual_layout_is_default());
        settings.reset_visual_layout();
        assert!(settings.visual_layout_is_default());
        assert_eq!(
            settings,
            Settings {
                visualizer: Visualizer::Line,
                visual_gradient: false,
                visual_logo: false,
                visual_translation: true,
                ..Settings::default()
            },
        );
    }

    #[test]
    fn the_progress_bar_is_animated_until_turned_off() {
        let before: Settings = serde_json::from_str(r#"{"wavy_seek":false}"#).unwrap();
        assert!(before.animate_progress, "settings saved before this choice existed");
        let off = Settings { animate_progress: false, ..Settings::default() };
        let read: Settings = serde_json::from_str(&serde_json::to_string(&off).unwrap()).unwrap();
        assert!(!read.animate_progress);
    }

    #[test]
    fn collections_round_trip_as_json() {
        use crate::library::{Locator, TrackKey};
        let key = |id: &str| TrackKey { source_id: "s".into(), locator: Locator::Subsonic(id.into()) };
        let collections = Collections {
            liked: vec![key("a")],
            playlists: vec![Playlist { id: "p1".into(), name: "Road trip".into(), tracks: vec![key("a"), key("b")] }],
            lyrics: vec![LyricsPick { track: key("b"), choice: LyricsChoice::Online }],
        };
        let json = serde_json::to_string(&collections).unwrap();
        assert_eq!(serde_json::from_str::<Collections>(&json).unwrap(), collections);
        assert_eq!(serde_json::from_str::<Collections>("{}").unwrap(), Collections::default());
    }

    #[test]
    fn sources_round_trip_as_json() {
        let sources = vec![
            SourceConfig { id: "a".into(), kind: SourceKind::Local { path: "/music".into() }, enabled: true },
            SourceConfig {
                id: "b".into(),
                kind: SourceKind::Subsonic { url: "https://m.example".into(), username: "alice".into() },
                enabled: false,
            },
        ];
        let json = serde_json::to_string(&sources).unwrap();
        assert!(json.contains(r#""type":"subsonic""#));
        assert_eq!(serde_json::from_str::<Vec<SourceConfig>>(&json).unwrap(), sources);
    }

    #[test]
    fn sources_saved_before_the_switch_existed_are_on() {
        let json = r#"[{"id":"a","kind":{"type":"local","path":"/music"}}]"#;
        let sources: Vec<SourceConfig> = serde_json::from_str(json).unwrap();
        assert!(sources[0].enabled);
    }

    #[test]
    fn a_servers_host_is_its_address_without_scheme_or_path() {
        let server = |url: &str| SourceConfig {
            id: "s".into(),
            kind: SourceKind::Subsonic { url: url.into(), username: "me".into() },
            enabled: true,
        };
        assert_eq!(server("https://music.example.org").host().as_deref(), Some("music.example.org"));
        assert_eq!(server("http://192.168.1.5:4533/navidrome").host().as_deref(), Some("192.168.1.5:4533"));
        assert_eq!(
            server("https://me:secret@music.example.org:4533/x").host().as_deref(),
            Some("music.example.org:4533"),
            "a sign-in in the address is not shown"
        );
        let folder = SourceConfig { id: "f".into(), kind: SourceKind::Local { path: "/music".into() }, enabled: true };
        assert_eq!(folder.host(), None);
    }
}
