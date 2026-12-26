//! The main window: title bar with search, navigation rail, library pages,
//! sources management and the now-playing bar.

use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::cell::Cell;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

use gpui_kit::assets::IconName as Lucide;
use gpui_kit::base::ScrollBounce;
use gpui_kit::component::button::{Button, ButtonGroup, ButtonRounded, ButtonVariants as _};
use gpui_kit::component::scroll::{ScrollableElement as _, Scrollbar, ScrollbarMode};
use gpui_kit::component::switch::Switch;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::kbd::Kbd;
use gpui_kit::component::menu::{ContextMenuExt as _, DropdownMenu as _, PopupMenuItem};
use gpui_kit::component::slider::{Slider, SliderEvent, SliderState, SliderValue};
use gpui_kit::component::{
    Disableable as _, Icon, IconName, InteractiveElementExt as _, Selectable as _, Sizable as _, Theme, TitleBar, h_flex, v_flex,
};
use gpui_kit::prelude::*;
use gpui_kit::*;

use crate::backdrop::{self, Mood};
use crate::drawing::{self, Motion};
use crate::config::{self, Across, Collections, LyricPlace, Levelling, LyricsChoice, Playlist, Repeat, ColorStyle, LyricsSize, PlayerPanel, VisualLayout, Visualizer, Settings, SourceConfig, SourceKind, ThemeChoice};
use crate::library::{Library, LyricLine, Locator, Track, TrackKey, current_lyric, format_time, hue_of, lyric_move, next_lyric_at, parse_lyrics};
use crate::media::{self, Media};
use crate::material::{self, DISPLAY_FONT, Material as _, Palette, art};
use crate::player::{Audio, EQ_BANDS, EQ_PRESETS, EQ_RANGE, Player};
use crate::sources::subsonic::PlaylistInfo;
use crate::sources::{self, ServerKind};

const ROW: Pixels = px(56.);
/// Width of the navigation rail.
const RAIL: Pixels = px(88.);

actions!(
    symphh,
    [
        TogglePlay,
        NextTrack,
        PreviousTrack,
        SeekForward,
        SeekBack,
        VolumeUp,
        VolumeDown,
        ToggleMute,
        ToggleShuffle,
        ToggleRepeat,
        FocusSearch,
        GoBack,
        ToggleNowPlaying,
        OpenSettings,
        GoHome,
        GoTracks,
        GoPlaylists,
        ToggleLike,
        ToggleTranslation,
        GoAlbums,
        GoArtists,
        GoSources,
        ShowShortcuts,
        ToggleVisualizer,
    ]
);

/// `sec!("f")` is Ctrl+F on Linux and Windows, Cmd+F on macOS.
#[cfg(target_os = "macos")]
macro_rules! sec {
    ($key:literal) => {
        concat!("cmd-", $key)
    };
}
#[cfg(not(target_os = "macos"))]
macro_rules! sec {
    ($key:literal) => {
        concat!("ctrl-", $key)
    };
}

/// Every shortcut, in the order the Settings page lists them.
const SHORTCUTS: [(&str, &str); 24] = [
    ("space", "Play or pause"),
    (sec!("right"), "Next track"),
    (sec!("left"), "Previous track"),
    ("right", "Forward 5 seconds"),
    ("left", "Back 5 seconds"),
    (sec!("up"), "Volume up"),
    (sec!("down"), "Volume down"),
    ("m", "Mute"),
    ("s", "Shuffle"),
    ("r", "Repeat"),
    (sec!("f"), "Search"),
    ("n", "Open or close now playing"),
    ("v", "Open or close the visualiser"),
    ("escape", "Back"),
    ("l", "Like or unlike the playing track"),
    ("t", "Translate the lyrics to English, or hide the translation"),
    (sec!("1"), "Home"),
    (sec!("2"), "Tracks"),
    (sec!("3"), "Albums"),
    (sec!("4"), "Artists"),
    (sec!("5"), "Playlists"),
    (sec!("6"), "Sources"),
    (sec!(","), "Settings"),
    (sec!("/"), "Show these shortcuts"),
];

/// Free services sympHH asks for things, run by other people at their own cost.
const ABOUT_SERVICES: [(&str, &str, &str); 6] = [
    ("LRCLIB", "Lyrics, timed and plain, from a free and open database kept up by its community.", "https://lrclib.net"),
    ("Apple Music catalogue", "Original titles of songs known by a translated one, to find their lyrics.", "https://music.apple.com"),
    ("MusicBrainz", "The open music encyclopedia, used to find which release an album is.", "https://musicbrainz.org"),
    ("Cover Art Archive", "Album covers, a joint project of MusicBrainz and the Internet Archive.", "https://coverartarchive.org"),
    ("MyMemory", "Machine translation of lyrics, within its free daily allowance.", "https://mymemory.translated.net"),
    ("GitHub", "Hosts the source code, builds the releases and serves the updates.", "https://github.com/symphh-rs/symphh-player"),
];

/// The software, data and fonts inside sympHH.
const ABOUT_BUILT_WITH: [(&str, &str, &str); 13] = [
    ("GPUI", "The interface framework from the Zed editor.", "https://github.com/zed-industries/gpui"),
    ("GPUI Kit", "Buttons, sliders, menus and the rest of the widgets, from Longbridge.", "https://github.com/longbridge/gpui-kit"),
    ("Lucide", "The icons.", "https://lucide.dev"),
    ("rodio and Symphonia", "Decoding and playing audio.", "https://github.com/RustAudio/rodio"),
    ("Lofty", "Reading tags and embedded covers from music files.", "https://github.com/Serial-ATA/lofty-rs"),
    ("Lindera and IPADIC", "Splitting Japanese into words and finding their readings, with the IPA dictionary.", "https://github.com/lindera/lindera"),
    ("pinyin", "Readings for Chinese lyrics.", "https://github.com/mozillazg/rust-pinyin"),
    ("material-colors", "Material You colour schemes from an album cover.", "https://github.com/Aiving/material-colors"),
    ("souvlaki", "Media keys and desktop media controls.", "https://github.com/Sinono3/souvlaki"),
    ("keepawake", "Keeping the screen on while the visualiser runs.", "https://github.com/segevfiner/keepawake-rs"),
    ("ureq", "Talking to servers.", "https://github.com/algesten/ureq"),
    ("Rubik", "The text typeface, by Hubert and Fischer, Meir Sadan and Cyreal.", "https://fonts.google.com/specimen/Rubik"),
    ("Gabarito", "The display typeface, by Naipe Foundry.", "https://fonts.google.com/specimen/Gabarito"),
];

/// Where ideas came from, and what sympHH plays from.
const ABOUT_INSPIRED_BY: [(&str, &str, &str); 7] = [
    ("Navidrome", "A music server sympHH plays from, and the Subsonic API it speaks.", "https://www.navidrome.org"),
    ("Jellyfin", "The free media server sympHH plays from.", "https://jellyfin.org"),
    ("Symphonium", "The idea of one player for every source.", "https://symphonium.app"),
    ("Feishin", "A desktop player for self-hosted music, and how it finds lyrics.", "https://github.com/jeffvli/feishin"),
    ("cava", "How a good audio visualiser analyses sound.", "https://github.com/karlstav/cava"),
    ("end-4 dots-hyprland and iNiR", "Material design on the Linux desktop.", "https://github.com/end-4/dots-hyprland"),
    ("NoCopyrightSounds", "The music in the screenshots.", "https://ncs.io"),
];

/// Register the shortcuts. Plain keys are off while typing in a text field;
/// the ones with a modifier work everywhere.
pub fn bind_keys(cx: &mut App) {
    let predicate = |source: &str| KeyBindingContextPredicate::parse(source).ok().map(Rc::new);
    let idle = predicate("Shell && !Input");
    let always = predicate("Shell");
    let bind = |keys: &str, action: Box<dyn Action>, context: &Option<Rc<KeyBindingContextPredicate>>| {
        KeyBinding::load(keys, action, context.clone(), false, None, cx)
    };
    let (idle, always) = (&idle, &always);
    let bindings: Vec<KeyBinding> = [
        bind("space", Box::new(TogglePlay), idle),
        bind(sec!("right"), Box::new(NextTrack), always),
        bind(sec!("left"), Box::new(PreviousTrack), always),
        bind("right", Box::new(SeekForward), idle),
        bind("left", Box::new(SeekBack), idle),
        bind(sec!("up"), Box::new(VolumeUp), always),
        bind(sec!("down"), Box::new(VolumeDown), always),
        bind("m", Box::new(ToggleMute), idle),
        bind("s", Box::new(ToggleShuffle), idle),
        bind("r", Box::new(ToggleRepeat), idle),
        bind(sec!("f"), Box::new(FocusSearch), always),
        bind("n", Box::new(ToggleNowPlaying), idle),
        bind("v", Box::new(ToggleVisualizer), idle),
        bind("escape", Box::new(GoBack), idle),
        bind("l", Box::new(ToggleLike), idle),
        bind("t", Box::new(ToggleTranslation), idle),
        bind(sec!("1"), Box::new(GoHome), always),
        bind(sec!("2"), Box::new(GoTracks), always),
        bind(sec!("3"), Box::new(GoAlbums), always),
        bind(sec!("4"), Box::new(GoArtists), always),
        bind(sec!("5"), Box::new(GoPlaylists), always),
        bind(sec!("6"), Box::new(GoSources), always),
        bind(sec!(","), Box::new(OpenSettings), always),
        bind(sec!("/"), Box::new(ShowShortcuts), always),
    ]
    .into_iter()
    .filter_map(|binding| binding.inspect_err(|err| log::error!("shortcut not bound: {err:?}")).ok())
    .collect();
    cx.bind_keys(bindings);
}

type MenuAction = Rc<dyn Fn(&mut Shell, &mut Window, &mut Context<Shell>)>;

/// Finds the library tracks a right-click menu was opened on. Empty when they
/// are no longer in the library.
type Clicked = Rc<dyn Fn(&Shell) -> Vec<usize>>;

/// With this many playlists or fewer, right-click menus list them by name;
/// with more, they offer one "Add to playlist…" entry that opens a picker.
const PLAYLISTS_IN_MENU: usize = 3;

/// The "add to playlist" part of a right-click menu. `tracks` looks up which
/// library tracks to add when an entry is clicked; `skip` is the playlist the
/// menu was opened inside.
fn playlist_items(
    mut menu: gpui_kit::component::menu::PopupMenu,
    shell: &WeakEntity<Shell>,
    playlists: &[(String, String)],
    skip: Option<&str>,
    tracks: Clicked,
) -> gpui_kit::component::menu::PopupMenu {
    let offered: Vec<&(String, String)> = playlists.iter().filter(|(id, _)| Some(id.as_str()) != skip).collect();
    if !offered.is_empty() && offered.len() <= PLAYLISTS_IN_MENU {
        for (id, name) in offered {
            let (id, tracks) = (id.clone(), tracks.clone());
            menu = menu.item(menu_item(
                shell,
                format!("Add to {name}"),
                Rc::new(move |this, _, cx| {
                    let picked = this.keys_of(tracks(this));
                    this.add_to_playlist(&id, picked, cx)
                }),
            ));
        }
        return menu;
    }
    menu.item(menu_item(
        shell,
        "Add to playlist…",
        Rc::new(move |this, _, cx| {
            let picked = this.keys_of(tracks(this));
            if !picked.is_empty() {
                this.adding = Some(picked);
                cx.notify();
            }
        }),
    ))
}

/// Plays what a menu was opened on. With nothing left of it, the queue stays.
fn play_clicked(clicked: &Clicked) -> MenuAction {
    let clicked = clicked.clone();
    Rc::new(move |this, window, cx| {
        let tracks = clicked(this);
        if !tracks.is_empty() {
            this.play(tracks, 0, window, cx);
        }
    })
}

/// A right-click menu entry that runs `action` on the shell.
fn menu_item(shell: &WeakEntity<Shell>, label: impl Into<SharedString>, action: MenuAction) -> PopupMenuItem {
    let shell = shell.clone();
    PopupMenuItem::new(label).on_click(move |_, window, cx| {
        shell.update(cx, |this, cx| action(this, window, cx)).ok();
    })
}

#[derive(Clone, PartialEq)]
enum View {
    Home,
    Albums,
    Artists,
    Sources,
    Album { artist: String, title: String },
    Artist(String),
    /// The full now-playing page with the queue.
    Player,
    Settings,
    Tracks,
    Playlists,
    Liked,
    /// A playlist, by id.
    Playlist(String),
    /// A playlist its server keeps, by the source's id and the server's own.
    ServerPlaylist { source: String, id: String },
}

#[derive(Clone, Copy, PartialEq)]
enum TrackSort {
    Title,
    Artist,
    Added,
}

#[derive(Clone, Copy, PartialEq)]
enum AlbumSort {
    Added,
    Title,
    Artist,
}

#[derive(Clone, Copy, PartialEq)]
enum Tab {
    Home,
    Tracks,
    Albums,
    Artists,
    Playlists,
    Sources,
}

impl Tab {
    const ALL: [Tab; 6] = [Tab::Home, Tab::Tracks, Tab::Albums, Tab::Artists, Tab::Playlists, Tab::Sources];

    fn label(self) -> &'static str {
        match self {
            Tab::Home => "Home",
            Tab::Tracks => "Tracks",
            Tab::Playlists => "Playlists",
            Tab::Albums => "Albums",
            Tab::Artists => "Artists",
            Tab::Sources => "Sources",
        }
    }

    fn icon(self) -> Lucide {
        match self {
            Tab::Home => Lucide::House,
            Tab::Tracks => Lucide::Music,
            Tab::Playlists => Lucide::ListMusic,
            Tab::Albums => Lucide::Disc3,
            Tab::Artists => Lucide::MicVocal,
            Tab::Sources => Lucide::Server,
        }
    }

    fn view(self) -> View {
        match self {
            Tab::Home => View::Home,
            Tab::Tracks => View::Tracks,
            Tab::Playlists => View::Playlists,
            Tab::Albums => View::Albums,
            Tab::Artists => View::Artists,
            Tab::Sources => View::Sources,
        }
    }
}

impl View {
    fn tab(&self) -> Option<Tab> {
        match self {
            View::Home => Some(Tab::Home),
            View::Tracks => Some(Tab::Tracks),
            View::Playlists | View::Liked | View::Playlist(_) | View::ServerPlaylist { .. } => {
                Some(Tab::Playlists)
            }
            View::Albums | View::Album { .. } => Some(Tab::Albums),
            View::Artists | View::Artist(_) => Some(Tab::Artists),
            View::Sources => Some(Tab::Sources),
            View::Player | View::Settings => None,
        }
    }
}

/// Where the translation of the current lyrics stands.
#[derive(Clone, Copy, PartialEq)]
enum TranslationState {
    /// Not asked for (yet).
    None,
    Working,
    /// A machine translation is showing.
    Done,
    /// Real English lyrics for the song are showing.
    DoneFromLyrics,
    /// The service's free daily allowance ran out part-way.
    CutShort,
    Failed,
}

/// Height of the visualiser's strip of controls along the bottom.
const VISUAL_STRIP: f32 = 88.;

/// Width of the visualiser's panel of options, and the margin around it.
const VISUAL_PANEL: f32 = 336.;
const VISUAL_PANEL_MARGIN: f32 = 16.;

/// How long the visualiser's backdrop takes to change over.
const BACKDROP_FADE: Duration = Duration::from_millis(900);

/// The visualiser's styles and their names, in the order the menu has them.
const STYLES: [(Visualizer, &str); 12] = [
    (Visualizer::Ring, "Ring"),
    (Visualizer::RingBands, "Spokes"),
    (Visualizer::Halo, "Halo"),
    (Visualizer::Bars, "Bars"),
    (Visualizer::Line, "Line"),
    (Visualizer::Fill, "Fill"),
    (Visualizer::Wave, "Wave"),
    (Visualizer::Ridges, "Ridges"),
    (Visualizer::Dots, "Dots"),
    (Visualizer::Led, "LED"),
    (Visualizer::AsciiBars, "ASCII bars"),
    (Visualizer::AsciiWave, "ASCII line"),
];

/// The sizes the visualiser's lyrics are set in, which depend on their room.
#[derive(Clone, Copy, Debug, PartialEq)]
struct LyricFit {
    /// Text size of the lines, and the height of a row of it.
    size: f32,
    text: f32,
    /// Room between one line and the next.
    gap: f32,
    /// What the sung line has under it: its reading and its English.
    extra: f32,
}

impl LyricFit {
    /// Set `lines` lines as large as suits a room of `width` by `height`.
    /// Beside the drawing (`beside`) long lines may take several rows.
    /// `under` is what the sung line carries, as a share of the text size.
    fn new(lines: usize, beside: bool, (width, height): (f32, f32), furigana: bool, under: f32) -> Self {
        let step = (lines / 2).min(3);
        let at = |size: f32| Self {
            size,
            text: if furigana { size * 1.2 + ruby_height(size) } else { size * 1.24 },
            gap: size * if beside { [0.8, 0.75, 0.65, 0.55][step] } else { 0.42 },
            extra: under * size,
        };
        let largest = if beside {
            (height * [0.092, 0.076, 0.064, 0.054][step]).min(width * 0.064).clamp(20., 96.)
        } else {
            (height * [0.1, 0.085, 0.074, 0.064][step]).clamp([26., 24., 22., 20.][step], 60.)
        };
        let fit = at(largest);
        // Some lines beside the drawing will need a second row.
        let rows = if beside { 1.3 } else { 1. };
        let needed = lines as f32 * (rows * fit.text + fit.gap) + 2. * fit.extra;
        if needed <= height { fit } else { at((largest * height / needed).max(13.)) }
    }

    /// Height of a line that takes `rows` rows.
    fn line(&self, rows: usize) -> f32 {
        rows as f32 * self.text + self.gap
    }

    /// Height of `lines` lines of one row, with the sung one in the exact middle.
    fn height(&self, lines: usize) -> f32 {
        lines as f32 * self.line(1) + 2. * self.extra
    }
}

/// Text size of the furigana over text of `size`.
fn ruby_size(size: f32) -> f32 {
    (size * 0.5).max(11.)
}

/// Height of the row of furigana over text of `size`.
fn ruby_height(size: f32) -> f32 {
    ruby_size(size) * 1.15
}

/// A line of Japanese with kanji: each kanji run carries its reading, half
/// the text size, centred right above it.
fn ruby_line(pieces: Vec<crate::romanize::Ruby>, size: f32) -> Div {
    h_flex().items_end().text_size(px(size)).line_height(px(size * 1.2)).children(pieces.into_iter().map(|piece| {
        v_flex()
            .flex_none()
            .child(match piece.reading {
                Some(reading) => div()
                    .w_full()
                    .text_center()
                    .text_size(px(ruby_size(size)))
                    .line_height(px(ruby_height(size)))
                    .font_weight(FontWeight::NORMAL)
                    .whitespace_nowrap()
                    .child(reading),
                // Keeps every piece the same height, so text shares one baseline.
                None => div().h(px(ruby_height(size))),
            })
            .child(div().w_full().text_center().whitespace_nowrap().child(piece.text))
    }))
}

/// Lyrics of the playing track.
enum Lyrics {
    /// Not asked for yet (the Lyrics panel has not been shown for this track).
    Unloaded,
    Loading,
    Ready(Vec<LyricLine>),
    Missing,
    /// They could not be asked for, so whether there are any is not known.
    Failed,
}

/// Where the self-update stands.
#[derive(Clone, PartialEq)]
enum UpdateState {
    /// Not looked yet.
    Idle,
    Checking,
    UpToDate,
    Downloading(String),
    /// Downloaded and checked; installed on the next start, or at once on request.
    Ready(String),
    /// There is a newer version, but this copy can't replace itself.
    Available(String),
    Failed(String),
}

enum Status {
    Syncing,
    Ready,
    Failed(String),
}

/// The Add server form on the Sources page.
struct ServerForm {
    open: bool,
    kind: ServerKind,
    url: Entity<InputState>,
    username: Entity<InputState>,
    password: Entity<InputState>,
    busy: bool,
    error: Option<String>,
}

/// The playlists one server keeps. They are its own to change, so they are
/// only held in memory and asked for again.
#[derive(Default)]
struct ServerPlaylists {
    lists: Vec<PlaylistInfo>,
    /// Why the list could not be loaded the last time it was asked for.
    error: Option<String>,
    /// The songs last fetched, by playlist id, in the server's order.
    songs: HashMap<String, Vec<TrackKey>>,
}

impl ServerPlaylists {
    /// The server said which playlists it keeps, or could not be asked. Then
    /// what it said before stands.
    fn list_answered(&mut self, answer: anyhow::Result<Vec<PlaylistInfo>>) {
        match answer {
            Ok(lists) => {
                self.songs.retain(|id, _| lists.iter().any(|list| list.id == *id));
                self.lists = lists;
                self.error = None;
            }
            Err(err) => self.error = Some(format!("{err:#}")),
        }
    }

    /// Keep the playlist that was asked for as `id`, and its songs.
    fn store(&mut self, info: PlaylistInfo, id: String, tracks: &[Track]) {
        self.songs.insert(id, tracks.iter().map(Track::key).collect());
        match self.lists.iter_mut().find(|list| list.id == info.id) {
            Some(list) => *list = info,
            None => self.lists.push(info),
        }
    }

    /// The server no longer has this playlist.
    fn forget(&mut self, id: &str) {
        self.lists.retain(|list| list.id != id);
        self.songs.remove(id);
    }
}

pub struct Shell {
    view: View,
    /// Where to return to when the now-playing page is closed.
    before_player: View,
    sources: Vec<SourceConfig>,
    status: HashMap<String, Status>,
    /// Tracks per source id, as last synced, and the songs a server playlist
    /// has brought in since.
    synced: HashMap<String, Vec<Track>>,
    /// The playlists kept by servers, per source id.
    server_playlists: HashMap<String, ServerPlaylists>,
    /// What is being asked for: a source id for its list of playlists, or a
    /// `playlist_request` for the songs of one.
    fetching: HashSet<String>,
    library: Library,
    /// Search results (track indices) for the current query.
    results: Vec<usize>,
    form: ServerForm,
    /// Source id waiting for a second click on Remove.
    confirm_remove: Option<String>,
    /// One-line message shown above the page (errors, notes).
    notice: Option<String>,
    settings: Settings,
    /// Liked songs and playlists.
    collections: Collections,
    track_sort: TrackSort,
    /// Track indices in the order the Tracks page shows them.
    track_view: Vec<usize>,
    tracks_scroll: UniformListScrollHandle,
    playlist_scroll: UniformListScrollHandle,
    /// Name field for a new playlist, and whether it is showing.
    new_playlist: Entity<InputState>,
    naming_playlist: bool,
    /// Tracks waiting for a playlist to be picked in the Add to playlist dialog.
    /// By key: the library may be rebuilt while it is open.
    adding: Option<Vec<TrackKey>>,
    /// Playlist id waiting for a second click on Delete.
    confirm_delete: Option<String>,
    album_sort: AlbumSort,
    /// Show only albums with tracks from this source id.
    source_filter: Option<String>,
    /// Album indices after the filter and sort, as the Albums page shows them.
    album_view: Vec<usize>,
    /// Album cards per row in the grid, from the window width.
    columns: usize,
    /// Width and height of the content pane, from the window size.
    pane: (f32, f32),
    /// Cover the current colour scheme was made from.
    scheme_cover: Option<PathBuf>,
    focus: FocusHandle,
    /// The visualiser is open, covering the whole window.
    visualizer_open: bool,
    /// The visualiser's bottom controls stay visible until then.
    visual_controls_until: std::time::Instant,
    /// The visualiser's panel of options is open, which keeps the controls up.
    visual_options: bool,
    /// The visualiser is locked: it only offers to be unlocked again.
    visual_locked: bool,
    /// Which lyric line is in the middle, with a fraction while the lines move.
    visual_lyric_at: Option<f32>,
    /// Where the ring stands, from -1.0 (left) to 1.0 (right).
    visual_ring_at: f32,
    /// The menu of visualiser styles is open.
    visual_styles: bool,
    /// The layout before it was reset, and whether lyrics were on.
    visual_undo: Option<(VisualLayout, bool)>,
    /// What the Halo, Ridges, LED and Dots styles remember of the music.
    halo_trail: crate::visualizer::Trail,
    ridge_trail: crate::visualizer::Trail,
    peaks: crate::visualizer::Peaks,
    beats: crate::visualizer::Beats,
    /// The picture behind the visualiser, the one it replaces while it fades
    /// in, and since when it does. `backdrop_key` is what it was made from.
    backdrop: Option<std::sync::Arc<RenderImage>>,
    backdrop_before: Option<std::sync::Arc<RenderImage>>,
    backdrop_since: std::time::Instant,
    backdrop_key: Option<(PathBuf, Mood)>,
    /// Which Settings tab is showing.
    settings_tab: usize,
    /// Smoothed loudness per frequency band, and the latest waveform, for the visualiser.
    levels: Vec<f32>,
    /// The Wave style's layers, one after another, eased from frame to frame.
    wave: Vec<f32>,
    /// Each Wave layer's recent loudest point, which its height is scaled by.
    wave_peaks: [f32; WAVE_LAYERS.len()],
    analyzer: crate::visualizer::Analyzer,
    /// When the visualiser last advanced, to know how much time a frame covers.
    visual_frame: std::time::Instant,
    /// How far the circular visualisers have turned, in radians.
    visual_turn: f32,
    /// The main colours of the playing track's cover, and the loop the
    /// visualiser and the progress bar flow through. `flow_key` is what that was last made from:
    /// the colours, and whether the theme is dark.
    cover_colours: Vec<material::Rgb>,
    /// The one colour that stands for the cover, which the theme is made from
    /// too, and what the Wave visualiser is drawn in.
    cover_accent: Option<material::Rgb>,
    accent: material::Flow,
    accent_key: Option<Hsla>,
    flow: material::Flow,
    flow_key: Option<(Vec<material::Rgb>, bool)>,
    /// When the colours last moved on. The visualiser and the progress bar
    /// both see to it, whichever of them is drawn.
    flow_frame: std::time::Instant,
    /// How far the colours have moved along, in turns.
    visual_drift: f32,
    /// Held while the visualiser shows music playing: keeps the screen from
    /// dimming or sleeping, as a video player does. Dropping it lets go.
    awake: Option<keepawake::KeepAwake>,
    /// Asking failed once; don't ask again every frame.
    awake_unavailable: bool,
    lyrics: Lyrics,
    /// A Latin-script reading for each lyric line that has one.
    lyric_readings: Vec<Option<String>>,
    /// An English translation for each lyric line that has one.
    lyric_translations: Vec<Option<String>>,
    /// The language the lyrics are in when it is not English ("ja",
    /// "autodetect", ...), and where their translation stands.
    lyric_language: Option<&'static str>,
    translation: TranslationState,
    /// Whether a fetched translation is showing (the button hides it).
    show_translation: bool,
    /// For Japanese lines with kanji: the line split up with furigana.
    lyric_ruby: Vec<Option<Vec<crate::romanize::Ruby>>>,
    lyrics_scroll: ScrollHandle,
    /// Keeps lists gliding after the wheel or fingers stop.
    momentum: crate::scroll::Momentum,
    /// Where the lyrics view last scrolled to: a line, or the top (`Some(None)`)
    /// before the first one is sung. `None` makes it find its place again.
    lyric_line: Option<Option<usize>>,
    /// Scroll offset the lyrics view is gliding towards.
    lyric_target: Option<f32>,
    /// Auto-scroll is paused until then, after the user scrolled by hand.
    lyric_hold: Option<std::time::Instant>,
    /// The Ctrl+/ shortcuts overlay is open.
    show_shortcuts: bool,
    /// Whether the now-playing page was showing at the last render, and a
    /// counter that restarts the enter/leave animations when that flips.
    was_immersive: bool,
    mode_epoch: usize,
    /// When that last flipped, and whether to animate it: not when coming
    /// back from the visualiser, which only covered the page.
    mode_since: std::time::Instant,
    mode_animates: bool,
    /// Bumped per library rebuild so an older online cover lookup stops.
    cover_epoch: u64,
    /// Volume to return to when unmuting.
    muted: Option<f32>,
    update: UpdateState,
    /// Where the shown lyrics came from, and whether the other place may have some too.
    lyric_origin: Option<(sources::LyricsOrigin, bool)>,
    /// Which of the player page's volume and speed pills the pointer is over.
    open_pill: Option<&'static str>,
    /// Where the open pill is on screen.
    pill_bounds: Rc<Cell<Bounds<Pixels>>>,
    /// Clock for the seek bar's wave animation.
    started_at: std::time::Instant,
    /// The two seek bars and the large parts of the window, each a view
    /// of its own: a seek bar moves with every frame, and the parts it
    /// doesn't touch are then reused instead of being built again.
    page_seek: Entity<SeekBar>,
    bar_seek: Entity<SeekBar>,
    rail_pane: Entity<Pane>,
    page_pane: Entity<Pane>,
    side_pane: Entity<Pane>,
    /// Where the now-playing page's seek bar was last painted.
    page_seek_bounds: Rc<Cell<Bounds<Pixels>>>,
    /// The same, for the seek bar in the bottom bar.
    bar_seek_bounds: Rc<Cell<Bounds<Pixels>>>,
    /// Position (0..1) under the pointer while a seek bar is being dragged.
    scrub: Option<f32>,
    /// How far the page is scrolled, and Home's row of albums. Kept here, not
    /// in the page, so they survive the visualiser covering it.
    page_scroll: ScrollHandle,
    recent_scroll: ScrollHandle,
    albums_scroll: UniformListScrollHandle,
    artists_scroll: UniformListScrollHandle,
    results_scroll: UniformListScrollHandle,
    queue_scroll: UniformListScrollHandle,

    player: Option<Player>,
    /// The system's media controls (MPRIS and the like), when available.
    media: Option<Media>,
    /// Last whole second reported to the system, to report each only once.
    media_second: u32,
    queue: Vec<Track>,
    /// Bumped whenever the queue's contents change, so it gets saved.
    queue_rev: u64,
    /// What the saved session last recorded; a change triggers a save.
    saved: (u64, usize, u32, bool, bool, u32),
    /// Where to pick the track up when Play is first pressed after a launch.
    resume_at: Option<u32>,
    /// Set by Play to say the next start should honour `resume_at`.
    resuming: bool,
    /// Seek to do as soon as the starting track is loaded.
    pending_seek: Option<u32>,
    position: usize,
    /// Bumped for every track start, so a slow download can't start a stale track.
    generation: u64,
    playing: bool,
    loading: bool,
    elapsed: u32,
    shuffle: bool,
    /// The queue position that follows the current track on its own, if any.
    /// Chosen when a track starts, so preloading and shuffle agree.
    next_up: Option<usize>,
    /// The next track's audio, downloaded ahead of time (remote tracks only).
    /// The next track's audio, already in the song cache.
    preloaded: Option<(TrackKey, sources::Song)>,
    /// How much memory the playing track's audio takes; 0 when it plays from a file.
    playing_bytes: usize,
    /// The song-cache file the playing track is read from, so it isn't removed.
    playing_file: Option<PathBuf>,
    song_cache_slider: Entity<SliderState>,
    preloading: Option<TrackKey>,
    /// The next track is already lined up in the player for a gapless join.
    gapless_queued: bool,
    /// Seconds of crossfade the next start should use (set for automatic transitions).
    blend_next: Option<f32>,
    /// Stop when the current track ends, once.
    stop_after: bool,
    /// Pause at this time, or at the end of the current track.
    sleep_at: Option<std::time::Instant>,
    sleep_after_track: bool,
    /// Which sleep timer choice is selected (0 is off), for the Settings page.
    sleep_choice: usize,
    /// Sliders of the Playback settings.
    eq_sliders: Vec<Entity<SliderState>>,
    preamp_slider: Entity<SliderState>,
    balance_slider: Entity<SliderState>,
    crossfade_slider: Entity<SliderState>,
    speed_slider: Entity<SliderState>,
    rng: u64,

    search: Entity<InputState>,
    volume: Entity<SliderState>,
    _subscriptions: Vec<Subscription>,
}

impl Shell {
    pub fn new(settings: Settings, window: &mut Window, cx: &mut Context<Self>) -> Self {
        // The visualiser used to be a side panel; it is its own view now.
        let mut settings = settings;
        if settings.player_panel == PlayerPanel::Visual {
            settings.player_panel = PlayerPanel::Queue;
        }
        Theme::set_scrollbar_mode(ScrollbarMode::Always, cx);
        let search = cx.new(|cx| InputState::new(window, cx).placeholder("Search all sources"));
        let volume = cx.new(|_| SliderState::new().min(0.).max(1.).step(0.01).default_value(0.8));
        let playback = settings.playback.clone();
        let eq_sliders: Vec<Entity<SliderState>> = playback
            .effects
            .eq
            .iter()
            .map(|gain| {
                let gain = *gain;
                cx.new(|_| SliderState::new().min(-EQ_RANGE).max(EQ_RANGE).step(0.5).default_value(gain))
            })
            .collect();
        let preamp_slider = cx.new(|_| {
            SliderState::new().min(-EQ_RANGE).max(EQ_RANGE).step(0.5).default_value(playback.effects.preamp)
        });
        let balance_slider =
            cx.new(|_| SliderState::new().min(-1.).max(1.).step(0.05).default_value(playback.effects.balance));
        let song_cache_slider = cx.new(|_| {
            SliderState::new().min(0.).max(1.).step(0.005).default_value(cache_slider_position(settings.song_cache_mb))
        });
        let crossfade_slider = cx.new(|_| SliderState::new().min(0.).max(12.).step(0.5).default_value(playback.crossfade));
        let speed_slider = cx.new(|_| SliderState::new().min(0.5).max(2.).step(0.05).default_value(playback.speed));
        let form = ServerForm {
            open: false,
            kind: ServerKind::Subsonic,
            url: cx.new(|cx| InputState::new(window, cx).placeholder("https://music.example.org")),
            username: cx.new(|cx| InputState::new(window, cx).placeholder("Username")),
            password: cx.new(|cx| InputState::new(window, cx).placeholder("Password").masked(true)),
            busy: false,
            error: None,
        };

        let _subscriptions = vec![
            // Light/dark follows the OS; there is no in-app switch.
            // Follows the OS while the Theme setting is System.
            cx.observe_window_appearance(window, |this, window, cx| {
                material::apply_mode(this.settings.theme, Some(window), cx);
            }),
            cx.subscribe(&search, |this, _, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    this.refresh_results(cx);
                    cx.notify();
                }
            }),
            cx.subscribe(&form.url, |_, _, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    cx.notify();
                }
            }),
            cx.subscribe(&volume, |this, _, event: &SliderEvent, cx| {
                let (SliderEvent::Change(v) | SliderEvent::Release(v)) = event;
                this.apply_volume(single(*v));
                // Moving the slider by hand ends a mute.
                if single(*v) > 0. {
                    this.muted = None;
                }
                cx.notify();
            }),
        ];

        let mut notice = None;
        let new_playlist = cx.new(|cx| InputState::new(window, cx).placeholder("Late night drive"));
        let collections = config::load_collections().unwrap_or_else(|err| {
            notice = Some(format!("Could not load your playlists: {err:#}"));
            Collections::default()
        });
        let player = match Player::open() {
            Ok(player) => Some(player),
            Err(err) => {
                notice = Some(err.to_string());
                None
            }
        };
        let sources = match config::load_sources() {
            Ok(sources) => sources,
            Err(err) => {
                notice = Some(format!("Could not load your sources: {err:#}"));
                Vec::new()
            }
        };

        let mut this = Self {
            view: View::Home,
            before_player: View::Home,
            sources,
            status: HashMap::new(),
            synced: HashMap::new(),
            server_playlists: HashMap::new(),
            fetching: HashSet::new(),
            library: Library::default(),
            results: Vec::new(),
            form,
            confirm_remove: None,
            notice,
            settings,
            collections,
            track_sort: TrackSort::Title,
            track_view: Vec::new(),
            tracks_scroll: UniformListScrollHandle::new(),
            playlist_scroll: UniformListScrollHandle::new(),
            new_playlist,
            naming_playlist: false,
            adding: None,
            confirm_delete: None,
            album_sort: AlbumSort::Added,
            source_filter: None,
            album_view: Vec::new(),
            columns: 4,
            pane: (1100., 650.),
            scheme_cover: None,
            focus: cx.focus_handle(),
            visualizer_open: false,
            visual_controls_until: std::time::Instant::now(),
            visual_options: false,
            visual_locked: false,
            visual_lyric_at: None,
            visual_ring_at: 0.,
            visual_styles: false,
            visual_undo: None,
            halo_trail: crate::visualizer::Trail::new(1. / 60., drawing::HALO_LAYERS * drawing::HALO_LAG),
            ridge_trail: crate::visualizer::Trail::new(drawing::RIDGE_EVERY, drawing::RIDGES),
            peaks: Default::default(),
            beats: Default::default(),
            backdrop: None,
            backdrop_before: None,
            backdrop_since: std::time::Instant::now(),
            backdrop_key: None,
            settings_tab: 0,
            levels: vec![0.; 48],
            wave: vec![0.; WAVE_POINTS * WAVE_LAYERS.len()],
            wave_peaks: [0.; WAVE_LAYERS.len()],
            analyzer: crate::visualizer::Analyzer::new(48),
            visual_frame: std::time::Instant::now(),
            visual_turn: 0.,
            cover_colours: Vec::new(),
            cover_accent: None,
            accent: Default::default(),
            accent_key: None,
            flow: material::Flow::default(),
            flow_key: None,
            flow_frame: std::time::Instant::now(),
            visual_drift: 0.,
            awake: None,
            awake_unavailable: false,
            lyrics: Lyrics::Unloaded,
            lyric_readings: Vec::new(),
            lyric_ruby: Vec::new(),
            lyric_translations: Vec::new(),
            lyric_language: None,
            translation: TranslationState::None,
            show_translation: true,
            lyrics_scroll: ScrollHandle::new(),
            momentum: Default::default(),
            lyric_line: None,
            lyric_target: None,
            lyric_hold: None,
            show_shortcuts: false,
            was_immersive: false,
            mode_epoch: 0,
            mode_since: std::time::Instant::now(),
            mode_animates: false,
            cover_epoch: 0,
            muted: None,
            update: UpdateState::Idle,
            lyric_origin: None,
            open_pill: None,
            pill_bounds: Rc::new(Cell::new(Bounds::default())),
            started_at: std::time::Instant::now(),
            page_seek: SeekBar::new(SeekPlace::Page, cx),
            bar_seek: SeekBar::new(SeekPlace::Bar, cx),
            rail_pane: Pane::new(Part::Rail, cx),
            page_pane: Pane::new(Part::Page, cx),
            side_pane: Pane::new(Part::Side, cx),
            page_seek_bounds: Rc::new(Cell::new(Bounds::default())),
            bar_seek_bounds: Rc::new(Cell::new(Bounds::default())),
            scrub: None,
            page_scroll: ScrollHandle::new(),
            recent_scroll: ScrollHandle::new(),
            albums_scroll: UniformListScrollHandle::new(),
            artists_scroll: UniformListScrollHandle::new(),
            results_scroll: UniformListScrollHandle::new(),
            queue_scroll: UniformListScrollHandle::new(),
            player,
            media: Media::open(window),
            media_second: 0,
            queue: Vec::new(),
            queue_rev: 0,
            saved: (0, 0, 0, false, false, 80),
            resume_at: None,
            resuming: false,
            pending_seek: None,
            position: 0,
            generation: 0,
            playing: false,
            loading: false,
            elapsed: 0,
            shuffle: false,
            next_up: None,
            preloaded: None,
            playing_file: None,
            playing_bytes: 0,
            song_cache_slider,
            preloading: None,
            gapless_queued: false,
            blend_next: None,
            stop_after: false,
            sleep_at: None,
            sleep_after_track: false,
            sleep_choice: 0,
            eq_sliders,
            preamp_slider,
            balance_slider,
            crossfade_slider,
            speed_slider,
            rng: std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos() as u64)
                .unwrap_or(1)
                | 1,
            search,
            volume,
            _subscriptions,
        };
        this.apply_volume(0.8);
        if let Some(player) = &this.player {
            player.set_effects(&this.settings.playback.effects);
            player.set_speed(this.settings.playback.speed);
        }
        this.watch_playback_sliders(cx);
        this.restore_session(window, cx);
        for source in this.enabled_sources().cloned().collect::<Vec<_>>() {
            this.sync(source, cx);
        }

        // Twice a second: move the seek bar and go to the next track at the end.
        cx.spawn_in(window, async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_millis(500)).await;
                if this.update_in(cx, |this, window, cx| this.tick(window, cx)).is_err() {
                    break;
                }
            }
        })
        .detach();

        // Media keys and desktop widgets: act on their commands promptly.
        cx.spawn_in(window, async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_millis(100)).await;
                let alive = this.update_in(cx, |this, window, cx| {
                    this.handle_media_commands(window, cx);
                    this.transitions(window, cx);
                });
                if alive.is_err() {
                    break;
                }
            }
        })
        .detach();

        if this.settings.auto_update {
            this.check_for_update(cx);
        }
        this
    }

    // ---- Updates -------------------------------------------------------

    /// Look for a newer release; download it when this copy can install it.
    fn check_for_update(&mut self, cx: &mut Context<Self>) {
        if matches!(self.update, UpdateState::Checking | UpdateState::Downloading(_)) {
            return;
        }
        self.update = UpdateState::Checking;
        cx.notify();
        let looking = cx.background_executor().spawn(async { crate::update::check() });
        cx.spawn(async move |this, cx| {
            let offer = match looking.await {
                Ok(Some(offer)) => offer,
                other => {
                    let state = match other {
                        Err(err) => {
                            log::warn!("update check: {err:#}");
                            UpdateState::Failed(format!("{err:#}"))
                        }
                        _ => UpdateState::UpToDate,
                    };
                    this.update(cx, |this, cx| {
                        this.update = state;
                        cx.notify();
                    })
                    .ok();
                    return;
                }
            };
            let version = offer.version.clone();
            let already = crate::update::staged().is_some_and(|(staged, _)| staged == version);
            let installable = offer.installable();
            let state = match (already && installable, installable) {
                (true, _) => UpdateState::Ready(version.clone()),
                (false, true) => UpdateState::Downloading(version.clone()),
                (false, false) => UpdateState::Available(version.clone()),
            };
            let downloading = matches!(state, UpdateState::Downloading(_));
            this.update(cx, |this, cx| {
                this.update = state;
                cx.notify();
            })
            .ok();
            if !downloading {
                return;
            }
            let fetched = cx.background_executor().spawn(async move { crate::update::download(&offer) }).await;
            this.update(cx, |this, cx| {
                this.update = match fetched {
                    Ok(()) => UpdateState::Ready(version),
                    Err(err) => {
                        log::warn!("update download: {err:#}");
                        UpdateState::Failed(format!("{err:#}"))
                    }
                };
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Swap in the downloaded update and start it, leaving this copy.
    fn restart_to_update(&mut self, cx: &mut Context<Self>) {
        // Whatever is playing is picked up again by the new copy.
        self.queue_rev += 1;
        self.save_session_if_changed(cx);
        let result = crate::update::install_staged().and_then(|exe| match exe {
            Some(exe) => crate::update::relaunch(&exe),
            None => anyhow::bail!("the downloaded update is no longer there"),
        });
        if let Err(err) = result {
            self.update = UpdateState::Failed(format!("{err:#}"));
            cx.notify();
        }
    }

    // ---- Sources -------------------------------------------------------

    fn source(&self, id: &str) -> Option<&SourceConfig> {
        self.sources.iter().find(|s| s.id == id)
    }

    /// The sources whose songs are shown.
    fn enabled_sources(&self) -> impl Iterator<Item = &SourceConfig> {
        self.sources.iter().filter(|s| s.enabled)
    }

    fn is_enabled(&self, id: &str) -> bool {
        self.source(id).is_some_and(|s| s.enabled)
    }

    /// Show or hide a source's songs.
    fn enable_source(&mut self, id: &str, on: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(index) = self.sources.iter().position(|s| s.id == id) else { return };
        let was = std::mem::replace(&mut self.sources[index].enabled, on);
        if let Err(err) = config::save_sources(&self.sources) {
            self.sources[index].enabled = was;
            self.notice = Some(format!("Could not save the source: {err:#}"));
            cx.notify();
            return;
        }
        if !on {
            self.server_playlists.remove(id);
        }
        self.drop_hidden_songs(window, cx);
        self.rebuild(cx);
        if on {
            let source = self.sources[index].clone();
            if self.synced.contains_key(id) {
                self.fetch_playlists(source.clone(), cx);
                self.fetch_covers(source, cx);
            } else if !matches!(self.status.get(id), Some(Status::Syncing)) {
                self.sync(source, cx);
            }
        }
    }

    /// Take songs out of the queue whose source was switched off or removed.
    /// If one of them is current, the next one left takes over.
    fn drop_hidden_songs(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let mut queue = std::mem::take(&mut self.queue);
        let lined_up = self.next_up.filter(|_| self.gapless_queued);
        let thinned = thin_out(&mut queue, self.position, lined_up, |t| !self.is_enabled(&t.source_id));
        self.queue = queue;
        let Some(thinned) = thinned else { return };
        self.queue_rev += 1;
        self.position = thinned.position;
        self.next_up = thinned.lined_up;
        if !thinned.playing_went {
            self.plan_next(cx);
            cx.notify();
            return;
        }
        let follows = self.position < self.queue.len();
        let go_on = (self.playing || self.loading)
            && !self.queue.is_empty()
            && (follows || self.settings.playback.repeat == Repeat::All);
        if !follows {
            self.position = 0;
        }
        self.stop();
        // Where the song that went was left off means nothing to this one.
        self.resume_at = None;
        if go_on {
            self.start_current(window, cx);
        } else {
            self.begin_track(cx);
            self.publish_media();
        }
    }

    fn is_syncing(&self, id: &str) -> bool {
        matches!(self.status.get(id), Some(Status::Syncing))
    }

    /// (Re)load a source's tracks in the background.
    fn sync(&mut self, source: SourceConfig, cx: &mut Context<Self>) {
        self.status.insert(source.id.clone(), Status::Syncing);
        cx.notify();
        let task = cx.background_executor().spawn({
            let source = source.clone();
            async move { sources::sync(&source) }
        });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            this.update(cx, |this, cx| {
                // The source may have been removed while it was syncing.
                if this.source(&source.id).is_none() {
                    return;
                }
                match result {
                    Ok(tracks) => {
                        this.status.insert(source.id.clone(), Status::Ready);
                        this.synced.insert(source.id.clone(), tracks);
                        this.rebuild(cx);
                        this.fetch_playlists(source.clone(), cx);
                        // Songs only the open playlist had brought in went with
                        // the old tracks: fetch it again to get them back.
                        if let View::ServerPlaylist { source: from, id } = this.view.clone()
                            && from == source.id
                        {
                            this.fetch_playlist(&from, &id, cx);
                        }
                        this.fetch_covers(source, cx);
                    }
                    Err(err) => {
                        this.status.insert(source.id.clone(), Status::Failed(format!("{err:#}")));
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Whether a source can be asked for playlists: a Subsonic server that is
    /// switched on.
    fn has_playlists(&self, id: &str) -> bool {
        self.source(id).is_some_and(|s| s.enabled && matches!(s.kind, SourceKind::Subsonic { .. }))
    }

    /// Ask a server in the background which playlists it keeps.
    fn fetch_playlists(&mut self, source: SourceConfig, cx: &mut Context<Self>) {
        if !self.has_playlists(&source.id) || !self.fetching.insert(source.id.clone()) {
            return;
        }
        cx.notify();
        let task = cx.background_executor().spawn({
            let source = source.clone();
            async move { sources::playlists(&source) }
        });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            this.update(cx, |this, cx| {
                this.fetching.remove(&source.id);
                cx.notify();
                // The source may have been switched off or removed meanwhile.
                if !this.is_enabled(&source.id) {
                    return;
                }
                this.server_playlists.entry(source.id).or_default().list_answered(result);
            })
            .ok();
        })
        .detach();
    }

    /// Ask a server in the background for the songs of one of its playlists.
    fn fetch_playlist(&mut self, source_id: &str, playlist: &str, cx: &mut Context<Self>) {
        if !self.has_playlists(source_id) {
            return;
        }
        let Some(source) = self.source(source_id).cloned() else { return };
        let fetching = playlist_request(source_id, playlist);
        if !self.fetching.insert(fetching.clone()) {
            return;
        }
        cx.notify();
        let id = playlist.to_string();
        let task = cx.background_executor().spawn({
            let (source, id) = (source.clone(), id.clone());
            async move { sources::playlist(&source, &id) }
        });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            this.update(cx, |this, cx| {
                this.fetching.remove(&fetching);
                cx.notify();
                // The source may have been switched off or removed meanwhile.
                if !this.is_enabled(&source.id) {
                    return;
                }
                match result {
                    Ok(Some((info, tracks))) => {
                        this.server_playlists.entry(source.id.clone()).or_default().store(info, id, &tracks);
                        // Rows work by library position, so songs the library
                        // has not seen join it. Before the first sync they
                        // wait: an entry in `synced` means it is done.
                        let new = unknown_tracks(&this.library.by_key, &tracks);
                        if new.is_empty() {
                            return;
                        }
                        if let Some(synced) = this.synced.get_mut(&source.id) {
                            synced.extend(new);
                            this.rebuild(cx);
                            this.fetch_covers(source, cx);
                        } else if !this.is_syncing(&source.id) {
                            // The first sync failed, but the server answers now.
                            // Only then: a sync asks for the open playlist again,
                            // so one after every answer would never end.
                            this.sync(source, cx);
                        }
                    }
                    Ok(None) => {
                        if let Some(kept) = this.server_playlists.get_mut(&source.id) {
                            kept.forget(&id);
                        }
                    }
                    // On any other page the notice would come out of nowhere.
                    Err(err) => {
                        let open = View::ServerPlaylist { source: source.id.clone(), id: id.clone() };
                        if this.view == open {
                            this.notice = Some(format!("Could not load the playlist: {err:#}"));
                        } else {
                            log::warn!("playlist {id} from {}: {err:#}", source.id);
                        }
                    }
                }
            })
            .ok();
        })
        .detach();
    }

    /// Download covers a remote source has that are not cached yet, in
    /// batches, refreshing the library after each batch.
    fn fetch_covers(&mut self, source: SourceConfig, cx: &mut Context<Self>) {
        if !self.is_enabled(&source.id) {
            return;
        }
        let mut missing: Vec<(String, PathBuf)> = self
            .synced
            .get(&source.id)
            .into_iter()
            .flatten()
            .filter_map(|t| Some((t.cover_id.clone()?, t.cover.clone()?)))
            .collect();
        missing.sort();
        missing.dedup();
        missing.retain(|(_, path)| sources::wants_cover(path));
        if missing.is_empty() {
            return;
        }
        cx.spawn(async move |this, cx| {
            for batch in missing.chunks(16) {
                let task = cx.background_executor().spawn({
                    let (source, batch) = (source.clone(), batch.to_vec());
                    async move { sources::fetch_covers(&source, &batch) }
                });
                if let Err(err) = task.await {
                    log::warn!("covers for {}: {err:#}", source.id);
                    return;
                }
                // Only fill in the new covers: no re-sort, no scroll jump.
                let alive = this.update(cx, |this, cx| {
                    let alive = this.is_enabled(&source.id);
                    if alive && this.library.refresh_covers() {
                        this.adopt_queue_covers();
                        this.publish_media();
                        this.update_scheme(cx);
                        cx.notify();
                    }
                    alive
                });
                if !matches!(alive, Ok(true)) {
                    return;
                }
            }
        })
        .detach();
    }

    /// Give queued tracks the covers that arrived after they were queued.
    fn adopt_queue_covers(&mut self) {
        for track in self.queue.iter_mut().filter(|t| t.cover.is_none()) {
            let album = self.library.albums.iter().find(|a| a.title == track.album && a.artist == track.album_artist);
            track.cover = album.and_then(|a| a.cover.clone());
        }
    }

    /// Rebuild the merged library from what each enabled source last synced,
    /// and the songs a server playlist has brought in since.
    fn rebuild(&mut self, cx: &mut Context<Self>) {
        let tracks = self
            .enabled_sources()
            .filter_map(|s| self.synced.get(&s.id))
            .flatten()
            .cloned()
            .collect();
        self.library = Library::build(tracks);
        if self.source_filter.as_ref().is_some_and(|id| !self.is_enabled(id)) {
            self.source_filter = None;
        }
        self.refresh_album_view();
        self.refresh_track_view();
        self.fetch_online_covers(cx);
        self.refresh_results(cx);
        cx.notify();
    }

    /// Apply the source filter and sort to the album list.
    fn refresh_album_view(&mut self) {
        let lib = &self.library;
        let mut view: Vec<usize> = match self.album_sort {
            AlbumSort::Added => lib.recent_albums.clone(),
            // The library is already ordered by artist, then album.
            AlbumSort::Artist => (0..lib.albums.len()).collect(),
            AlbumSort::Title => {
                let mut all: Vec<usize> = (0..lib.albums.len()).collect();
                all.sort_by_cached_key(|&i| lib.albums[i].title.to_lowercase());
                all
            }
        };
        if let Some(source) = &self.source_filter {
            view.retain(|&i| lib.albums[i].tracks.iter().any(|&t| &lib.tracks[t].source_id == source));
        }
        self.album_view = view;
    }

    /// Order the Tracks page by the chosen sort.
    fn refresh_track_view(&mut self) {
        let lib = &self.library;
        self.track_view = match self.track_sort {
            TrackSort::Added => lib.recent_tracks.clone(),
            // The library is already ordered by artist, album, then track number.
            TrackSort::Artist => (0..lib.tracks.len()).collect(),
            TrackSort::Title => {
                let mut all: Vec<usize> = (0..lib.tracks.len()).collect();
                all.sort_by_cached_key(|&i| lib.tracks[i].title.to_lowercase());
                all
            }
        };
    }

    fn save_collections(&mut self) {
        if let Err(err) = config::save_collections(&self.collections) {
            self.notice = Some(format!("Could not save your playlists: {err:#}"));
        }
    }

    /// Which lyrics the user picked for a track; `Auto` when they never did.
    fn lyrics_choice(&self, key: &TrackKey) -> LyricsChoice {
        self.collections.lyrics.iter().find(|pick| &pick.track == key).map(|pick| pick.choice).unwrap_or_default()
    }

    /// Remember which lyrics to use for the playing track, and show them.
    fn choose_lyrics(&mut self, choice: LyricsChoice, cx: &mut Context<Self>) {
        let Some(key) = self.current().map(Track::key) else { return };
        self.collections.lyrics.retain(|pick| pick.track != key);
        self.collections.lyrics.push(config::LyricsPick { track: key, choice });
        self.save_collections();
        // A translation belongs to the lyrics it was made from.
        self.lyric_translations.clear();
        self.translation = TranslationState::None;
        self.show_translation = false;
        self.lyric_line = None;
        self.load_lyrics(cx);
        cx.notify();
    }

    fn is_liked(&self, key: &TrackKey) -> bool {
        self.collections.liked.contains(key)
    }

    fn toggle_like(&mut self, key: TrackKey, cx: &mut Context<Self>) {
        match self.collections.liked.iter().position(|k| *k == key) {
            Some(at) => {
                self.collections.liked.remove(at);
            }
            None => self.collections.liked.push(key),
        }
        self.save_collections();
        cx.notify();
    }

    /// Library indices of the liked songs, newest like first. Tracks whose
    /// source is not loaded (yet) are skipped, not forgotten.
    fn liked_tracks(&self) -> Vec<usize> {
        self.collections.liked.iter().rev().filter_map(|k| self.library.by_key.get(k).copied()).collect()
    }

    fn playlist(&self, id: &str) -> Option<&Playlist> {
        self.collections.playlists.iter().find(|p| p.id == id)
    }

    fn playlist_tracks(&self, id: &str) -> Vec<usize> {
        self.playlist(id)
            .map(|p| p.tracks.iter().filter_map(|k| self.library.by_key.get(k).copied()).collect())
            .unwrap_or_default()
    }

    /// Library indices of a server playlist's songs, in the server's order.
    /// `None` until they have been fetched.
    fn server_playlist_tracks(&self, source: &str, id: &str) -> Option<Vec<usize>> {
        let songs = self.server_playlists.get(source)?.songs.get(id)?;
        Some(held_tracks(&self.library, songs))
    }

    /// Create a playlist from the name field. Returns its id.
    fn create_playlist(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<String> {
        let name = self.new_playlist.read(cx).value().trim().to_string();
        if name.is_empty() {
            return None;
        }
        let id = config::new_id();
        self.collections.playlists.push(Playlist { id: id.clone(), name, tracks: Vec::new() });
        self.save_collections();
        self.naming_playlist = false;
        self.new_playlist.update(cx, |input, cx| input.set_value("", window, cx));
        // The name field is about to disappear; keep focus in the window so shortcuts work.
        self.focus.focus(window, cx);
        cx.notify();
        Some(id)
    }

    fn keys_of(&self, tracks: Vec<usize>) -> Vec<TrackKey> {
        tracks.into_iter().map(|i| self.library.tracks[i].key()).collect()
    }

    /// Add tracks to a playlist, skipping ones already in it or no longer in
    /// the library.
    fn add_to_playlist(&mut self, id: &str, tracks: Vec<TrackKey>, cx: &mut Context<Self>) {
        let keys = self.keys_of(held_tracks(&self.library, &tracks));
        if keys.is_empty() {
            return;
        }
        let Some(playlist) = self.collections.playlists.iter_mut().find(|p| p.id == id) else { return };
        let before = playlist.tracks.len();
        for key in keys {
            if !playlist.tracks.contains(&key) {
                playlist.tracks.push(key);
            }
        }
        let (added, name) = (playlist.tracks.len() - before, playlist.name.clone());
        self.notice = Some(if added == 0 {
            format!("Already in {name}.")
        } else {
            format!("Added {} to {name}.", plural(added, "track"))
        });
        self.save_collections();
        cx.notify();
    }

    fn remove_from_playlist(&mut self, id: &str, key: &TrackKey, cx: &mut Context<Self>) {
        if let Some(playlist) = self.collections.playlists.iter_mut().find(|p| p.id == id) {
            playlist.tracks.retain(|k| k != key);
            self.save_collections();
            cx.notify();
        }
    }

    fn delete_playlist(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.collections.playlists.retain(|p| p.id != id);
        self.confirm_delete = None;
        self.save_collections();
        self.go(View::Playlists, window, cx);
    }

    fn save_settings(&mut self) {
        if let Err(err) = config::save_settings(&self.settings) {
            self.notice = Some(format!("Could not save settings: {err:#}"));
        }
    }

    /// Re-apply colours after the palette or style setting changed.
    fn recolor(&mut self, cx: &mut Context<Self>) {
        self.scheme_cover = None;
        self.update_scheme(cx);
    }

    /// Look up covers online for albums that still have none, one a second.
    fn fetch_online_covers(&mut self, cx: &mut Context<Self>) {
        self.cover_epoch += 1;
        if !self.settings.auto_fetch {
            return;
        }
        let epoch = self.cover_epoch;
        let wanted: Vec<(String, String, PathBuf)> = self
            .library
            .albums
            .iter()
            .filter(|a| a.cover.is_none() && !a.title.starts_with("Unknown") && !a.artist.starts_with("Unknown"))
            .filter_map(|a| Some((a.artist.clone(), a.title.clone(), sources::online_cover_path(&a.artist, &a.title).ok()?)))
            .filter(|(_, _, path)| sources::wants_cover(path))
            .collect();
        if wanted.is_empty() {
            return;
        }
        cx.spawn(async move |this, cx| {
            for (artist, album, path) in wanted {
                // The album's own server may have supplied a cover by now.
                let needed = this.update(cx, |this, _| {
                    (this.cover_epoch == epoch).then(|| {
                        this.library.albums.iter().any(|a| a.cover.is_none() && a.title == album && a.artist == artist)
                    })
                });
                match needed {
                    Ok(Some(true)) => {}
                    Ok(Some(false)) => continue,
                    _ => return,
                }
                let found = cx
                    .background_executor()
                    .spawn(async move { sources::fetch_online_cover(&artist, &album, &path) })
                    .await;
                let current = this.update(cx, |this, cx| {
                    if this.cover_epoch != epoch {
                        return false;
                    }
                    if found && this.library.refresh_covers() {
                        this.adopt_queue_covers();
                        this.publish_media();
                        this.update_scheme(cx);
                        cx.notify();
                    }
                    true
                });
                if !matches!(current, Ok(true)) {
                    return;
                }
                cx.background_executor().timer(sources::coverart::PAUSE).await;
            }
        })
        .detach();
    }

    /// Seconds into the track, to the fraction: live from the player when a
    /// track is loaded, the last known value otherwise.
    fn exact_position(&self) -> f32 {
        match &self.player {
            // Also right while paused, as long as the track is loaded.
            Some(player) if !self.loading && !player.finished() => player.position().as_secs_f32(),
            _ => self.elapsed as f32,
        }
    }

    /// How long until the Lyrics panel has something new to show by itself:
    /// the next line, or following again after a scroll by hand.
    fn lyrics_wait(&self) -> Option<Duration> {
        let Lyrics::Ready(lines) = &self.lyrics else { return None };
        if self.settings.player_panel != PlayerPanel::Lyrics || !self.playing || self.loading {
            return None;
        }
        let position = self.exact_position();
        let line = next_lyric_at(lines, position)
            .map(|at| Duration::from_secs_f32((at - position) / self.settings.playback.speed.max(0.25)));
        let hold = self.lyric_hold.map(|until| until.saturating_duration_since(std::time::Instant::now()));
        // The player's position moves in small steps, so don't ask again too soon.
        line.into_iter().chain(hold).min().map(|wait| wait.max(Duration::from_millis(5)))
    }

    /// Keep the sung line of timed lyrics in the middle of the view, gliding
    /// to it. Called whenever the Lyrics panel is drawn.
    fn follow_lyrics(&mut self, window: &mut Window) {
        let Lyrics::Ready(lines) = &self.lyrics else { return };
        if let Some(until) = self.lyric_hold {
            if std::time::Instant::now() < until {
                return;
            }
            // Back to following: re-centre on the current line.
            self.lyric_hold = None;
            self.lyric_line = None;
        }
        match lyric_move(lines, self.exact_position(), self.lyric_line) {
            None => {}
            Some(None) => {
                self.lyric_target = Some(0.);
                self.lyric_line = Some(None);
            }
            Some(Some(line)) => {
                let handle = &self.lyrics_scroll;
                // Bounds exist only once the list has been laid out; try again next frame if not.
                if let Some(item) = handle.bounds_for_item(line) {
                    let view = handle.bounds();
                    // Item bounds are where the line sits with the list unscrolled.
                    let top_in_content = item.top() - view.top();
                    let centred = top_in_content - (view.size.height - item.size.height) / 2.;
                    let target = -centred.clamp(px(0.), handle.max_offset().y.max(px(0.)));
                    self.lyric_target = Some(f32::from(target));
                    self.lyric_line = Some(Some(line));
                } else {
                    window.request_animation_frame();
                }
            }
        }
        if let Some(target) = self.lyric_target {
            let current = f32::from(self.lyrics_scroll.offset().y);
            let next = if (target - current).abs() < 0.5 { target } else { current + (target - current) * 0.16 };
            self.lyrics_scroll.set_offset(point(px(0.), px(next)));
            if next == target {
                self.lyric_target = None;
            } else {
                window.request_animation_frame();
            }
        }
    }

    /// The Translate button: fetch English for the loaded lyrics, or hide
    /// and show it again once it is there.
    /// `machine` discards English lyrics found by name and machine-translates instead.
    fn toggle_translation(&mut self, machine: bool, cx: &mut Context<Self>) {
        if self.translation == TranslationState::Working {
            return;
        }
        if machine {
            self.lyric_translations.clear();
        }
        if !self.lyric_translations.is_empty() {
            self.show_translation = !self.show_translation;
            self.lyric_line = None;
            cx.notify();
            return;
        }
        let (Lyrics::Ready(lines), Some(language), Some(track)) =
            (&self.lyrics, self.lyric_language, self.current().cloned())
        else {
            return;
        };
        self.translation = TranslationState::Working;
        self.show_translation = true;
        cx.notify();
        let lines = lines.clone();
        let generation = self.generation;
        let task = cx.background_executor().spawn(async move { sources::english(&track, &lines, language, machine) });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            this.update(cx, |this, cx| {
                if this.generation != generation {
                    return;
                }
                match result {
                    Ok(translation) if translation.lines.iter().any(Option::is_some) || translation.cut_short => {
                        this.translation = match (translation.cut_short, translation.from_lyrics) {
                            (true, _) => TranslationState::CutShort,
                            (false, true) => TranslationState::DoneFromLyrics,
                            (false, false) => TranslationState::Done,
                        };
                        this.lyric_translations = translation.lines;
                    }
                    Ok(_) => this.translation = TranslationState::Failed,
                    Err(err) => {
                        log::warn!("translation: {err:#}");
                        this.translation = TranslationState::Failed;
                    }
                }
                // Lines got taller: find the current one again.
                this.lyric_line = None;
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Look for the playing track's lyrics again, though none were found lately.
    fn look_again(&mut self, cx: &mut Context<Self>) {
        if let Some(track) = self.current() {
            sources::forget_missing_lyrics(track);
        }
        self.load_lyrics(cx);
        cx.notify();
    }

    /// Fetch the playing track's lyrics in the background.
    fn load_lyrics(&mut self, cx: &mut Context<Self>) {
        let Some(track) = self.current().cloned() else { return };
        let Some(source) = self.source(&track.source_id).cloned() else {
            self.lyrics = Lyrics::Missing;
            return;
        };
        self.lyrics = Lyrics::Loading;
        let (generation, online) = (self.generation, self.settings.auto_fetch);
        let choice = self.lyrics_choice(&track.key());
        // Lines and their readings are worked out off the UI thread: the first
        // Japanese line loads a dictionary.
        let task = cx.background_executor().spawn(async move {
            let found = sources::lyrics(&source, &track, online, choice)?;
            let origin = found.as_ref().map(|found| (found.origin, found.other));
            let lines = found.map(|found| parse_lyrics(&found.text)).unwrap_or_default();
            let japanese = crate::romanize::looks_japanese(lines.iter().map(|l| l.text.as_str()));
            let readings: Vec<Option<String>> =
                lines.iter().map(|l| crate::romanize::romanize(&l.text, japanese)).collect();
            let ruby: Vec<Option<Vec<crate::romanize::Ruby>>> = lines
                .iter()
                .map(|l| if japanese { crate::romanize::furigana(&l.text) } else { None })
                .collect();
            let texts: Vec<String> = lines.iter().map(|l| l.text.clone()).collect();
            let language = sources::translate::source_language(&texts, japanese);
            anyhow::Ok((lines, readings, ruby, language, origin))
        });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            this.update(cx, |this, cx| {
                // Another track started meanwhile.
                if this.generation != generation {
                    return;
                }
                let failed = result.is_err();
                let (lines, readings, ruby, language, origin) = result.unwrap_or_else(|err| {
                    log::warn!("lyrics: {err:#}");
                    (Vec::new(), Vec::new(), Vec::new(), None, None)
                });
                this.lyric_origin = origin;
                this.lyric_readings = readings;
                this.lyric_ruby = ruby;
                this.lyric_language = language;
                this.lyrics = match lines.is_empty() {
                    _ if failed => Lyrics::Failed,
                    true => Lyrics::Missing,
                    false => Lyrics::Ready(lines),
                };
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Match the colour scheme to the playing track's cover, if that is on,
    /// and take the cover's main colours for the visualiser either way.
    fn update_scheme(&mut self, cx: &mut Context<Self>) {
        let cover = self.current().and_then(|t| t.cover.clone());
        if cover.is_none() || !self.settings.cover_color {
            material::set_source(self.settings.palette, self.settings.color_style, self.settings.theme, None, cx);
            cx.notify();
        }
        let Some(path) = cover else {
            self.scheme_cover = None;
            self.cover_colours.clear();
            self.cover_accent = None;
            return;
        };
        if self.scheme_cover.as_ref() == Some(&path) {
            return;
        }
        self.scheme_cover = Some(path.clone());
        let task = cx.background_executor().spawn({
            let path = path.clone();
            async move { material::colours_from_image(&path) }
        });
        cx.spawn(async move |this, cx| {
            let found = task.await;
            this.update(cx, |this, cx| {
                // Skip if another track's cover took over meanwhile.
                if this.scheme_cover.as_ref() == Some(&path) {
                    let settings = this.settings.clone();
                    this.cover_accent = found.as_ref().map(|(accent, _)| material::Rgb::from_u32(*accent));
                    let (source, colours) = found.unwrap_or((settings.palette, Vec::new()));
                    this.cover_colours = colours;
                    if settings.cover_color {
                        material::set_source(source, settings.color_style, settings.theme, None, cx);
                    }
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    fn refresh_results(&mut self, cx: &mut Context<Self>) {
        let query = self.search.read(cx).value();
        self.results = self.library.search(&query);
    }

    fn add_folder(&mut self, cx: &mut Context<Self>) {
        let paths = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some("Add folder".into()),
        });
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = paths.await else { return };
            let Some(path) = paths.into_iter().next() else { return };
            this.update(cx, |this, cx| {
                let exists = this
                    .sources
                    .iter()
                    .any(|s| matches!(&s.kind, SourceKind::Local { path: p } if *p == path));
                if exists {
                    this.notice = Some(format!("{} is already a source.", path.display()));
                } else {
                    this.add_source(SourceConfig { id: config::new_id(), kind: SourceKind::Local { path }, enabled: true }, cx);
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Save a new source and start syncing it. Returns false if saving failed.
    fn add_source(&mut self, source: SourceConfig, cx: &mut Context<Self>) -> bool {
        self.sources.push(source.clone());
        if let Err(err) = config::save_sources(&self.sources) {
            self.sources.pop();
            self.notice = Some(format!("Could not save the source: {err:#}"));
            return false;
        }
        self.sync(source, cx);
        true
    }

    /// Sign in to the server in the form, then save it as a source.
    fn connect_server(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.form.busy {
            return;
        }
        let kind = self.form.kind;
        let url = self.form.url.read(cx).value().to_string();
        let username = self.form.username.read(cx).value().to_string();
        let password = self.form.password.read(cx).value().to_string();
        let id = config::new_id();
        self.form.busy = true;
        self.form.error = None;
        cx.notify();

        let task = cx.background_executor().spawn({
            let id = id.clone();
            async move {
                let (kind, secret) = sources::connect(kind, &id, &url, &username, &password)?;
                let store = crate::secrets::set(&id, &secret)?;
                anyhow::Ok((kind, store))
            }
        });
        cx.spawn_in(window, async move |this, cx| {
            let result = task.await;
            this.update_in(cx, |this, window, cx| {
                this.form.busy = false;
                match result {
                    Ok((kind, store)) => {
                        let duplicate = this.sources.iter().any(|s| s.kind == kind);
                        if duplicate {
                            let _ = crate::secrets::delete(&id);
                            this.form.error = Some("This server and user is already a source.".into());
                        } else if this.add_source(SourceConfig { id: id.clone(), kind, enabled: true }, cx) {
                            if store == crate::secrets::Store::File {
                                this.notice = Some(
                                    "No system keychain was available, so the sign-in token is kept in a \
                                     private file in sympHH's config folder."
                                        .into(),
                                );
                            }
                            this.form.open = false;
                            for input in [&this.form.url, &this.form.username, &this.form.password] {
                                input.update(cx, |input, cx| input.set_value("", window, cx));
                            }
                        } else {
                            let _ = crate::secrets::delete(&id);
                        }
                    }
                    Err(err) => this.form.error = Some(format!("{err:#}")),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn remove_source(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(index) = self.sources.iter().position(|s| s.id == id) else { return };
        let removed = self.sources.remove(index);
        if let Err(err) = config::save_sources(&self.sources) {
            self.sources.insert(index, removed);
            self.notice = Some(format!("Could not remove the source: {err:#}"));
            cx.notify();
            return;
        }
        if let Err(err) = crate::secrets::delete(id) {
            log::warn!("deleting the secret for {id}: {err:#}");
        }
        self.status.remove(id);
        self.synced.remove(id);
        self.server_playlists.remove(id);
        self.confirm_remove = None;
        self.drop_hidden_songs(window, cx);
        self.rebuild(cx);
    }

    // ---- Playback ------------------------------------------------------

    fn current(&self) -> Option<&Track> {
        self.queue.get(self.position)
    }

    fn is_current(&self, track: &Track) -> bool {
        self.current().is_some_and(|c| c.source_id == track.source_id && c.locator == track.locator)
    }

    fn apply_volume(&self, slider: f32) {
        if let Some(player) = &self.player {
            // Squared so the slider feels even to the ear.
            player.set_volume(slider * slider);
        }
    }

    fn stop(&mut self) {
        self.generation += 1;
        if let Some(player) = &self.player {
            player.stop();
        }
        self.playing = false;
        self.loading = false;
        self.elapsed = 0;
        self.next_up = None;
        self.gapless_queued = false;
        self.blend_next = None;
    }

    /// Replace the queue with these library tracks and play the one at `start`.
    fn play(&mut self, tracks: Vec<usize>, start: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.queue = tracks
            .into_iter()
            .map(|i| {
                let mut track = self.library.tracks[i].clone();
                track.cover = self.library.cover_of(i).cloned();
                track
            })
            .collect();
        self.position = start.min(self.queue.len().saturating_sub(1));
        self.queue_rev += 1;
        self.start_current(window, cx);
    }

    /// Forget everything that belonged to the previous track. Leaves the sound alone.
    fn begin_track(&mut self, cx: &mut Context<Self>) {
        self.generation += 1;
        self.loading = false;
        self.elapsed = 0;
        self.gapless_queued = false;
        self.scrub = None;
        self.lyrics = Lyrics::Unloaded;
        self.lyric_readings.clear();
        self.lyric_ruby.clear();
        self.lyric_translations.clear();
        self.lyric_language = None;
        self.translation = TranslationState::None;
        self.lyric_line = None;
        self.lyric_target = None;
        self.lyric_hold = None;
        self.lyrics_scroll.set_offset(point(px(0.), px(0.)));
        self.update_scheme(cx);
        cx.notify();
    }

    /// Volume-levelling gain for a track under the current setting, in decibels.
    fn gain_of(&self, track: &Track) -> f32 {
        let gain = match self.settings.playback.levelling {
            Levelling::Off => None,
            Levelling::Track => track.gain_track.or(track.gain_album),
            Levelling::Album => track.gain_album.or(track.gain_track),
        };
        gain.unwrap_or(0.).clamp(-18., 12.)
    }

    /// Song-cache files that must not be removed: the one playing and the one lined up.
    fn songs_in_use(&self) -> Vec<PathBuf> {
        let lined_up = self.preloaded.iter().filter_map(|(_, song)| match song {
            sources::Song::File(file) => Some(file),
            sources::Song::Memory(_) => None,
        });
        self.playing_file.iter().chain(lined_up).cloned().collect()
    }

    /// The song cache's size limit, or `None` when songs are kept in memory.
    fn song_cache_limit(&self) -> Option<u32> {
        self.settings.song_cache.then_some(self.settings.song_cache_mb)
    }

    /// Decode fetched audio, and note what the playing track now holds on to.
    fn open_song(&mut self, song: sources::Song) -> anyhow::Result<Audio> {
        match song {
            sources::Song::File(file) => {
                let audio = Audio::from_file(&file);
                if audio.is_err() {
                    // Not audio (an error page, a cut-off download): don't keep it.
                    let _ = std::fs::remove_file(&file);
                }
                self.playing_file = Some(file);
                self.playing_bytes = 0;
                audio
            }
            sources::Song::Memory(bytes) => {
                self.playing_file = None;
                self.playing_bytes = bytes.len();
                Audio::from_bytes(bytes)
            }
        }
    }

    /// Whether a queued track can start instantly: a local file, or a remote
    /// track whose audio has already been downloaded.
    fn is_ready(&self, position: usize) -> bool {
        match self.queue.get(position) {
            Some(track) => match &track.locator {
                Locator::File(_) => true,
                _ => self.preloaded.as_ref().is_some_and(|(key, _)| *key == track.key()),
            },
            None => false,
        }
    }

    /// Decode a queued track that `is_ready`.
    fn ready_audio(&mut self, position: usize) -> Option<anyhow::Result<Audio>> {
        let track = self.queue.get(position)?;
        match &track.locator {
            Locator::File(path) => Some(Audio::from_file(path)),
            _ => {
                let key = track.key();
                let (have, song) = self.preloaded.take()?;
                if have == key {
                    Some(self.open_song(song))
                } else {
                    self.preloaded = Some((have, song));
                    None
                }
            }
        }
    }

    /// Start the current queue position. Cuts straight in, unless a crossfade
    /// was asked for (an automatic transition, or "crossfade when skipping").
    fn start_current(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        let wanted = self.blend_next.take().or_else(|| {
            let playback = &self.settings.playback;
            (playback.crossfade_on_skip && self.playing).then_some(playback.crossfade)
        });
        // A crossfade needs the new audio at once; otherwise the old track is cut.
        let blend = wanted.filter(|secs| *secs > 0. && self.is_ready(self.position)).unwrap_or(0.);
        if blend == 0. {
            if let Some(player) = &self.player {
                player.stop();
            }
            self.playing = false;
        }
        self.next_up = None;
        self.begin_track(cx);
        // Only the first Play after a launch resumes mid-track; picking any
        // track starts it from the beginning.
        let resume = self.resume_at.take();
        self.pending_seek = if std::mem::take(&mut self.resuming) { resume } else { None };
        // Show the new track right away, even while it is still loading.
        self.publish_media();
        let Some(track) = self.current().cloned() else { return };
        if self.player.is_none() {
            self.notice = Some("No audio output device was found, so nothing can play.".into());
            return;
        }

        if let Some(audio) = self.ready_audio(self.position) {
            self.launch(audio, blend, cx);
            return;
        }
        let Some(source) = self.source(&track.source_id).cloned() else {
            self.notice = Some("This track's source was removed.".into());
            return;
        };
        self.loading = true;
        let generation = self.generation;
        let (limit, keep) = (self.song_cache_limit(), self.songs_in_use());
        let task =
            cx.background_executor().spawn(async move { sources::song(&source, &track.locator, limit, &keep) });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            this.update(cx, |this, cx| {
                // Something else was started while this downloaded.
                if this.generation != generation {
                    return;
                }
                this.loading = false;
                let audio = result.and_then(|song| this.open_song(song));
                this.launch(audio, 0., cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Hand decoded audio to the player and settle the bookkeeping around it.
    fn launch(&mut self, audio: anyhow::Result<Audio>, blend: f32, cx: &mut Context<Self>) {
        let gain = self.current().map(|t| self.gain_of(t)).unwrap_or(0.);
        match (audio, &self.player) {
            (Ok(audio), Some(player)) => {
                player.play(audio, gain, blend);
                self.playing = true;
                if let Some(at) = self.pending_seek.take() {
                    if player.seek(Duration::from_secs(at as u64)).is_ok() {
                        self.elapsed = at;
                    }
                }
            }
            (Err(err), _) => {
                self.playing = false;
                self.notice = Some(format!("{err:#}"));
            }
            (Ok(_), None) => {}
        }
        self.plan_next(cx);
        self.publish_media();
    }

    /// Which queue position follows the current one. `auto` is for a track
    /// ending on its own; a skip by hand ignores repeat-one and the stop options.
    fn pick_next(&mut self, auto: bool) -> Option<usize> {
        let len = self.queue.len();
        if len == 0 {
            return None;
        }
        if auto {
            if self.stop_after || self.sleep_after_track {
                return None;
            }
            if self.settings.playback.repeat == Repeat::One {
                return Some(self.position);
            }
        }
        if self.shuffle && len > 1 {
            let pick = self.random(len - 1);
            return Some(if pick >= self.position { pick + 1 } else { pick });
        }
        if self.position + 1 < len {
            return Some(self.position + 1);
        }
        (self.settings.playback.repeat == Repeat::All || !auto).then_some(0)
    }

    /// Decide what plays after the current track and get it ready. Called
    /// when a track starts and whenever something that affects the answer changes.
    fn plan_next(&mut self, cx: &mut Context<Self>) {
        // Once the next track is lined up in the player, the plan is fixed.
        if self.gapless_queued {
            return;
        }
        self.next_up = self.pick_next(true);
        let Some(track) = self.next_up.and_then(|n| self.queue.get(n)).cloned() else { return };
        if matches!(track.locator, Locator::File(_)) {
            return;
        }
        let key = track.key();
        let have = self.preloaded.as_ref().is_some_and(|(k, _)| *k == key);
        if have || self.preloading.as_ref() == Some(&key) {
            return;
        }
        let Some(source) = self.source(&track.source_id).cloned() else { return };
        let (limit, keep) = (self.song_cache_limit(), self.songs_in_use());
        // Held in memory, the next track waits beside the playing one. When
        // the two would not fit the budget, it is fetched when its turn comes.
        if limit.is_none() {
            let expected = track.bitrate.unwrap_or(0) as usize * 125 * track.secs as usize;
            if self.playing_bytes + expected > sources::SONG_MEMORY_BUDGET {
                return;
            }
        }
        self.preloading = Some(key.clone());
        let task =
            cx.background_executor().spawn(async move { sources::song(&source, &track.locator, limit, &keep) });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            this.update(cx, |this, _| {
                if this.preloading.as_ref() == Some(&key) {
                    this.preloading = None;
                    match result {
                        // The size was a guess from the bitrate; check the real one.
                        Ok(sources::Song::Memory(bytes))
                            if this.playing_bytes + bytes.len() > sources::SONG_MEMORY_BUDGET => {}
                        Ok(song) => this.preloaded = Some((key, song)),
                        Err(err) => log::warn!("preloading the next track: {err:#}"),
                    }
                }
            })
            .ok();
        })
        .detach();
    }

    /// Housekeeping run ten times a second: the sleep timer, and moving from
    /// one track to the next (gapless, crossfade, or a plain start).
    fn transitions(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(player) = &self.player else { return };
        player.poll();
        if self.sleep_at.is_some_and(|at| std::time::Instant::now() >= at) {
            self.sleep_at = None;
            if self.playing {
                self.toggle_play(window, cx);
            }
            cx.notify();
            return;
        }
        if !self.playing || self.loading {
            return;
        }
        let Some(player) = &self.player else { return };

        // A gapless join happened: the lined-up track is now the one playing.
        if self.gapless_queued && player.loaded() <= 1 {
            self.gapless_queued = false;
            if let Some(next) = self.next_up.take() {
                self.position = next;
                self.begin_track(cx);
                self.playing = true;
                self.plan_next(cx);
                self.publish_media();
                // Its source may have been switched off once it was lined up.
                self.drop_hidden_songs(window, cx);
            }
            return;
        }
        if player.finished() {
            self.next(true, window, cx);
            return;
        }

        let secs = self.current().map(|t| t.secs).unwrap_or(0) as f32;
        let Some(next) = self.next_up.filter(|_| secs > 0.) else { return };
        let playback = &self.settings.playback;
        // Time left on the clock, which runs faster or slower with the speed.
        let left = (secs - player.position().as_secs_f32()) / playback.speed.max(0.25);
        let crossfade = playback.crossfade;
        if crossfade > 0. {
            // Not on tracks too short to carry two fades.
            if left <= crossfade && secs > crossfade * 2.5 && self.is_ready(next) {
                self.position = next;
                self.blend_next = Some(crossfade);
                self.start_current(window, cx);
            }
        } else if playback.gapless && !self.gapless_queued && left <= 4. && self.is_ready(next) {
            let gain = self.queue.get(next).map(|t| self.gain_of(t)).unwrap_or(0.);
            match self.ready_audio(next) {
                Some(Ok(audio)) => {
                    if let Some(player) = &self.player {
                        player.queue(audio, gain);
                        self.gapless_queued = true;
                    }
                }
                Some(Err(err)) => log::warn!("lining up the next track: {err:#}"),
                None => {}
            }
        }
    }

    /// Bring back the queue and position from the last run, paused.
    fn restore_session(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let session = config::load_session();
        // Tracks from sources that were removed or switched off since can't be played.
        let current = session.queue.get(session.position).map(|t| (t.source_id.clone(), t.locator.clone()));
        self.queue = session.queue.into_iter().filter(|t| self.is_enabled(&t.source_id)).collect();
        for track in &mut self.queue {
            track.cover = track.cover.take().filter(|path| path.exists());
        }
        let found = current
            .and_then(|(source, locator)| self.queue.iter().position(|t| t.source_id == source && t.locator == locator));
        self.position = found.unwrap_or(0);
        let same_track = found.is_some() && session.elapsed > 0;
        self.elapsed = if same_track { session.elapsed } else { 0 };
        self.resume_at = same_track.then_some(session.elapsed);
        self.shuffle = session.shuffle;
        if let Some(volume) = session.volume {
            self.set_volume(volume, window, cx);
        }
        self.saved = self.session_mark(cx);
        self.update_scheme(cx);
        self.publish_media();
    }

    /// A cheap fingerprint of everything the session file records.
    fn session_mark(&self, cx: &App) -> (u64, usize, u32, bool, bool, u32) {
        let volume = (single(self.volume.read(cx).value()) * 100.).round() as u32;
        // Position within the track is saved every five seconds.
        (self.queue_rev, self.position, self.elapsed / 5, self.shuffle, self.settings.playback.repeat != Repeat::Off, volume)
    }

    /// Write the session file if anything in it changed.
    fn save_session_if_changed(&mut self, cx: &App) {
        let mark = self.session_mark(cx);
        if mark == self.saved {
            return;
        }
        self.saved = mark;
        let session = config::Session {
            queue: self.queue.clone(),
            position: self.position,
            elapsed: self.elapsed,
            shuffle: self.shuffle,
            repeat: self.settings.playback.repeat != Repeat::Off,
            volume: Some(single(self.volume.read(cx).value())),
        };
        if let Err(err) = config::save_session(&session) {
            log::warn!("saving the session: {err:#}");
        }
    }

    /// Tell the system which track is current and whether it is playing.
    fn publish_media(&mut self) {
        let position = match (&self.player, self.playing) {
            (Some(player), true) => player.position(),
            _ => Duration::from_secs(self.elapsed as u64),
        };
        let state = if self.queue.get(self.position).is_none() { None } else { Some(self.playing) };
        let Some(media) = &mut self.media else { return };
        if let Some(t) = self.queue.get(self.position) {
            media.set_track(&t.title, &t.artist, &t.album, t.secs, t.cover.as_deref());
        }
        media.set_state(state, position);
        self.media_second = position.as_secs() as u32;
    }

    /// Carry out commands from media keys, the desktop shell or `playerctl`.
    fn handle_media_commands(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(media) = &self.media else { return };
        for event in media.poll() {
            use media::{Event, SeekDirection};
            match event {
                Event::Play if !self.playing => self.toggle_play(window, cx),
                Event::Pause if self.playing => self.toggle_play(window, cx),
                Event::Toggle => self.toggle_play(window, cx),
                Event::Next => self.next(false, window, cx),
                Event::Previous => self.previous(window, cx),
                Event::Stop => {
                    self.stop();
                    self.publish_media();
                    cx.notify();
                }
                Event::Seek(SeekDirection::Forward) => self.seek_by(5., cx),
                Event::Seek(SeekDirection::Backward) => self.seek_by(-5., cx),
                Event::SeekBy(SeekDirection::Forward, by) => self.seek_by(by.as_secs_f32(), cx),
                Event::SeekBy(SeekDirection::Backward, by) => self.seek_by(-by.as_secs_f32(), cx),
                Event::SetPosition(position) => {
                    let now = self.player.as_ref().map(|p| p.position().as_secs_f32()).unwrap_or(0.);
                    self.seek_by(position.0.as_secs_f32() - now, cx);
                }
                Event::SetVolume(volume) => {
                    self.muted = None;
                    self.set_volume(volume as f32, window, cx);
                }
                _ => {}
            }
        }
    }

    fn toggle_play(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.loading || self.current().is_none() {
            return;
        }
        let Some(player) = &self.player else { return };
        let fade = self.settings.playback.fade_on_pause;
        if self.playing {
            self.playing = false;
            if fade {
                // Dip the level, then pause once it is down.
                player.fade_to(0., 0.15);
                cx.spawn(async move |this, cx| {
                    cx.background_executor().timer(Duration::from_millis(170)).await;
                    this.update(cx, |this, _| {
                        if let (Some(player), false) = (&this.player, this.playing) {
                            player.pause();
                        }
                    })
                    .ok();
                })
                .detach();
            } else {
                player.pause();
            }
        } else if player.finished() {
            // Nothing loaded: fresh from a launch (resume where it was), or
            // stopped at the end of the queue (start over).
            self.resuming = true;
            self.start_current(window, cx);
        } else {
            player.resume();
            player.fade_to(1., if fade { 0.15 } else { 0.01 });
            self.playing = true;
        }
        self.publish_media();
        cx.notify();
    }

    fn random(&mut self, below: usize) -> usize {
        // xorshift64
        self.rng ^= self.rng << 13;
        self.rng ^= self.rng >> 7;
        self.rng ^= self.rng << 17;
        (self.rng % below.max(1) as u64) as usize
    }

    /// Go to the next track. `auto` is true when the current one just ended.
    fn next(&mut self, auto: bool, window: &mut Window, cx: &mut Context<Self>) {
        // An automatic move uses the plan made when the track started.
        let target = if auto { self.next_up.take().or_else(|| self.pick_next(true)) } else { self.pick_next(false) };
        let Some(target) = target else {
            if !self.queue.is_empty() {
                // End of the queue, or asked to stop here: stay on this track.
                self.stop();
                self.stop_after = false;
                self.sleep_after_track = false;
                self.publish_media();
                cx.notify();
            }
            return;
        };
        self.position = target;
        self.start_current(window, cx);
    }

    /// Keep the Playback sliders in step with the settings and the sound.
    fn watch_playback_sliders(&mut self, cx: &mut Context<Self>) {
        // A slider reports while it is dragged (apply at once) and on release (also save).
        fn value(event: &SliderEvent) -> (f32, bool) {
            match event {
                SliderEvent::Change(v) => (single(*v), false),
                SliderEvent::Release(v) => (single(*v), true),
            }
        }
        let mut watching = Vec::new();
        for (band, slider) in self.eq_sliders.iter().enumerate() {
            watching.push(cx.subscribe(slider, move |this, _, event: &SliderEvent, cx| {
                let (gain, released) = value(event);
                this.settings.playback.effects.eq[band] = gain;
                this.playback_changed(released, cx);
            }));
        }
        watching.push(cx.subscribe(&self.preamp_slider, |this, _, event: &SliderEvent, cx| {
            let (gain, released) = value(event);
            this.settings.playback.effects.preamp = gain;
            this.playback_changed(released, cx);
        }));
        watching.push(cx.subscribe(&self.balance_slider, |this, _, event: &SliderEvent, cx| {
            let (balance, released) = value(event);
            // Snap to the middle when close, so centre is easy to find.
            this.settings.playback.effects.balance = if balance.abs() < 0.04 { 0. } else { balance };
            this.playback_changed(released, cx);
        }));
        watching.push(cx.subscribe(&self.song_cache_slider, |this, _, event: &SliderEvent, cx| {
            let (position, released) = value(event);
            this.settings.song_cache_mb = cache_size_at(position);
            if released {
                this.save_settings();
                // A smaller limit takes effect at once.
                let (limit, keep) = (this.settings.song_cache_mb, this.songs_in_use());
                cx.background_executor().spawn(async move { sources::shrink_song_cache(limit, &keep) }).detach();
            }
            cx.notify();
        }));
        watching.push(cx.subscribe(&self.crossfade_slider, |this, _, event: &SliderEvent, cx| {
            let (seconds, released) = value(event);
            this.settings.playback.crossfade = seconds;
            this.playback_changed(released, cx);
        }));
        watching.push(cx.subscribe(&self.speed_slider, |this, _, event: &SliderEvent, cx| {
            let (speed, released) = value(event);
            this.settings.playback.speed = speed;
            this.playback_changed(released, cx);
        }));
        self._subscriptions.extend(watching);
    }

    /// Apply the Playback settings to the sound; `save` also writes them to disk.
    fn playback_changed(&mut self, save: bool, cx: &mut Context<Self>) {
        if let Some(player) = &self.player {
            player.set_effects(&self.settings.playback.effects);
            player.set_speed(self.settings.playback.speed);
        }
        if save {
            self.save_settings();
        }
        cx.notify();
    }

    /// Set every equaliser band at once (a preset, or a reset).
    fn set_eq(&mut self, gains: [f32; 10], window: &mut Window, cx: &mut Context<Self>) {
        self.settings.playback.effects.eq = gains;
        for (slider, gain) in self.eq_sliders.iter().zip(gains) {
            slider.update(cx, |slider, cx| slider.set_value(gain, window, cx));
        }
        self.playback_changed(true, cx);
    }

    /// The sleep timer: off, a number of minutes, or the end of this track.
    fn set_sleep(&mut self, choice: usize, cx: &mut Context<Self>) {
        const MINUTES: [u64; 4] = [0, 15, 30, 60];
        self.sleep_choice = choice;
        self.sleep_after_track = choice == 4;
        self.sleep_at = MINUTES
            .get(choice)
            .filter(|minutes| **minutes > 0)
            .map(|minutes| std::time::Instant::now() + Duration::from_secs(minutes * 60));
        self.plan_next(cx);
        cx.notify();
    }

    /// The Playback tab of Settings.
    fn playback_tab(&self, p: Palette, cx: &mut Context<Self>) -> AnyElement {
        let playback = &self.settings.playback;
        let effects = &playback.effects;
        let card = |title: &'static str| {
            v_flex()
                .p_5()
                .gap_5()
                .rounded(px(16.))
                .bg(p.surface_container_low)
                .child(div().font_family(DISPLAY_FONT).text_lg().font_weight(FontWeight::MEDIUM).child(title))
        };
        let signed = |db: f32| if db > 0.05 { format!("+{db:.1} dB") } else { format!("{db:.1} dB") };
        let toggle = |id: &'static str, on: bool, set: fn(&mut Self, bool), cx: &mut Context<Self>| {
            Switch::new(id).checked(on).on_click(cx.listener(move |this, on: &bool, _, cx| {
                set(this, *on);
                this.playback_changed(true, cx);
                this.plan_next(cx);
            }))
        };

        // ---- Equaliser
        let preset = EQ_PRESETS.iter().position(|(_, gains)| *gains == effects.eq);
        let presets = h_flex().gap_2().flex_wrap().children(EQ_PRESETS.iter().enumerate().map(|(n, (name, gains))| {
            let gains = *gains;
            filter_chip(("eq-preset", n), name.to_string(), preset == Some(n), p)
                .on_click(cx.listener(move |this, _, window, cx| this.set_eq(gains, window, cx)))
        }));
        let bands = h_flex().gap_2().justify_between().children(EQ_BANDS.iter().enumerate().map(|(n, hz)| {
            let label = if *hz >= 1000. { format!("{}k", hz / 1000.) } else { format!("{hz}") };
            v_flex()
                .flex_1()
                .items_center()
                .gap_2()
                .child(div().text_xs().text_color(p.on_surface_variant).child(format!("{:+.0}", effects.eq[n])))
                .child(
                    div().h(px(160.)).child(
                        Slider::new(&self.eq_sliders[n])
                            .vertical()
                            .accessibility_label(format!("{label} hertz"))
                            .disabled(!effects.eq_on),
                    ),
                )
                .child(div().text_xs().child(label))
        }));
        let equaliser = card("Equaliser")
            .child(setting_row(
                "Equaliser",
                "Shape the sound across ten bands. The pre-amp below works whether this is on or off.",
                toggle("eq-on", effects.eq_on, |this, on| this.settings.playback.effects.eq_on = on, cx),
                p,
            ))
            .child(presets)
            .child(bands)
            .child(setting_row(
                "Pre-amp",
                "Overall level before the equaliser. Lower it if boosted bands distort.",
                h_flex()
                    .gap_3()
                    .items_center()
                    .child(div().w(px(72.)).text_sm().text_right().child(signed(effects.preamp)))
                    .child(div().w(px(220.)).child(Slider::new(&self.preamp_slider).accessibility_label("Pre-amp"))),
                p,
            ));

        // ---- Sound
        let sound = card("Sound")
            .child(setting_row(
                "Volume levelling",
                "Evens out loudness using ReplayGain data. Track makes every song equally loud; \
                 Album keeps an album's own quiet and loud songs. Songs without the data are left alone.",
                segmented(
                    "levelling",
                    &["Off", "Track", "Album"],
                    match playback.levelling {
                        Levelling::Off => 0,
                        Levelling::Track => 1,
                        Levelling::Album => 2,
                    },
                    cx.listener(|this, picked: &Vec<usize>, _, cx| {
                        this.settings.playback.levelling = match picked.first() {
                            Some(1) => Levelling::Track,
                            Some(2) => Levelling::Album,
                            _ => Levelling::Off,
                        };
                        this.playback_changed(true, cx);
                    }),
                ),
                p,
            ))
            .child(setting_row(
                "Speed",
                "Slower or faster playback. Pitch moves with it.",
                h_flex()
                    .gap_3()
                    .items_center()
                    .child(div().w(px(56.)).text_sm().text_right().child(format!("{:.2}×", playback.speed)))
                    .child(div().w(px(220.)).child(Slider::new(&self.speed_slider).accessibility_label("Speed")))
                    .child(
                        Button::new("speed-reset")
                            .ghost()
                            .rounded(ButtonRounded::Size(px(20.)))
                            .label("Reset")
                            .disabled((playback.speed - 1.).abs() < 0.001)
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.settings.playback.speed = 1.;
                                this.speed_slider.update(cx, |slider, cx| slider.set_value(1., window, cx));
                                this.playback_changed(true, cx);
                            })),
                    ),
                p,
            ))
            .child(setting_row(
                "Balance",
                "Shift the sound towards the left or right speaker.",
                h_flex()
                    .gap_3()
                    .items_center()
                    .child(div().w(px(72.)).text_sm().text_right().child(match effects.balance {
                        b if b < -0.01 => format!("Left {:.0}%", -b * 100.),
                        b if b > 0.01 => format!("Right {:.0}%", b * 100.),
                        _ => "Centre".to_string(),
                    }))
                    .child(div().w(px(220.)).child(Slider::new(&self.balance_slider).accessibility_label("Balance"))),
                p,
            ))
            .child(setting_row(
                "Mono",
                "Play both channels as one, for a single speaker or one earbud.",
                toggle("mono", effects.mono, |this, on| this.settings.playback.effects.mono = on, cx),
                p,
            ));

        // ---- Between tracks
        let transitions = card("Between tracks")
            .child(setting_row(
                "Crossfade",
                "The end of one track overlaps the start of the next. Zero turns it off.",
                h_flex()
                    .gap_3()
                    .items_center()
                    .child(div().w(px(56.)).text_sm().text_right().child(if playback.crossfade > 0. {
                        format!("{:.1} s", playback.crossfade)
                    } else {
                        "Off".to_string()
                    }))
                    .child(div().w(px(220.)).child(Slider::new(&self.crossfade_slider).accessibility_label("Crossfade"))),
                p,
            ))
            .child(setting_row(
                "Crossfade when skipping",
                "Also blend when you skip or pick another track by hand.",
                toggle("crossfade-skip", playback.crossfade_on_skip, |this, on| this.settings.playback.crossfade_on_skip = on, cx),
                p,
            ))
            .child(setting_row(
                "Gapless playback",
                "With crossfade off, tracks follow each other with no silence between them.",
                toggle("gapless", playback.gapless, |this, on| this.settings.playback.gapless = on, cx),
                p,
            ))
            .child(setting_row(
                "Fade on pause",
                "Fade out and in briefly when pausing and resuming, instead of cutting.",
                toggle("fade-pause", playback.fade_on_pause, |this, on| this.settings.playback.fade_on_pause = on, cx),
                p,
            ));

        // ---- Queue and timer
        let left = self.sleep_at.map(|at| at.saturating_duration_since(std::time::Instant::now()).as_secs());
        let queue = card("Queue and timer")
            .child(setting_row(
                "Repeat",
                "All starts the queue again at its end. One plays the same track over and over.",
                segmented(
                    "repeat-mode",
                    &["Off", "All", "One"],
                    match playback.repeat {
                        Repeat::Off => 0,
                        Repeat::All => 1,
                        Repeat::One => 2,
                    },
                    cx.listener(|this, picked: &Vec<usize>, _, cx| {
                        this.settings.playback.repeat = match picked.first() {
                            Some(1) => Repeat::All,
                            Some(2) => Repeat::One,
                            _ => Repeat::Off,
                        };
                        this.playback_changed(true, cx);
                        this.plan_next(cx);
                    }),
                ),
                p,
            ))
            .child(setting_row(
                "Stop after this track",
                "Finish the current track, then stop. Switches itself off afterwards.",
                Switch::new("stop-after").checked(self.stop_after).on_click(cx.listener(|this, on: &bool, _, cx| {
                    this.stop_after = *on;
                    this.plan_next(cx);
                    cx.notify();
                })),
                p,
            ))
            .child(setting_row(
                "Sleep timer",
                "Pause after a while, or when this track ends.",
                v_flex()
                    .items_end()
                    .gap_1()
                    .child(segmented(
                        "sleep-timer",
                        &["Off", "15 min", "30 min", "60 min", "End of track"],
                        self.sleep_choice,
                        cx.listener(|this, picked: &Vec<usize>, _, cx| {
                            this.set_sleep(picked.first().copied().unwrap_or(0), cx)
                        }),
                    ))
                    .children(left.map(|secs| {
                        div()
                            .text_xs()
                            .text_color(p.on_surface_variant)
                            .child(format!("Pauses in {}", format_time(secs as u32)))
                    })),
                p,
            ))
            .child(setting_row(
                "Arrow keys jump",
                "How far Left and Right move within a track.",
                segmented(
                    "seek-step",
                    &["5 s", "10 s", "30 s"],
                    match playback.seek_step {
                        10 => 1,
                        30 => 2,
                        _ => 0,
                    },
                    cx.listener(|this, picked: &Vec<usize>, _, cx| {
                        this.settings.playback.seek_step = match picked.first() {
                            Some(1) => 10,
                            Some(2) => 30,
                            _ => 5,
                        };
                        this.playback_changed(true, cx);
                    }),
                ),
                p,
            ));

        v_flex().gap_8().child(equaliser).child(sound).child(transitions).child(queue).into_any_element()
    }

    /// Off, then all, then one.
    fn cycle_repeat(&mut self, cx: &mut Context<Self>) {
        self.settings.playback.repeat = match self.settings.playback.repeat {
            Repeat::Off => Repeat::All,
            Repeat::All => Repeat::One,
            Repeat::One => Repeat::Off,
        };
        self.save_settings();
        self.plan_next(cx);
        cx.notify();
    }

    fn toggle_shuffle(&mut self, cx: &mut Context<Self>) {
        self.shuffle = !self.shuffle;
        self.plan_next(cx);
        cx.notify();
    }

    fn previous(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.queue.is_empty() {
            return;
        }
        // Like most players: restart the track first, go back on a second press.
        if self.elapsed <= 3 {
            self.position = if self.position == 0 { self.queue.len() - 1 } else { self.position - 1 };
        }
        self.start_current(window, cx);
    }

    /// Add library tracks to the queue: right after the playing track, or at
    /// the end. With nothing queued, they start playing.
    fn enqueue(&mut self, tracks: Vec<usize>, next: bool, window: &mut Window, cx: &mut Context<Self>) {
        if tracks.is_empty() {
            return;
        }
        if self.queue.is_empty() {
            self.play(tracks, 0, window, cx);
            return;
        }
        let added: Vec<Track> = tracks
            .into_iter()
            .map(|i| {
                let mut track = self.library.tracks[i].clone();
                track.cover = self.library.cover_of(i).cloned();
                track
            })
            .collect();
        let at = if next { self.position + 1 } else { self.queue.len() };
        self.queue.splice(at..at, added);
        self.queue_rev += 1;
        self.plan_next(cx);
        cx.notify();
    }

    /// Mix a set of tracks once and play them in that order. The shuffle mode
    /// is left off: it would pick another track each time, whatever the queue
    /// shows as next.
    fn shuffle_all(&mut self, tracks: Vec<usize>, window: &mut Window, cx: &mut Context<Self>) {
        if tracks.is_empty() {
            return;
        }
        self.shuffle = false;
        let tracks = mixed(tracks, |below| self.random(below));
        self.play(tracks, 0, window, cx);
    }

    /// Queue every track of a set that isn't in the queue yet, keeping what
    /// is playing: right after the current track, or at the end.
    fn enqueue_rest(&mut self, tracks: Vec<usize>, next: bool, window: &mut Window, cx: &mut Context<Self>) {
        let queued: std::collections::HashSet<TrackKey> = self.queue.iter().map(Track::key).collect();
        let rest = tracks.into_iter().filter(|&i| !queued.contains(&self.library.tracks[i].key())).collect();
        self.enqueue(rest, next, window, cx);
    }

    /// Jump forwards or backwards in the playing track.
    fn seek_by(&mut self, delta: f32, cx: &mut Context<Self>) {
        let secs = self.current().map(|t| t.secs).unwrap_or(0);
        let Some(player) = &self.player else { return };
        if secs == 0 || self.loading || player.finished() {
            return;
        }
        let target = (player.position().as_secs_f32() + delta).clamp(0., secs as f32 - 1.);
        match player.seek(Duration::from_secs_f32(target.max(0.))) {
            Ok(()) => self.elapsed = target as u32,
            Err(err) => self.notice = Some(format!("{err:#}")),
        }
        self.publish_media();
        cx.notify();
    }

    fn set_volume(&mut self, volume: f32, window: &mut Window, cx: &mut Context<Self>) {
        let volume = volume.clamp(0., 1.);
        self.volume.update(cx, |slider, cx| slider.set_value(volume, window, cx));
        self.apply_volume(volume);
        if let Some(media) = &mut self.media {
            media.set_volume(volume);
        }
        cx.notify();
    }

    fn change_volume(&mut self, delta: f32, window: &mut Window, cx: &mut Context<Self>) {
        self.muted = None;
        let now = single(self.volume.read(cx).value());
        self.set_volume(now + delta, window, cx);
    }

    /// Step to the next speed preset, wrapping round to the slowest.
    fn step_speed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        const PRESETS: [f32; 5] = [0.75, 1., 1.25, 1.5, 2.];
        let now = self.settings.playback.speed;
        let next = PRESETS.into_iter().find(|preset| *preset > now + 0.001).unwrap_or(PRESETS[0]);
        self.settings.playback.speed = next;
        self.speed_slider.update(cx, |slider, cx| slider.set_value(next, window, cx));
        self.playback_changed(true, cx);
    }

    fn toggle_mute(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self.muted.take() {
            Some(before) => self.set_volume(before, window, cx),
            None => {
                self.muted = Some(single(self.volume.read(cx).value()));
                self.set_volume(0., window, cx);
            }
        }
    }

    fn toggle_now_playing(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let target = if self.view == View::Player { self.before_player.clone() } else { View::Player };
        if target == View::Player {
            self.before_player = self.view.clone();
        }
        self.go(target, window, cx);
    }

    /// Open the visualiser over the whole window, and go fullscreen.
    fn open_visualizer(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.current().is_none() {
            self.notice = Some("Play something to see the visualiser.".into());
            cx.notify();
            return;
        }
        self.visualizer_open = true;
        self.visual_lyric_at = None;
        self.visual_ring_at = across(self.settings.visual_layout.ring);
        self.mode_animates = false;
        // What it covers isn't drawn, so the keyboard can't stay with it.
        self.focus.focus(window, cx);
        self.show_visual_controls(cx);
        if !window.is_fullscreen() {
            window.toggle_fullscreen();
        }
        cx.notify();
    }

    /// How long the visualiser's controls stay up without the pointer on them.
    const VISUAL_CONTROLS: Duration = Duration::from_secs(3);

    /// Show the visualiser's controls, and hide them again after a while.
    fn show_visual_controls(&mut self, cx: &mut Context<Self>) {
        let now = std::time::Instant::now();
        // Already freshly shown: nothing to do (pointer moves arrive in bursts).
        if self.visual_controls_until > now + Self::VISUAL_CONTROLS - Duration::from_millis(300) {
            return;
        }
        self.visual_controls_until = now + Self::VISUAL_CONTROLS;
        cx.notify();
        // Redraw once the time is up, in case nothing else is animating.
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Self::VISUAL_CONTROLS + Duration::from_millis(50)).await;
            this.update(cx, |_, cx| cx.notify()).ok();
        })
        .detach();
    }

    /// Close the visualiser. Fullscreen is left as the user has it.
    fn close_visualizer(&mut self, cx: &mut Context<Self>) {
        self.visualizer_open = false;
        self.visual_options = false;
        self.visual_styles = false;
        self.visual_locked = false;
        self.visual_undo = None;
        cx.notify();
    }

    /// Escape: leave the now-playing, album or artist page.
    fn go_back(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.show_shortcuts {
            self.show_shortcuts = false;
            cx.notify();
            return;
        }
        if self.adding.take().is_some() {
            self.focus.focus(window, cx);
            cx.notify();
            return;
        }
        if self.visualizer_open {
            // One step back at a time: the style menu, the options, the lock.
            if std::mem::take(&mut self.visual_styles)
                || std::mem::take(&mut self.visual_options)
                || std::mem::take(&mut self.visual_locked)
            {
                self.show_visual_controls(cx);
                cx.notify();
                return;
            }
            // First Escape leaves fullscreen but keeps the visualiser filling
            // the window; the next one (or the only one, if already windowed) closes it.
            if window.is_fullscreen() {
                window.toggle_fullscreen();
            } else {
                self.close_visualizer(cx);
            }
            cx.notify();
            return;
        }
        let target = match &self.view {
            View::Player => self.before_player.clone(),
            View::Album { .. } => View::Albums,
            View::Artist(_) => View::Artists,
            View::Liked | View::Playlist(_) | View::ServerPlaylist { .. } => View::Playlists,
            View::Settings => View::Home,
            _ => return,
        };
        self.go(target, window, cx);
    }

    /// Right-click menu for a library track. In a playlist's own page
    /// (`inside`), it also offers to take the track out of that playlist.
    /// Like the album and artist menus, it looks up what was clicked only when
    /// an entry is chosen: positions change if the library is rebuilt meanwhile.
    fn track_menu_in(
        &self,
        row: Stateful<Div>,
        index: usize,
        inside: Option<String>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let shell = cx.weak_entity();
        let track = &self.library.tracks[index];
        let key = track.key();
        let liked = self.is_liked(&key);
        let album = View::Album { artist: track.album_artist.clone(), title: track.album.clone() };
        let artist = View::Artist(track.album_artist.clone());
        let playlists: Vec<(String, String)> =
            self.collections.playlists.iter().map(|p| (p.id.clone(), p.name.clone())).collect();
        row.context_menu(move |menu, _, _| {
            let (album, artist, key) = (album.clone(), artist.clone(), key.clone());
            let clicked: Clicked = {
                let key = key.clone();
                Rc::new(move |this| held_tracks(&this.library, std::slice::from_ref(&key)))
            };
            let mut menu = menu
                .item(menu_item(&shell, "Play next", {
                    let clicked = clicked.clone();
                    Rc::new(move |this, w, cx| this.enqueue(clicked(this), true, w, cx))
                }))
                .item(menu_item(&shell, "Add to queue", {
                    let clicked = clicked.clone();
                    Rc::new(move |this, w, cx| this.enqueue(clicked(this), false, w, cx))
                }))
                .separator()
                .item(menu_item(&shell, if liked { "Unlike" } else { "Like" }, {
                    let key = key.clone();
                    Rc::new(move |this, _, cx| this.toggle_like(key.clone(), cx))
                }));
            menu = playlist_items(menu, &shell, &playlists, inside.as_deref(), clicked);
            if let Some(id) = inside.clone() {
                let key = key.clone();
                menu = menu.item(menu_item(
                    &shell,
                    "Remove from this playlist",
                    Rc::new(move |this, _, cx| this.remove_from_playlist(&id, &key, cx)),
                ));
            }
            menu.separator()
                .item(menu_item(&shell, "Go to album", Rc::new(move |this, w, cx| this.go(album.clone(), w, cx))))
                .item(menu_item(&shell, "Go to artist", Rc::new(move |this, w, cx| this.go(artist.clone(), w, cx))))
        })
        .into_any_element()
    }

    fn track_menu(&self, row: Stateful<Div>, index: usize, cx: &mut Context<Self>) -> AnyElement {
        self.track_menu_in(row, index, None, cx)
    }

    /// Right-click menu for an album card or row.
    fn album_menu(&self, row: Stateful<Div>, index: usize, cx: &mut Context<Self>) -> AnyElement {
        let shell = cx.weak_entity();
        let album = &self.library.albums[index];
        let (name, title) = (album.artist.clone(), album.title.clone());
        let artist = View::Artist(name.clone());
        let clicked: Clicked = Rc::new(move |this| album_tracks(&this.library, &name, &title));
        let playlists: Vec<(String, String)> =
            self.collections.playlists.iter().map(|p| (p.id.clone(), p.name.clone())).collect();
        row.context_menu(move |menu, _, _| {
            let artist = artist.clone();
            menu.item(menu_item(&shell, "Play", play_clicked(&clicked)))
                .item(menu_item(&shell, "Play next", {
                    let clicked = clicked.clone();
                    Rc::new(move |this, w, cx| this.enqueue(clicked(this), true, w, cx))
                }))
                .item(menu_item(&shell, "Add to queue", {
                    let clicked = clicked.clone();
                    Rc::new(move |this, w, cx| this.enqueue(clicked(this), false, w, cx))
                }))
                .separator()
                .map(|menu| playlist_items(menu, &shell, &playlists, None, clicked.clone()))
                .item(menu_item(&shell, "Go to artist", Rc::new(move |this, w, cx| this.go(artist.clone(), w, cx))))
        })
        .into_any_element()
    }

    /// Right-click menu for an artist row.
    fn artist_menu(&self, row: Stateful<Div>, index: usize, cx: &mut Context<Self>) -> AnyElement {
        let shell = cx.weak_entity();
        let name = self.library.artists[index].name.clone();
        let clicked: Clicked = Rc::new(move |this| artist_tracks(&this.library, &name));
        row.context_menu(move |menu, _, _| {
            menu.item(menu_item(&shell, "Play all", play_clicked(&clicked))).item(menu_item(&shell, "Add to queue", {
                let clicked = clicked.clone();
                Rc::new(move |this, w, cx| this.enqueue(clicked(this), false, w, cx))
            }))
        })
        .into_any_element()
    }

    /// Right-click menu for a track in the queue.
    fn queue_menu(&self, row: Stateful<Div>, n: usize, cx: &mut Context<Self>) -> AnyElement {
        let shell = cx.weak_entity();
        let track = &self.queue[n];
        let current = n == self.position;
        let album = View::Album { artist: track.album_artist.clone(), title: track.album.clone() };
        let artist = View::Artist(track.album_artist.clone());
        row.context_menu(move |menu, _, _| {
            let (album, artist) = (album.clone(), artist.clone());
            let menu = if current {
                menu
            } else {
                menu.item(menu_item(&shell, "Play next", Rc::new(move |this, _, cx| this.queue_next(n, cx))))
                    .item(menu_item(
                        &shell,
                        "Remove from queue",
                        Rc::new(move |this, _, cx| this.remove_queued(n, cx)),
                    ))
                    .separator()
            };
            menu.item(menu_item(&shell, "Go to album", Rc::new(move |this, w, cx| this.go(album.clone(), w, cx))))
                .item(menu_item(&shell, "Go to artist", Rc::new(move |this, w, cx| this.go(artist.clone(), w, cx))))
        })
        .into_any_element()
    }

    /// Take a track out of the queue. The playing track can't be removed.
    fn remove_queued(&mut self, n: usize, cx: &mut Context<Self>) {
        if n >= self.queue.len() || n == self.position {
            return;
        }
        self.queue.remove(n);
        self.queue_rev += 1;
        if n < self.position {
            self.position -= 1;
        }
        self.plan_next(cx);
        cx.notify();
    }

    /// Move a queued track to right after the playing one.
    fn queue_next(&mut self, n: usize, cx: &mut Context<Self>) {
        if n >= self.queue.len() || n == self.position {
            return;
        }
        let track = self.queue.remove(n);
        if n < self.position {
            self.position -= 1;
        }
        self.queue.insert(self.position + 1, track);
        self.queue_rev += 1;
        self.plan_next(cx);
        cx.notify();
    }

    /// Where on a seek bar (0..1) the pointer is.
    fn seek_fraction(bounds: Bounds<Pixels>, x: Pixels) -> Option<f32> {
        (bounds.size.width > px(0.)).then(|| ((x - bounds.origin.x) / bounds.size.width).clamp(0., 1.))
    }

    /// Start or continue dragging a seek bar. Nothing is sought until release.
    fn scrub_to(&mut self, bounds: Bounds<Pixels>, x: Pixels, cx: &mut Context<Self>) {
        let secs = self.current().map(|t| t.secs).unwrap_or(0);
        if secs == 0 || self.loading {
            return;
        }
        if let Some(fraction) = Self::seek_fraction(bounds, x) {
            self.scrub = Some(fraction);
            self.elapsed = (fraction * secs as f32) as u32;
            cx.notify();
        }
    }

    /// Finish a drag (or a click): jump playback to where the bar was released.
    fn finish_scrub(&mut self, cx: &mut Context<Self>) {
        let Some(fraction) = self.scrub.take() else { return };
        let secs = self.current().map(|t| t.secs).unwrap_or(0);
        if let (Some(player), true) = (&self.player, secs > 0 && !self.loading) {
            let target = fraction * secs as f32;
            match player.seek(Duration::from_secs_f32(target)) {
                Ok(()) => self.elapsed = target as u32,
                Err(err) => self.notice = Some(format!("{err:#}")),
            }
        }
        self.publish_media();
        cx.notify();
    }

    fn tick(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.save_session_if_changed(cx);
        if !self.playing || self.loading || self.scrub.is_some() {
            return;
        }
        let Some(player) = &self.player else { return };
        self.elapsed = player.position().as_secs() as u32;
        // Keep the system's idea of the position fresh, once a second.
        if self.elapsed != self.media_second {
            self.publish_media();
        }
        // Only the seek bar and the time beside it have changed.
        self.bar_seek.update(cx, |_, cx| cx.notify());
        self.page_seek.update(cx, |_, cx| cx.notify());
    }

    // ---- Chrome --------------------------------------------------------

    fn go(&mut self, view: View, window: &mut Window, cx: &mut Context<Self>) {
        // One position serves every list of this kind, so one that is opened
        // anew starts at its top. Back from the now-playing page it stays.
        if self.view == View::Playlists
            && matches!(view, View::Liked | View::Playlist(_) | View::ServerPlaylist { .. })
        {
            self.playlist_scroll.scroll_to_item(0, ScrollStrategy::Top);
        }
        self.view = view;
        self.momentum.stop();
        self.page_scroll.set_offset(point(px(0.), px(0.)));
        self.recent_scroll.set_offset(point(px(0.), px(0.)));
        self.confirm_remove = None;
        self.confirm_delete = None;
        self.naming_playlist = false;
        // Leaving search shows the page that was asked for.
        self.search.update(cx, |input, cx| input.set_value("", window, cx));
        self.results.clear();
        // A server's playlists can change at any time, so look again.
        match self.view.clone() {
            View::Playlists => {
                for source in self.enabled_sources().cloned().collect::<Vec<_>>() {
                    self.fetch_playlists(source, cx);
                }
            }
            View::ServerPlaylist { source, id } => self.fetch_playlist(&source, &id, cx),
            _ => {}
        }
        cx.notify();
    }

    /// The whole bar moves the window. On Windows the system takes every press
    /// on such an area for itself and the click never arrives, so whatever can
    /// be clicked here must `occlude` the bar behind it.
    fn title_bar(&self, p: Palette, cx: &mut Context<Self>) -> impl IntoElement {
        TitleBar::new().h(px(52.)).child(
            h_flex()
                .w_full()
                .items_center()
                .child(
                    h_flex()
                        .w(px(240.))
                        .gap_2()
                        .items_center()
                        .font_family(DISPLAY_FONT)
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(logo(px(26.), p))
                        .child("sympHH"),
                )
                .child(
                    h_flex().flex_1().justify_center().child(
                        h_flex()
                            .occlude()
                            .w(px(440.))
                            .h(px(36.))
                            .px_3()
                            .rounded_full()
                            .bg(p.surface_container_high)
                            .child(
                                Input::new(&self.search)
                                    .appearance(false)
                                    .cleanable(true)
                                    .prefix(Icon::new(IconName::Search).small().text_color(p.on_surface_variant)),
                            ),
                    ),
                )
                .child(
                    h_flex().w(px(240.)).justify_end().gap_2().pr_2().children(match &self.update {
                        UpdateState::Ready(version) => Some(
                            Button::new("restart-to-update")
                                .occlude()
                                .primary()
                                .small()
                                .rounded(ButtonRounded::Size(px(16.)))
                                .label("Restart to update")
                                .tooltip(format!("sympHH {version} is downloaded"))
                                .on_click(cx.listener(|this, _, _, cx| this.restart_to_update(cx))),
                        ),
                        UpdateState::Available(version) => Some(
                            Button::new("update-available")
                                .occlude()
                                .outline()
                                .small()
                                .rounded(ButtonRounded::Size(px(16.)))
                                .label(format!("Get {version}"))
                                .tooltip("Opens the download page")
                                .on_click(|_, _, cx| cx.open_url(crate::update::RELEASES_PAGE)),
                        ),
                        _ => None,
                    }).child(
                        icon_button("settings", IconName::Settings, "Settings")
                            .occlude()
                            .selected(self.view == View::Settings)
                            .on_click(cx.listener(|this, _, window, cx| this.go(View::Settings, window, cx))),
                    ),
                ),
        )
    }

    fn nav_rail(&self, p: Palette, cx: &mut Context<Self>) -> impl IntoElement {
        let searching = !self.search.read(cx).value().trim().is_empty();
        let current = self.view.tab();
        v_flex().w(RAIL).h_full().flex_none().items_center().pt_3().gap_4().children(Tab::ALL.into_iter().map(
            |tab| {
                let selected = Some(tab) == current && !searching;
                let fg = if selected { p.on_secondary_container } else { p.on_surface_variant };
                v_flex()
                    .id(tab.label())
                    .items_center()
                    .gap_1()
                    .cursor_pointer()
                    .on_click(cx.listener(move |this, _, window, cx| this.go(tab.view(), window, cx)))
                    .child(
                        div()
                            .w(px(56.))
                            .h(px(32.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded_full()
                            .when(selected, |d| d.bg(p.secondary_container))
                            .when(!selected, |d| d.hover(|s| s.bg(p.hover())))
                            .child(Icon::new(tab.icon()).with_size(px(22.)).text_color(fg)),
                    )
                    .child(
                        div()
                            .text_xs()
                            .font_weight(if selected { FontWeight::SEMIBOLD } else { FontWeight::MEDIUM })
                            .text_color(if selected { p.on_surface } else { p.on_surface_variant })
                            .child(tab.label()),
                    )
            },
        ))
    }

    fn notice_bar(&self, p: Palette, cx: &mut Context<Self>) -> Option<impl IntoElement> {
        let text = self.notice.clone()?;
        Some(
            h_flex()
                .flex_none()
                .mx_4()
                .mt_4()
                .px_4()
                .py_2()
                .gap_3()
                .items_center()
                .rounded(px(12.))
                .bg(p.secondary_container)
                .text_sm()
                .text_color(p.on_secondary_container)
                .child(div().flex_1().min_w_0().child(text))
                .child(
                    Button::new("dismiss-notice")
                        .ghost()
                        .small()
                        .icon(Icon::new(IconName::Close))
                        .tooltip("Dismiss")
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.notice = None;
                            cx.notify();
                        })),
                ),
        )
    }

    // ---- Pages ---------------------------------------------------------

    /// Whether the page can be reused until the shell says something changed.
    /// Text fields and sliders change without it, and the now-playing page
    /// holds a seek bar, so pages with those are built with every frame.
    fn page_keeps(&self, cx: &App) -> bool {
        if !self.search.read(cx).value().trim().is_empty() {
            return true;
        }
        match self.view {
            View::Settings | View::Sources | View::Player => false,
            View::Playlists => !self.naming_playlist,
            _ => true,
        }
    }

    fn page(&self, p: Palette, cx: &mut Context<Self>) -> AnyElement {
        let query = self.search.read(cx).value().trim().to_string();
        if !query.is_empty() {
            return self.search_page(&query, p, cx);
        }
        match &self.view {
            View::Sources => self.sources_page(p, cx),
            View::Player => self.player_page(p, cx),
            View::Settings => self.settings_page(p, cx),
            _ if self.sources.is_empty() => empty_state(
                Lucide::Server,
                "Add your music",
                "Add a folder on this computer, or a Navidrome, Subsonic or Jellyfin server.",
                p,
            )
            .child(
                Button::new("go-sources")
                    .primary()
                    .rounded(ButtonRounded::Size(px(20.)))
                    .label("Add a source")
                    .on_click(cx.listener(|this, _, window, cx| this.go(View::Sources, window, cx))),
            )
            .into_any_element(),
            _ if self.library.tracks.is_empty() => {
                let syncing = self.enabled_sources().any(|s| matches!(self.status.get(&s.id), Some(Status::Syncing)));
                if self.enabled_sources().next().is_none() {
                    empty_state(
                        Lucide::EyeOff,
                        "Your sources are switched off",
                        "Switch one on to see its songs again.",
                        p,
                    )
                    .child(
                        Button::new("go-sources")
                            .primary()
                            .rounded(ButtonRounded::Size(px(20.)))
                            .label("Open Sources")
                            .on_click(cx.listener(|this, _, window, cx| this.go(View::Sources, window, cx))),
                    )
                    .into_any_element()
                } else if syncing {
                    empty_state(Lucide::Disc3, "Reading your library…", "This can take a while the first time.", p)
                        .into_any_element()
                } else {
                    empty_state(
                        Lucide::Disc3,
                        "No music found",
                        "Your sources have no tracks, or could not be read. Check them on the Sources page.",
                        p,
                    )
                    .into_any_element()
                }
            }
            View::Home => self.home_page(p, cx),
            View::Tracks => self.tracks_page(p, cx),
            View::Playlists => self.playlists_page(p, cx),
            View::Liked => self.track_list_page(None, p, cx),
            View::Playlist(id) => self.track_list_page(Some(id.clone()), p, cx),
            View::ServerPlaylist { source, id } => self.server_playlist_page(source, id, p, cx),
            View::Albums => self.albums_page(p, cx),
            View::Artists => self.artists_page(p, cx),
            View::Album { artist, title } => self.album_page(artist, title, p, cx),
            View::Artist(name) => self.artist_page(name, p, cx),
        }
    }

    /// Jump to a track already in the queue.
    fn play_queued(&mut self, position: usize, window: &mut Window, cx: &mut Context<Self>) {
        if position < self.queue.len() {
            self.position = position;
            self.start_current(window, cx);
        }
    }

    /// Bring the flowing colours up to now: along with the music, and over to
    /// the playing track's cover. `energy` is how lively the music is, 0..=1.
    fn advance_flow(&mut self, energy: f32, p: Palette, cx: &App) {
        let now = std::time::Instant::now();
        let seconds = now.duration_since(self.flow_frame).as_secs_f32();
        self.flow_frame = now;
        if self.playing {
            self.visual_drift = drifted(self.visual_drift, seconds, energy);
        }
        // Mono means no colour at all, so there the theme's grey is used.
        let (mono, dark) = (self.settings.color_style == ColorStyle::Mono, Theme::global(cx).is_dark());
        let accent = self.cover_accent.filter(|_| !mono).map_or(p.primary, |c| material::as_seen(c, dark));
        if self.accent_key.replace(accent) != Some(accent) {
            self.accent.aim(vec![accent]);
        }
        let stops = if self.cover_colours.is_empty() || mono {
            material::theme_colours(p.primary)
        } else {
            self.cover_colours.clone()
        };
        let key = Some((stops, dark));
        if self.flow_key != key {
            if let Some((stops, dark)) = &key {
                self.flow.aim(material::flow_through(stops, *dark));
            }
            self.flow_key = key;
        }
        for colours in [&mut self.flow, &mut self.accent] {
            colours.step(Duration::from_secs_f32(seconds.min(0.1)));
        }
    }

    /// The seek bar of the now-playing page and the bottom bar, in the colours
    /// of the cover. The played part is a wave while music plays (if that
    /// setting is on); click anywhere on it to seek.
    fn wavy_seek(
        &self,
        id: &'static str,
        cell: &Rc<Cell<Bounds<Pixels>>>,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let secs = self.current().map(|t| t.secs).unwrap_or(0);
        let moving = self.playing && !self.loading && self.scrub.is_none();
        // While playing, read the exact position so the bar glides instead of
        // stepping twice a second.
        let position = match &self.player {
            Some(player) if moving => player.position().as_secs_f32(),
            _ => self.elapsed as f32,
        };
        let fraction = match self.scrub {
            Some(fraction) => fraction,
            None if secs > 0 => (position / secs as f32).clamp(0., 1.),
            None => 0.,
        };
        let (wavy, animated) = (self.settings.wavy_seek, self.settings.animate_progress);
        let drift = if animated { self.visual_drift } else { 0. };
        let ink = Ink::Flow { colours: self.flow.shown().clone(), drift };
        // The wave and the colours move with every frame; a plain bar is drawn
        // again by `SeekBar` once it has moved.
        let every_frame = moving && (wavy || animated) || self.flow.fading();
        let amplitude = if moving && wavy { 3.5 } else { 0. };
        // The wave travels left to right, one wavelength about every 1.4 seconds.
        let travel = self.started_at.elapsed().as_secs_f32() / 1.4 * std::f32::consts::TAU;
        let (cell, down, drag) = (cell.clone(), cell.clone(), cell.clone());
        div()
            .id(id)
            .w_full()
            .h(px(28.))
            .cursor_pointer()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, event: &MouseDownEvent, _, cx| this.scrub_to(down.get(), event.position.x, cx)),
            )
            .on_mouse_move(cx.listener(move |this, event: &MouseMoveEvent, _, cx| {
                if this.scrub.is_some() && event.dragging() {
                    this.scrub_to(drag.get(), event.position.x, cx);
                }
            }))
            .on_mouse_up(MouseButton::Left, cx.listener(|this, _, _, cx| this.finish_scrub(cx)))
            .on_mouse_up_out(MouseButton::Left, cx.listener(|this, _, _, cx| this.finish_scrub(cx)))
            .child(
                canvas(
                    move |bounds, _, _| cell.set(bounds),
                    move |bounds, _, window, _| {
                        let mid = bounds.origin.y + bounds.size.height / 2.;
                        let (left, width) = (bounds.origin.x + px(2.), bounds.size.width - px(4.));
                        let split = left + width * fraction;

                        // Played part: a sine wave (flat when paused). A path
                        // blends between two colours at most, so it is drawn in
                        // pieces whose round ends overlap in the same colour.
                        const HALF: f32 = 2.;
                        let whole = f32::from(width).max(1.);
                        let spot = |x: f32| {
                            let phase = x / 28. * std::f32::consts::TAU - travel;
                            point(left + px(x), mid + px(phase.sin() * amplitude))
                        };
                        for (from, to) in colour_pieces(f32::from(split - left)) {
                            let options =
                                StrokeOptions { line_width: 2. * HALF, line_cap: LineCap::Round, ..Default::default() };
                            let mut piece = PathBuilder::default().with_style(PathStyle::Stroke(options));
                            piece.move_to(spot(from));
                            let mut x = from;
                            while x < to {
                                x = (x + 2.).min(to);
                                piece.line_to(spot(x));
                            }
                            if let Ok(path) = piece.build() {
                                let stop = |x: f32, end| linear_color_stop(ink.at(x / whole), end);
                                window.paint_path(path, linear_gradient(90., stop(from - HALF, 0.), stop(to + HALF, 1.)));
                            }
                        }

                        // Thumb, then the part still to play.
                        let thumb = Bounds::new(point(split - px(2.), mid - px(10.)), size(px(4.), px(20.)));
                        window.paint_quad(fill(thumb, ink.at(fraction)).corner_radii(px(2.)));
                        let rest_left = split + px(8.);
                        if rest_left < left + width {
                            let rest = Bounds::new(
                                point(rest_left, mid - px(2.)),
                                size(left + width - rest_left, px(4.)),
                            );
                            window.paint_quad(fill(rest, p.secondary_container).corner_radii(px(2.)));
                        }
                        if every_frame {
                            window.request_animation_frame();
                        }
                    },
                )
                .size_full(),
            )
    }

    /// The full now-playing page: the player, with the queue or lyrics beside
    /// it, or alone and centred in Focus mode.
    fn player_page(&self, p: Palette, cx: &mut Context<Self>) -> AnyElement {
        let Some(track) = self.current() else {
            return empty_state(Lucide::Disc3, "Nothing playing", "Pick a track or an album to start listening.", p)
                .into_any_element();
        };
        let panel = self.settings.player_panel;
        let album = View::Album { artist: track.album_artist.clone(), title: track.album.clone() };
        let artist = View::Artist(track.album_artist.clone());
        let secs = track.secs;
        // The player side grows with the window: about 42% of the pane beside a
        // panel, all of it in Focus mode. The cover is as large as fits with the
        // header above it and the text and controls below.
        let (pane_w, pane_h) = self.pane;
        let side = if panel == PlayerPanel::None { pane_w } else { (pane_w * 0.42).clamp(384., 760.) };
        // Below the cover: text 84, seek 44, controls 56, volume and speed 40,
        // four 16 gaps, 24 padding = 312. Reserving 360 keeps a clear margin
        // under the controls in every mode.
        let art = (side - 64.).min(pane_h - 72. - 360.).clamp(200., 640.);
        let source = self.source(&track.source_id).map(|s| s.label());
        let back = self.before_player.clone();
        let epoch = self.mode_epoch;
        let tonal = |id: &'static str, icon: Lucide, tip: &'static str| {
            Button::new(id)
                .rounded(ButtonRounded::Size(px(22.)))
                .w(px(44.))
                .h(px(44.))
                .icon(Icon::new(icon))
                .tooltip(tip)
        };
        let seek = self.page_seek.clone();

        let header = h_flex()
            .flex_none()
            .h(px(72.))
            .px_6()
            .gap_4()
            .items_center()
            .justify_between()
            .child(
                Button::new("close-player")
                    .ghost()
                    .rounded(ButtonRounded::Size(px(20.)))
                    .icon(Icon::new(IconName::ArrowLeft))
                    .label("Back")
                    .on_click(cx.listener(move |this, _, window, cx| this.go(back.clone(), window, cx))),
            )
            .child(
                h_flex()
                    .gap_4()
                    .items_center()
                    .child(segmented(
                        "player-panel",
                        &["Queue", "Lyrics", "Visualiser", "Focus"],
                        match panel {
                            PlayerPanel::Queue => 0,
                            PlayerPanel::Lyrics => 1,
                            // Visualiser is a full view, never the selected panel.
                            PlayerPanel::Visual => 0,
                            PlayerPanel::None => 3,
                        },
                        cx.listener(|this, picked: &Vec<usize>, window, cx| {
                            if picked.first() == Some(&2) {
                                this.open_visualizer(window, cx);
                                return;
                            }
                            this.settings.player_panel = match picked.first() {
                                Some(1) => PlayerPanel::Lyrics,
                                Some(3) => PlayerPanel::None,
                                _ => PlayerPanel::Queue,
                            };
                            this.save_settings();
                            cx.notify();
                        }),
                    ))
                    .when_some(source, |d, label| d.child(chip(label, p))),
            );

        // Volume and speed sit under the transport as two small pills. Each
        // shows its value; hovering one slides its slider out, and pressing
        // its button mutes, or steps to the next speed.
        let volume = single(self.volume.read(cx).value());
        let speed = self.settings.playback.speed;
        let open = self.open_pill;
        let pill = |id: &'static str| {
            h_flex()
                .id(id)
                // Opened by the pointer arriving; closed by the window's own
                // mouse-move handler once the pointer is outside with no button
                // held, so pressing or dragging the slider never closes it.
                .on_mouse_move(cx.listener(move |this, _, _, cx| {
                    if this.open_pill != Some(id) {
                        this.open_pill = Some(id);
                        cx.notify();
                    }
                }))
                .relative()
                .child({
                    let bounds = self.pill_bounds.clone();
                    canvas(
                        move |area, _, _| {
                            if open == Some(id) {
                                bounds.set(area);
                            }
                        },
                        |_, _, _, _| (),
                    )
                    .absolute()
                    .inset_0()
                })
                .h(px(40.))
                .px_1()
                .gap_1()
                .items_center()
                .rounded(px(20.))
                .hover(|s| s.bg(p.surface_container_high))
        };
        let value = |text: String| div().w(px(48.)).text_sm().text_center().text_color(p.on_surface_variant).child(text);
        let reveal = |group: &'static str, slider: Slider| {
            (open == Some(group)).then(|| div().w(px(120.)).mx(px(6.)).child(slider))
        };
        let extras = h_flex()
            .w(px(art))
            .justify_between()
            .items_center()
            .child(
                pill("page-volume")
                    .child(
                        icon_button(
                            "page-mute",
                            if volume <= 0. { Lucide::VolumeX } else { Lucide::Volume2 },
                            if self.muted.is_some() { "Unmute" } else { "Mute" },
                        )
                        .on_click(cx.listener(|this, _, window, cx| this.toggle_mute(window, cx))),
                    )
                    .child(value(if self.muted.is_some() {
                        "Muted".to_string()
                    } else {
                        format!("{:.0}%", volume * 100.)
                    }))
                    .children(reveal("page-volume", Slider::new(&self.volume).accessibility_label("Volume"))),
            )
            .child(
                // Mirrored, so this one opens towards the middle too.
                pill("page-speed")
                    .children(reveal("page-speed", Slider::new(&self.speed_slider).accessibility_label("Speed")))
                    .child(value(format!("{speed:.2}×")))
                    .child(
                        icon_button("page-speed-step", Lucide::Gauge, "Next speed preset")
                            .selected((speed - 1.).abs() > 0.001)
                            .on_click(cx.listener(|this, _, window, cx| this.step_speed(window, cx))),
                    ),
            );

        let player = v_flex()
            .w(px(side))
            .flex_none()
            .h_full()
            .px_8()
            .pb_6()
            .gap_4()
            .items_center()
            .justify_center()
            .child(cover(track.cover.as_ref(), &track.album, px(art), px(28.)))
            .child(
                v_flex()
                    .w(px(art))
                    .gap_1()
                    .child(
                        h_flex()
                            .gap_3()
                            .items_center()
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .font_family(DISPLAY_FONT)
                                    .text_size(px(26.))
                                    .line_height(px(32.))
                                    .truncate()
                                    .child(track.title.clone()),
                            )
                            .child({
                                let (key, liked) = (track.key(), self.is_liked(&track.key()));
                                icon_button("page-like", IconName::Heart, if liked { "Unlike" } else { "Like" })
                                    .selected(liked)
                                    .on_click(cx.listener(move |this, _, _, cx| this.toggle_like(key.clone(), cx)))
                            }),
                    )
                    .child(
                        div()
                            .id("player-artist")
                            .text_color(p.primary)
                            .truncate()
                            .cursor_pointer()
                            .hover(|s| s.underline())
                            .on_click(cx.listener(move |this, _, window, cx| this.go(artist.clone(), window, cx)))
                            .child(track.artist.clone()),
                    )
                    .child(
                        div()
                            .id("player-album")
                            .text_sm()
                            .text_color(p.on_surface_variant)
                            .truncate()
                            .cursor_pointer()
                            .hover(|s| s.underline())
                            .on_click(cx.listener(move |this, _, window, cx| this.go(album.clone(), window, cx)))
                            .child(track.album.clone()),
                    ),
            )
            .child(
                v_flex().w(px(art)).child(seek).child(
                    h_flex()
                        .justify_between()
                        .text_xs()
                        .text_color(p.on_surface_variant)
                        .child(if self.loading { "Loading…".to_string() } else { format_time(self.elapsed) })
                        .child(if secs == 0 { "–".to_string() } else { format_time(secs) }),
                ),
            )
            .child(
                h_flex()
                    .w(px(art))
                    .justify_center()
                    .items_center()
                    .gap_2()
                    .child(
                        icon_button("page-shuffle", Lucide::Shuffle, "Shuffle")
                            .selected(self.shuffle)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.toggle_shuffle(cx);
                            })),
                    )
                    .child(
                        tonal("page-previous", Lucide::SkipBack, "Previous")
                            .on_click(cx.listener(|this, _, window, cx| this.previous(window, cx))),
                    )
                    .child(
                        // A fixed slot: rounded square when paused, a wide pill while playing.
                        h_flex().w(px(88.)).flex_none().justify_center().child(
                            Button::new("page-play")
                                .primary()
                                .large()
                                .rounded(ButtonRounded::Size(if self.playing { px(28.) } else { px(18.) }))
                                .w(if self.playing { px(88.) } else { px(60.) })
                                .h(px(56.))
                                .icon(Icon::new(if self.playing { IconName::Pause } else { IconName::Play }))
                                .tooltip(if self.playing { "Pause" } else { "Play" })
                                .disabled(self.loading)
                                .on_click(cx.listener(|this, _, window, cx| this.toggle_play(window, cx))),
                        ),
                    )
                    .child(
                        tonal("page-next", Lucide::SkipForward, "Next")
                            .on_click(cx.listener(|this, _, window, cx| this.next(false, window, cx))),
                    )
                    .child(
                        icon_button(
                            "page-repeat",
                            if self.settings.playback.repeat == Repeat::One { Lucide::Repeat1 } else { Lucide::Repeat },
                            match self.settings.playback.repeat {
                                Repeat::Off => "Repeat is off",
                                Repeat::All => "Repeating the queue",
                                Repeat::One => "Repeating this track",
                            },
                        )
                            .selected(self.settings.playback.repeat != Repeat::Off)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.cycle_repeat(cx);
                            })),
                    ),
            )
            .child(extras);
        // Entering the page, the player rises from where the bottom bar was.
        let player = if self.mode_animates {
            player
                .with_animation(
                    ("player-rise", epoch),
                    Animation::new(Duration::from_millis(320)).with_easing(ease_out_quint()),
                    |player, t| player.opacity(t).pt(px((1. - t) * 120.)),
                )
                .into_any_element()
        } else {
            player.into_any_element()
        };
        let beside = matches!(panel, PlayerPanel::Queue | PlayerPanel::Lyrics).then(|| {
            let side = div()
                .flex_1()
                .min_w_0()
                .h_full()
                .child(self.side_pane.clone().cached(StyleRefinement::default().size_full()));
            if self.mode_animates {
                side.with_animation(
                    ("panel-fade", epoch),
                    Animation::new(Duration::from_millis(320)).with_easing(ease_in_out),
                    |side, t| side.opacity(t),
                )
                .into_any_element()
            } else {
                side.into_any_element()
            }
        });

        v_flex()
            .flex_1()
            .min_h_0()
            .w_full()
            .min_w_0()
            .child(header)
            .child(h_flex().flex_1().min_h_0().w_full().min_w_0().child(player).children(beside))
            .into_any_element()
    }

    /// The queue or the lyrics, beside the player on the now-playing page.
    fn side_panel(&self, p: Palette, cx: &mut Context<Self>) -> Option<Div> {
        match self.settings.player_panel {
            PlayerPanel::None => None,
            // Older settings may still say Visual; the visualiser is now its own view.
            PlayerPanel::Visual => None,
            PlayerPanel::Queue => {
                let queue = uniform_list(
                    "queue",
                    self.queue.len(),
                    cx.processor(move |this, range: Range<usize>, _, cx| {
                        let p = cx.m3();
                        range.map(|n| this.queue_row(n, p, cx)).collect::<Vec<_>>()
                    }),
                );
                Some(
                    panel_frame(
                        "Queue",
                        format!("{} of {}", self.position + 1, plural(self.queue.len(), "track")),
                        None,
                        p,
                    )
                    .child(scrolling_list(queue, &self.queue_scroll)),
                )
            }
            PlayerPanel::Lyrics => {
                let (detail, body) = match &self.lyrics {
                    Lyrics::Ready(lines) => {
                        // The exact position, the same one auto-scroll uses, so the
                        // highlight and the scroll move together.
                        let now = current_lyric(lines, self.exact_position());
                        let timed = lines.iter().any(|l| l.at.is_some());
                        let size = self.settings.lyrics_size.px();
                        let readings = self.settings.romanize_lyrics;
                        let furigana = self.settings.furigana;
                        let showing = self.show_translation;
                        let rows: Vec<_> = lines
                            .iter()
                            .enumerate()
                            .map(|(i, line)| {
                                let (sung, current) = (now.is_some_and(|n| i < n), now == Some(i));
                                let reading = self.lyric_readings.get(i).cloned().flatten().filter(|_| readings);
                                let at = line.at;
                                v_flex()
                                    .id(("lyric", i))
                                    .w_full()
                                    .flex_none()
                                    .min_h(px(size * 0.7))
                                    .py(px(size * 0.2))
                                    .px_3()
                                    .rounded(px(12.))
                                    // Click a timed line to jump the song to it.
                                    .when_some(at, |d, at| {
                                        d.cursor_pointer().hover(|s| s.bg(p.hover())).on_click(cx.listener(
                                            move |this, _, _, cx| {
                                                // A hair past the stamp, so this line is the current one.
                                                let now = this.exact_position();
                                                this.lyric_hold = None;
                                                this.seek_by(at + 0.05 - now, cx);
                                            },
                                        ))
                                    })
                                    .when(current, |d| d.text_color(p.primary).font_weight(FontWeight::MEDIUM))
                                    .when(timed && !current, |d| {
                                        d.text_color(if sung { p.outline } else { p.on_surface_variant })
                                    })
                                    .child(match self.lyric_ruby.get(i).cloned().flatten().filter(|_| furigana) {
                                        Some(pieces) => ruby_line(pieces, size).flex_wrap().into_any_element(),
                                        None => div()
                                            .text_size(px(size))
                                            .line_height(px(size * 1.4))
                                            .child(line.text.clone())
                                            .into_any_element(),
                                    })
                                    .when_some(reading, |d, reading| {
                                        d.child(
                                            div()
                                                .text_size(px(size * 0.62))
                                                .line_height(px(size * 0.95))
                                                .font_weight(FontWeight::NORMAL)
                                                .opacity(0.8)
                                                .child(reading),
                                        )
                                    })
                                    .when_some(
                                        self.lyric_translations.get(i).cloned().flatten().filter(|_| showing),
                                        |d, english| {
                                        d.child(
                                            div()
                                                .text_size(px(size * 0.7))
                                                .line_height(px(size * 1.05))
                                                .font_weight(FontWeight::NORMAL)
                                                .italic()
                                                .child(english),
                                        )
                                    },
                                    )
                            })
                            .collect();
                        // Room above and below so the first and last lines can sit mid-view.
                        let edge = if timed { px(self.pane.1 * 0.3) } else { px(8.) };
                        (
                            match (self.translation, timed) {
                                (TranslationState::Working, _) => "Looking for English…",
                                (TranslationState::Done, _) => "Machine translation by MyMemory",
                                (TranslationState::DoneFromLyrics, _) => "English lyrics from LRCLIB",
                                (TranslationState::CutShort, _) => {
                                    "Partly translated: today's free translation allowance ran out"
                                }
                                (TranslationState::Failed, _) => "No English found, and translation is unavailable",
                                (TranslationState::None, timed) => {
                                    use sources::LyricsOrigin::Online;
                                    let wanted_online = self.current().map(|t| self.lyrics_choice(&t.key()))
                                        == Some(LyricsChoice::Online);
                                    match (timed, self.lyric_origin.map(|(origin, _)| origin)) {
                                        (true, Some(Online)) => "Timed · from LRCLIB",
                                        (false, Some(Online)) => "Not timed · from LRCLIB",
                                        (true, _) if wanted_online => "Timed · from your library, none found online",
                                        (false, _) if wanted_online => {
                                            "Not timed · from your library, none found online"
                                        }
                                        (true, _) => "Timed · from your library",
                                        (false, _) => "Not timed · from your library",
                                    }
                                }
                            },
                            div()
                                .relative()
                                .flex_1()
                                .min_h_0()
                                .child(
                                    v_flex()
                                        .id("lyrics")
                                        .size_full()
                                        .px_5()
                                        .pt(edge)
                                        .pb(edge)
                                        .track_scroll(&self.lyrics_scroll)
                                        .overflow_y_scroll()
                                        // Scrolling by hand pauses following along for a moment.
                                        .on_scroll(cx.listener(|this, _, _, _| {
                                            this.lyric_target = None;
                                            this.lyric_hold =
                                                Some(std::time::Instant::now() + Duration::from_secs(4));
                                        }))
                                        .children(rows),
                                )
                                .child(Scrollbar::vertical(&self.lyrics_scroll))
                                // Lines dissolve into the background at both edges.
                                .children(self.settings.lyrics_fade.then(|| {
                                    div().absolute().top_0().left_0().right_4().h(px(72.)).bg(linear_gradient(
                                        180.,
                                        linear_color_stop(p.surface, 0.),
                                        linear_color_stop(p.surface.opacity(0.), 1.),
                                    ))
                                }))
                                .children(self.settings.lyrics_fade.then(|| {
                                    div().absolute().bottom_0().left_0().right_4().h(px(96.)).bg(linear_gradient(
                                        180.,
                                        linear_color_stop(p.surface.opacity(0.), 0.),
                                        linear_color_stop(p.surface, 1.),
                                    ))
                                }))
                                .into_any_element(),
                        )
                    }
                    Lyrics::Missing => (
                        "None found",
                        div()
                            .px_8()
                            .text_sm()
                            .text_color(p.on_surface_variant)
                            .child(if self.settings.auto_fetch {
                                "This track has no lyrics on its source or online."
                            } else {
                                "This track has no lyrics on its source. Online lookup is off in Settings."
                            })
                            .into_any_element(),
                    ),
                    Lyrics::Failed => (
                        "Lookup failed",
                        div()
                            .px_8()
                            .text_sm()
                            .text_color(p.on_surface_variant)
                            .child(
                                "The lyrics service could not be reached. \
                                 The app will try again the next time this track plays.",
                            )
                            .into_any_element(),
                    ),
                    Lyrics::Unloaded | Lyrics::Loading => (
                        "Looking…",
                        div().into_any_element(),
                    ),
                };
                // Offered only for lyrics that are not already English.
                let translate = (matches!(self.lyrics, Lyrics::Ready(_)) && self.lyric_language.is_some()).then(|| {
                    let working = self.translation == TranslationState::Working;
                    let label = match (working, self.lyric_translations.is_empty(), self.show_translation) {
                        (true, _, _) => "Looking for English…",
                        (false, true, _) => "Translate to English",
                        (false, false, true) => "Hide English",
                        (false, false, false) => "Show English",
                    };
                    // English found by name can be wrong for the song (a different
                    // version, or not really English): offer a machine translation instead.
                    let found_by_name = self.translation == TranslationState::DoneFromLyrics;
                    h_flex()
                        .flex_wrap()
                        .gap_2()
                        .children(found_by_name.then(|| {
                            Button::new("machine-translate")
                                .ghost()
                                .rounded(ButtonRounded::Size(px(20.)))
                                .label("Machine-translate instead")
                                .on_click(cx.listener(|this, _, _, cx| this.toggle_translation(true, cx)))
                        }))
                        .child(
                            Button::new("translate-lyrics")
                                .outline()
                                .rounded(ButtonRounded::Size(px(20.)))
                                .label(label)
                                .disabled(working)
                                .on_click(cx.listener(|this, _, _, cx| this.toggle_translation(false, cx))),
                        )
                        .into_any_element()
                });
                // Swap between the track's own lyrics and the online ones; the
                // choice is remembered for this track.
                let swap = match (&self.lyrics, self.lyric_origin) {
                    (Lyrics::Ready(_), Some((sources::LyricsOrigin::Provided, _))) => {
                        Some(("Use online lyrics", LyricsChoice::Online))
                    }
                    (Lyrics::Ready(_), Some((sources::LyricsOrigin::Online, true))) => {
                        Some(("Use library lyrics", LyricsChoice::Provided))
                    }
                    _ => None,
                }
                .map(|(label, choice)| {
                    Button::new("swap-lyrics")
                        .ghost()
                        .rounded(ButtonRounded::Size(px(20.)))
                        .label(label)
                        .on_click(cx.listener(move |this, _, _, cx| this.choose_lyrics(choice, cx)))
                });
                // Lyrics may have been added since, or the lookup may work now.
                let again = matches!(self.lyrics, Lyrics::Missing | Lyrics::Failed).then(|| {
                    Button::new("look-again")
                        .outline()
                        .rounded(ButtonRounded::Size(px(20.)))
                        .label("Look again")
                        .on_click(cx.listener(|this, _, _, cx| this.look_again(cx)))
                });
                let actions = (swap.is_some() || translate.is_some() || again.is_some()).then(|| {
                    h_flex().flex_wrap().gap_2().children(swap).children(translate).children(again).into_any_element()
                });
                Some(panel_frame("Lyrics", detail.to_string(), actions, p).child(body))
            }
        }
    }

    fn queue_row(&self, n: usize, p: Palette, cx: &mut Context<Self>) -> AnyElement {
        let row = self.queue_row_plain(n, p, cx);
        self.queue_menu(row, n, cx)
    }

    fn queue_row_plain(&self, n: usize, p: Palette, cx: &mut Context<Self>) -> Stateful<Div> {
        let track = &self.queue[n];
        let current = n == self.position;
        h_flex()
            .id(("queue-row", n))
            .group("queue-row")
            .h(ROW)
            .w_full()
            .flex_none()
            .px_3()
            .gap_3()
            .items_center()
            .rounded(px(12.))
            .cursor_pointer()
            .when(current, |d| d.bg(p.secondary_container))
            .when(!current, |d| d.hover(|s| s.bg(p.hover())))
            .on_click(cx.listener(move |this, _, window, cx| this.play_queued(n, window, cx)))
            .child(cover(track.cover.as_ref(), &track.album, px(40.), px(8.)))
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .text_sm()
                            .font_weight(FontWeight::MEDIUM)
                            .truncate()
                            .when(current, |d| d.text_color(p.primary))
                            .child(track.title.clone()),
                    )
                    .child(div().text_xs().text_color(p.on_surface_variant).truncate().child(track.artist.clone())),
            )
            .when(!current, |row| {
                row.child(
                    Button::new(("queue-next", n))
                        .ghost()
                        .small()
                        .icon(Icon::new(Lucide::ListStart))
                        .tooltip("Play next")
                        .on_click(cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            this.queue_next(n, cx);
                        })),
                )
                .child(
                    Button::new(("queue-remove", n))
                        .ghost()
                        .small()
                        .icon(Icon::new(IconName::Close))
                        .tooltip("Remove from queue")
                        .on_click(cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            this.remove_queued(n, cx);
                        })),
                )
            })
            .child(
                div()
                    .w(px(48.))
                    .flex_none()
                    .text_sm()
                    .text_right()
                    .text_color(p.on_surface_variant)
                    .child(if track.secs == 0 { "–".to_string() } else { format_time(track.secs) }),
            )
    }

    /// Height of the track details band, which depends on its style.
    fn visual_info_height(&self) -> f32 {
        if self.settings.visual_info_pills { 132. } else { 164. }
    }

    /// Track details across the top of the visualiser: the title large, the
    /// artist and album under it, then the audio's quality, either as one
    /// line of strong type (FLAC / 16 BIT / 989 KBPS / 44.1 KHZ) or as pills.
    fn visual_info(&self, track: &Track, p: Palette) -> AnyElement {
        let rate = self.player.as_ref().map(|player| player.recent().1).filter(|rate| *rate > 0);
        let source = self.source(&track.source_id).map(|s| s.label().to_string());
        let length = (track.secs > 0).then(|| format_time(track.secs));
        // The circular styles already show the cover in their middle; the
        // others get it here, somewhere along the band.
        let art_size = self.visual_info_height() - 48.;
        let art = (!is_ring(self.settings.visualizer))
            .then(|| cover(track.cover.as_ref(), &track.album, px(art_size), px(16.)));
        let place = self.settings.visual_layout.cover;
        let frame = |text: Div| {
            h_flex()
                .flex_none()
                .h(px(self.visual_info_height()))
                .px_12()
                .pt_8()
                .gap_8()
                .items_start()
                .map(|d| match (art, place) {
                    (Some(art), Across::Left) => d.child(art).child(text),
                    // As much room after the cover as the text has before it.
                    (Some(art), Across::Centre) => d.child(text).child(art).child(div().flex_1()),
                    (Some(art), Across::Right) => d.child(text).child(art),
                    (None, _) => d.child(text),
                })
                .into_any_element()
        };
        let band = v_flex()
            .flex_1()
            .min_w_0()
            .gap_1()
            .child(
                div()
                    .font_family(DISPLAY_FONT)
                    .text_size(px(40.))
                    .line_height(px(46.))
                    .font_weight(FontWeight::MEDIUM)
                    .truncate()
                    .child(track.title.clone()),
            );
        let credit = div()
            .flex_shrink(1.)
            .min_w_0()
            .text_size(px(18.))
            .text_color(p.primary)
            .truncate()
            .child(format!("{} · {}", track.artist, track.album));

        if self.settings.visual_info_pills {
            let facts: Vec<String> = [track.quality(rate), length, source].into_iter().flatten().collect();
            return frame(band.child(h_flex().gap_4().items_center().child(credit).child(
                    h_flex().flex_none().gap_2().children(facts.into_iter().map(|fact| {
                        div()
                            .h(px(26.))
                            .px_3()
                            .flex()
                            .items_center()
                            .rounded_full()
                            .bg(p.secondary_container)
                            .text_xs()
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(p.on_secondary_container)
                            .child(fact)
                    })),
                )));
        }

        // One line of capitals in the display face: the facts bold, the
        // slashes between them quiet, then length and source lighter.
        let mut readout = h_flex()
            .pt_1()
            .gap_3()
            .items_baseline()
            .font_family(DISPLAY_FONT)
            .text_size(px(22.))
            .line_height(px(28.))
            .font_weight(FontWeight::SEMIBOLD);
        for (n, part) in track.quality_parts(rate).into_iter().enumerate() {
            if n > 0 {
                readout = readout.child(div().font_weight(FontWeight::NORMAL).text_color(p.outline).child("/"));
            }
            readout = readout.child(div().flex_none().child(part.to_uppercase()));
        }
        let aside: Vec<String> = [length, source.map(|s| s.to_uppercase())].into_iter().flatten().collect();
        if !aside.is_empty() {
            readout = readout.child(
                div()
                    .pl_3()
                    .text_size(px(15.))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(p.on_surface_variant)
                    .child(aside.join("  ·  ")),
            );
        }
        frame(band.child(credit).child(readout))
    }

    /// Whether furigana are on and some line of these lyrics has them.
    fn has_furigana(&self) -> bool {
        self.settings.furigana && self.lyric_ruby.iter().any(Option::is_some)
    }

    /// What the sung line has under it in the visualiser: its reading and its
    /// English, each if it is on and these lyrics have it.
    fn visual_lyric_extras(&self) -> (bool, bool) {
        let any = |lines: &[Option<String>]| lines.iter().any(Option::is_some);
        (
            self.settings.romanize_lyrics && any(&self.lyric_readings),
            self.settings.visual_translation && any(&self.lyric_translations),
        )
    }

    /// The sizes of the visualiser's lyrics in a room of `room`, or `None`
    /// when there are none to show. Only timed lyrics can be followed.
    fn visual_lyric_fit(&self, room: (f32, f32)) -> Option<LyricFit> {
        self.visual_lyric_at.filter(|_| self.settings.visual_lyrics)?;
        let layout = self.settings.visual_layout;
        let beside = matches!(layout.lyrics, LyricPlace::Left | LyricPlace::Right);
        let (reading, english) = self.visual_lyric_extras();
        let under = if reading { 0.8 } else { 0. } + if english { 0.95 } else { 0. };
        Some(LyricFit::new(layout.lines(), beside, room, self.has_furigana(), under))
    }

    /// The lyrics beside, above or below the visualiser, the sung line in the
    /// middle of a box `height` high.
    fn visual_lyrics(&self, fit: LyricFit, (width, height): (f32, f32), window: &Window, p: Palette) -> Option<AnyElement> {
        let Lyrics::Ready(lines) = &self.lyrics else { return None };
        let layout = self.settings.visual_layout;
        let beside = matches!(layout.lyrics, LyricPlace::Left | LyricPlace::Right);
        let furigana = self.has_furigana();
        let (reading, english) = self.visual_lyric_extras();
        let LyricFit { size, extra, .. } = fit;
        // How many rows a line takes, as it will be wrapped.
        const MOST: usize = 3;
        let mut weight = font(DISPLAY_FONT);
        weight.weight = FontWeight::MEDIUM;
        let shape = |line: usize, wrap: Option<Pixels>| {
            let text = &lines[line].text;
            let run = TextRun {
                len: text.len(),
                font: weight.clone(),
                color: p.on_surface,
                background_color: None,
                underline: None,
                strikethrough: None,
            };
            window.text_system().shape_text(text.clone().into(), px(size), &[run], wrap, None).unwrap_or_default()
        };
        let tall = |line: usize| {
            if !beside || lines[line].text.is_empty() {
                return fit.line(1);
            }
            let rows: usize = shape(line, Some(px(width))).iter().map(|line| line.wrap_boundaries().len() + 1).sum();
            fit.line(rows.clamp(1, MOST))
        };
        // Above or below the drawing a line has one row: a long one is set
        // smaller rather than cut off.
        let size_of = |line: usize| {
            if beside || lines[line].text.is_empty() {
                return size;
            }
            let long = shape(line, None).iter().map(|line| f32::from(line.width())).fold(0., f32::max);
            size * (width * 0.98 / long.max(1.)).clamp(0.5, 1.)
        };
        let rows = crate::visualizer::lyric_rows(self.visual_lyric_at?, layout.lines(), lines.len(), tall, extra);
        let aligned = move |d: Div| if beside { d.items_start() } else { d.items_center().text_center() };
        Some(
            div()
                .relative()
                .w_full()
                .h(px(height))
                .overflow_hidden()
                .children(rows.into_iter().map(|at| {
                    let ruby = self.lyric_ruby.get(at.line).cloned().flatten().filter(|_| furigana);
                    let line = div().max_w_full().font_family(DISPLAY_FONT).font_weight(FontWeight::MEDIUM);
                    let under = |on: bool, lines: &[Option<String>], share: f32, tall: f32| {
                        lines.get(at.line).cloned().flatten().filter(|_| on).map(|text| {
                            div()
                                .max_w_full()
                                .text_size(px((size * share).max(12.)))
                                .line_height(px(size * tall))
                                .truncate()
                                .child(text)
                        })
                    };
                    let (top, tall) = (height / 2. + at.top, tall(at.line) + extra * at.sung);
                    let text = size_of(at.line);
                    // Too long for the room: it fades out towards the edge.
                    let inside = (top.min(height - top - tall) / (size * 1.2) + 1.).clamp(0., 1.);
                    aligned(v_flex())
                        .absolute()
                        .left_0()
                        .right_0()
                        .top(px(top))
                        .h(px(tall))
                        .justify_center()
                        .opacity(at.strength * if beside { inside } else { 1. })
                        .child(match ruby {
                            Some(pieces) => {
                                line.overflow_hidden().child(ruby_line(pieces, text).when(beside, |d| d.flex_wrap()))
                            }
                            None => line
                                // Keeps lines without kanji level with those that have them.
                                .when(furigana && !beside, |d| d.pt(px(ruby_height(size))))
                                .text_size(px(text))
                                .line_height(px(size * if furigana { 1.2 } else { 1.24 }))
                                .map(|d| if beside { d.line_clamp(MOST) } else { d.truncate() })
                                .child(lines[at.line].text.clone()),
                        })
                        // Opens up under the line as it becomes the sung one.
                        .children((at.sung > 0. && extra > 0.).then(|| {
                            aligned(v_flex())
                                .w_full()
                                .flex_none()
                                .h(px(extra * at.sung))
                                .overflow_hidden()
                                .opacity((at.sung * 2. - 1.).max(0.))
                                .text_color(p.on_surface_variant)
                                .children(under(reading, &self.lyric_readings, 0.5, 0.8))
                                .children(under(english, &self.lyric_translations, 0.6, 0.95).map(|d| d.italic()))
                        }))
                }))
                .into_any_element(),
        )
    }

    /// Change something about the visualiser from its options.
    fn set_visual(&mut self, change: impl FnOnce(&mut Settings), cx: &mut Context<Self>) {
        change(&mut self.settings);
        self.visual_undo = None;
        self.save_settings();
        cx.notify();
    }

    /// Put the cover and the lyrics back where they start out, or, right
    /// after that, back to how they were.
    fn reset_visual_layout(&mut self, cx: &mut Context<Self>) {
        let undo = match self.visual_undo {
            Some((layout, lyrics)) => {
                (self.settings.visual_layout, self.settings.visual_lyrics) = (layout, lyrics);
                None
            }
            None => {
                let before = (self.settings.visual_layout, self.settings.visual_lyrics);
                self.settings.reset_visual_layout();
                Some(before)
            }
        };
        self.visual_undo = undo;
        self.save_settings();
        cx.notify();
    }

    /// Go `steps` styles further in the menu's order.
    fn step_style(&mut self, steps: isize, cx: &mut Context<Self>) {
        let at = STYLES.iter().position(|(style, _)| *style == self.settings.visualizer).unwrap_or(0) as isize;
        let (style, _) = STYLES[(at + steps).rem_euclid(STYLES.len() as isize) as usize];
        self.set_visual(|settings| settings.visualizer = style, cx);
        self.show_visual_controls(cx);
    }

    /// See to it that the backdrop is made from the playing track's cover,
    /// and let the one before go once it is covered.
    fn renew_backdrop(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.backdrop_since.elapsed() < BACKDROP_FADE {
            window.request_animation_frame();
        } else if let Some(before) = self.backdrop_before.take() {
            cx.drop_image(before, Some(window));
        }
        let mood = Mood {
            dark: Theme::global(cx).is_dark(),
            grey: self.settings.color_style == ColorStyle::Mono,
        };
        let cover = self.current().and_then(|track| track.cover.clone()).filter(|_| self.settings.backdrop());
        let key = cover.map(|path| (path, mood));
        if self.backdrop_key == key {
            return;
        }
        self.backdrop_key = key.clone();
        let Some((path, mood)) = key.clone() else {
            return self.show_backdrop(None, window, cx);
        };
        let made = cx.background_executor().spawn(async move { backdrop::make(&path, mood) });
        cx.spawn_in(window, async move |this, cx| {
            let made = made.await;
            this.update_in(cx, |this, window, cx| {
                // Skip if another track's cover took over meanwhile.
                if this.backdrop_key == key {
                    this.show_backdrop(made, window, cx);
                }
            })
            .ok();
        })
        .detach();
    }

    fn show_backdrop(
        &mut self,
        picture: Option<std::sync::Arc<RenderImage>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(before) = std::mem::replace(&mut self.backdrop_before, self.backdrop.take()) {
            cx.drop_image(before, Some(window));
        }
        self.backdrop = picture;
        self.backdrop_since = std::time::Instant::now();
        cx.notify();
    }

    /// The backdrop, a little larger than the window so that it can drift.
    fn visual_backdrop(&self, viewport: Size<Pixels>) -> Div {
        const SPARE: f32 = 0.07;
        let (w, h) = (f32::from(viewport.width), f32::from(viewport.height));
        let (x, y) = (self.visual_turn.sin(), self.visual_turn.cos());
        let shown = |picture: std::sync::Arc<RenderImage>, strength: f32| {
            img(ImageSource::Render(picture))
                .absolute()
                .left(px(w * SPARE / 2. * (x - 1.)))
                .top(px(h * SPARE / 2. * (y - 1.)))
                .w(px(w * (1. + SPARE)))
                .h(px(h * (1. + SPARE)))
                .object_fit(ObjectFit::Fill)
                .opacity(strength)
        };
        let done = (self.backdrop_since.elapsed().as_secs_f32() / BACKDROP_FADE.as_secs_f32()).min(1.);
        // The old one stays whole under the new one, or fades to nothing by itself.
        let before = if self.backdrop.is_some() { 1. } else { 1. - done };
        div()
            .absolute()
            .inset_0()
            .overflow_hidden()
            .children(self.backdrop_before.clone().filter(|_| done < 1.).map(|picture| shown(picture, before)))
            .children(self.backdrop.clone().map(|picture| shown(picture, done)))
    }

    /// What `style` needs to know of the last moments.
    fn visual_motion(&self, style: Visualizer) -> Motion {
        match style {
            Visualizer::Halo => Motion::Halo(self.halo_trail.frames().cloned().collect()),
            Visualizer::Ridges => Motion::Ridges {
                past: self.ridge_trail.frames().cloned().collect(),
                part: self.ridge_trail.part(),
                number: self.ridge_trail.taken(),
            },
            Visualizer::Dots => Motion::Beats(self.beats.ages().to_vec()),
            Visualizer::Led => Motion::Peaks(self.peaks.marks()),
            _ => Motion::None,
        }
    }

    /// What `style` is drawn with: colours that flow, or one.
    fn visual_ink(&self, style: Visualizer, p: Palette) -> Ink {
        if self.settings.visual_gradient && has_flow(style) {
            Ink::Flow { colours: self.flow.shown().clone(), drift: self.visual_drift }
        } else if style == Visualizer::Wave {
            Ink::Single(self.accent.shown().first().copied().unwrap_or(p.primary))
        } else {
            Ink::Single(p.primary)
        }
    }

    /// The menu of styles, each with a small picture of itself in the playing
    /// track's colours.
    fn visual_style_menu(&self, p: Palette, cx: &mut Context<Self>) -> AnyElement {
        const PICTURE: (f32, f32) = (148., 84.);
        let sample = drawing::sample_levels(0.);
        // The Wave style draws waveforms, not levels.
        let waves: Vec<f32> = WAVE_LAYERS
            .iter()
            .enumerate()
            .flat_map(|(n, layer)| {
                (0..WAVE_POINTS).map(move |i| {
                    let x = i as f32 / WAVE_POINTS as f32 * std::f32::consts::TAU;
                    let ends = (x / 2.).sin();
                    layer.height * ends * ((x * 3. + n as f32).sin() * 0.7 + (x * 7. + n as f32 * 2.).sin() * 0.3)
                })
            })
            .collect();
        let cards = STYLES.iter().enumerate().map(|(n, (style, label))| {
            let (style, picked) = (*style, *style == self.settings.visualizer);
            let drawing = Drawing {
                style,
                levels: if style == Visualizer::Wave { waves.clone() } else { sample.clone() },
                motion: Motion::sample(style),
                ink: self.visual_ink(style, p),
                turn: 0.4,
                p,
            };
            let radius = PICTURE.1 * 0.84 * drawing.cover_radius();
            let track = self.current().filter(|_| is_ring(style));
            v_flex()
                .id(("visual-style", n))
                .p_2()
                .gap_1p5()
                .items_center()
                .rounded(px(16.))
                .cursor_pointer()
                .map(|d| {
                    if picked {
                        d.bg(p.secondary_container).text_color(p.on_secondary_container)
                    } else {
                        d.hover(|s| s.bg(p.hover()))
                    }
                })
                .on_click(cx.listener(move |this, _, _, cx| this.set_visual(|settings| settings.visualizer = style, cx)))
                .child(
                    div()
                        .relative()
                        .w(px(PICTURE.0))
                        .h(px(PICTURE.1))
                        .rounded(px(10.))
                        .overflow_hidden()
                        .bg(p.surface)
                        .child(
                            canvas(|_, _, _| (), move |bounds, _, window, _| drawing.paint(bounds, window))
                                .absolute()
                                .top(px(PICTURE.1 * 0.08))
                                .bottom(px(PICTURE.1 * 0.08))
                                .left(px(10.))
                                .right(px(10.)),
                        )
                        .children(track.map(|t| {
                            div().absolute().inset_0().flex().items_center().justify_center().child(cover(
                                t.cover.as_ref(),
                                &t.album,
                                px(radius * 2. - 3.),
                                px(radius),
                            ))
                        })),
                )
                .child(div().text_sm().font_weight(FontWeight::MEDIUM).child(*label))
        });
        div()
            .id("visual-style-menu")
            .occlude()
            .p_3()
            .rounded(px(24.))
            .bg(p.surface_container)
            .grid()
            .grid_cols(4)
            .gap_1()
            .children(cards)
            .into_any_element()
    }

    /// The visualiser's options, beside the drawing so that every change
    /// shows at once.
    fn visual_options_panel(&self, p: Palette, cx: &mut Context<Self>) -> AnyElement {
        const PLACES: [(Across, &str); 3] =
            [(Across::Left, "Left"), (Across::Centre, "Centre"), (Across::Right, "Right")];
        const LINES: [(u8, &str); 5] = [(0, "Off"), (1, "1"), (3, "3"), (5, "5"), (7, "7")];
        const AROUND: [(LyricPlace, &str); 4] = [
            (LyricPlace::Left, "Left"),
            (LyricPlace::Right, "Right"),
            (LyricPlace::Above, "Above"),
            (LyricPlace::Below, "Below"),
        ];
        let settings = &self.settings;
        let (layout, style) = (settings.visual_layout, settings.visualizer);
        let ring = is_ring(style);
        let group = |title: &'static str| {
            v_flex()
                .gap_2()
                .child(div().font_family(DISPLAY_FONT).font_weight(FontWeight::MEDIUM).text_color(p.primary).child(title))
        };
        let named = |label: &'static str, control: ButtonGroup| {
            v_flex()
                .gap_1p5()
                .child(div().text_sm().text_color(p.on_surface_variant).child(label))
                .child(control.w_full())
        };
        let switch = |id: &'static str,
                      label: &'static str,
                      on: bool,
                      usable: bool,
                      set: fn(&mut Settings, bool),
                      cx: &mut Context<Self>| {
            h_flex()
                .h(px(36.))
                .gap_4()
                .items_center()
                .justify_between()
                .child(div().text_sm().when(!usable, |d| d.text_color(p.outline)).child(label))
                .child(
                    Switch::new(id).checked(on).disabled(!usable).accessibility_label(label).on_click(cx.listener(
                        move |this, on: &bool, _, cx| {
                            // The lyrics panel lines up afresh when its lines change height.
                            this.lyric_line = None;
                            this.set_visual(|settings| set(settings, *on), cx);
                        },
                    )),
                )
        };

        let place = if ring { layout.ring } else { layout.cover };
        let cover_shows = ring || settings.visual_info;
        let lines = if settings.visual_lyrics { layout.lines() as u8 } else { 0 };
        let cover_group = group("Cover art")
            .child(
                choices("visual-cover-place", &PLACES, place, cover_shows, cx.listener(move |this, place, _, cx| {
                    let place = *place;
                    this.set_visual(
                        |settings| {
                            let layout = &mut settings.visual_layout;
                            *(if ring { &mut layout.ring } else { &mut layout.cover }) = place;
                        },
                        cx,
                    )
                }))
                .w_full(),
            )
            .children((!cover_shows).then(|| {
                div().text_xs().text_color(p.on_surface_variant).child("Turn on track details to see the cover.")
            }));
        let lyric_group = group("Lyrics")
            .child(named(
                "Lines",
                choices("visual-lyric-lines", &LINES, lines, true, cx.listener(|this, lines: &u8, _, cx| {
                    let lines = *lines;
                    this.set_visual(
                        |settings| {
                            settings.visual_lyrics = lines > 0;
                            if lines > 0 {
                                settings.visual_layout.lyric_lines = lines;
                            }
                        },
                        cx,
                    )
                })),
            ))
            .child(named(
                "Position",
                choices(
                    "visual-lyric-place",
                    &AROUND,
                    layout.lyrics,
                    settings.visual_lyrics,
                    cx.listener(|this, place: &LyricPlace, _, cx| {
                        let place = *place;
                        this.set_visual(|settings| settings.visual_layout.lyrics = place, cx)
                    }),
                ),
            ))
            .child(v_flex().child(switch(
                "visual-reading",
                "Romanised reading",
                settings.romanize_lyrics,
                settings.visual_lyrics,
                |settings, on| settings.romanize_lyrics = on,
                cx,
            ))
            .child(
                h_flex()
                    .h(px(36.))
                    .gap_4()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .text_sm()
                            .when(!settings.visual_lyrics, |d| d.text_color(p.outline))
                            .child("English translation"),
                    )
                    .child(
                        Switch::new("visual-translation")
                            .checked(settings.visual_translation)
                            .disabled(!settings.visual_lyrics)
                            .accessibility_label("English translation")
                            .on_click(cx.listener(|this, on: &bool, _, cx| {
                                let on = *on;
                                this.set_visual(|settings| settings.visual_translation = on, cx);
                                // Turning it on fetches English for this song if it isn't there yet.
                                let needs = this.lyric_translations.is_empty()
                                    && this.translation != TranslationState::Working;
                                if on && needs {
                                    this.toggle_translation(false, cx);
                                }
                            })),
                    ),
            ));
        let show_group = group("Show")
            .gap_0()
            .child(switch(
                "visual-info",
                "Track details",
                settings.visual_info,
                true,
                |settings, on| settings.visual_info = on,
                cx,
            ))
            .child(switch(
                "visual-info-pills",
                "Quality as pills",
                settings.visual_info_pills,
                settings.visual_info,
                |settings, on| settings.visual_info_pills = on,
                cx,
            ))
            .child(switch(
                "visual-backdrop",
                "Cover backdrop",
                settings.backdrop(),
                true,
                |settings, on| settings.visual_backdrop = Some(on),
                cx,
            ))
            .child(switch(
                "visual-colours",
                "Flowing colours",
                settings.visual_gradient,
                has_flow(style),
                |settings, on| settings.visual_gradient = on,
                cx,
            ))
            .child(switch(
                "visual-logo",
                "sympHH mark",
                settings.visual_logo,
                true,
                |settings, on| settings.visual_logo = on,
                cx,
            ));

        v_flex()
            .id("visual-options")
            .occlude()
            .flex_none()
            .w(px(VISUAL_PANEL))
            .mt(px(VISUAL_PANEL_MARGIN))
            .mr(px(VISUAL_PANEL_MARGIN))
            .rounded(px(24.))
            .bg(p.surface_container)
            .overflow_hidden()
            .child(
                h_flex()
                    .flex_none()
                    .pl_6()
                    .pr_3()
                    .pt_3()
                    .pb_1()
                    .items_center()
                    .justify_between()
                    .child(div().font_family(DISPLAY_FONT).text_lg().font_weight(FontWeight::MEDIUM).child("Options"))
                    .child(icon_button("close-visual-options", IconName::Close, "Close options (Esc)").on_click(
                        cx.listener(|this, _, _, cx| {
                            this.visual_options = false;
                            this.show_visual_controls(cx);
                            cx.notify();
                        }),
                    )),
            )
            .child(
                v_flex()
                    .id("visual-options-list")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .px_6()
                    .pt_2()
                    .pb_6()
                    .gap_6()
                    .child(cover_group)
                    .child(lyric_group)
                    .child(show_group),
            )
            .into_any_element()
    }

    /// The visualiser, covering the whole window: the drawing, with the track
    /// and the style picker along the bottom.
    fn visualizer_view(&self, window: &Window, p: Palette, cx: &mut Context<Self>) -> impl IntoElement {
        let style = self.settings.visualizer;
        let levels = if style == Visualizer::Wave {
            // Scale each layer to its height; near silence stays near flat
            // instead of being blown up.
            let mut wave = self.wave.clone();
            for ((layer, shown), peak) in WAVE_LAYERS.iter().zip(wave.chunks_mut(WAVE_POINTS)).zip(self.wave_peaks) {
                let scale = layer.height / peak.max(0.01);
                shown.iter_mut().for_each(|value| *value *= scale);
            }
            wave
        } else {
            self.levels.clone()
        };
        let moving = self.playing && !self.loading;
        let track = self.current();
        let fullscreen = window.is_fullscreen();
        // 1.0 while the controls show, fading to 0 over their last 400 ms.
        // They stay for as long as the options or the style menu are open.
        let left = self.visual_controls_until.saturating_duration_since(std::time::Instant::now());
        let options = self.visual_options && !self.visual_locked;
        let styles = self.visual_styles && !self.visual_locked;
        let controls = if options || styles { 1. } else { (left.as_secs_f32() / 0.4).min(1.) };
        if controls > 0. && controls < 1. {
            window.request_animation_frame();
        }

        // The options and the strip of controls take their room first, then the
        // track details, then the lyrics; the drawing gets the rest.
        let viewport = window.viewport_size();
        let layout = self.settings.visual_layout;
        let info = self.settings.visual_info.then(|| track.map(|t| self.visual_info(t, p))).flatten();
        let stage = f32::from(viewport.width) - if options { VISUAL_PANEL + VISUAL_PANEL_MARGIN } else { 0. };
        let middle =
            f32::from(viewport.height) - VISUAL_STRIP - if info.is_some() { self.visual_info_height() } else { 0. };
        let beside = matches!(layout.lyrics, LyricPlace::Left | LyricPlace::Right);
        // The room for lyrics, inside their margins.
        let lyric_room = if beside {
            ((stage * 0.44).clamp(280., 960.) - 48., middle - 64.)
        } else {
            (stage - 96., middle * 0.46)
        };
        let fit = self.visual_lyric_fit(lyric_room);
        let lyric_height = match fit {
            Some(_) if beside => lyric_room.1,
            Some(fit) => fit.height(layout.lines()).max(72.),
            None => 0.,
        };
        let lyrics = fit.and_then(|fit| self.visual_lyrics(fit, (lyric_room.0, lyric_height), window, p));
        let (taken_w, taken_h) = match &lyrics {
            Some(_) if beside => (lyric_room.0 + 48., 0.),
            Some(_) => (0., lyric_height + 16.),
            None => (0., 0.),
        };
        let (w, h) = ((stage - taken_w - 96.).max(120.), (middle - taken_h - 64.).max(120.));
        let drawing = Drawing {
            style,
            levels,
            motion: self.visual_motion(style),
            ink: self.visual_ink(style, p),
            turn: self.visual_turn,
            p,
        };
        let ring = is_ring(style);
        // A ring fills a square, which can stand anywhere along the width.
        let square = w.min(h);
        let radius = square * drawing.cover_radius();
        let frame = if ring {
            div()
                .absolute()
                .size(px(square))
                .top(px((h - square) / 2.))
                .left(px((w - square) / 2. * (1. + self.visual_ring_at)))
        } else {
            div().relative().size_full()
        };
        let drawing = frame
            .child(
                canvas(
                    |_, _, _| (),
                    move |bounds, _, window, _| {
                        drawing.paint(bounds, window);
                        if moving {
                            window.request_animation_frame();
                        }
                    },
                )
                .absolute()
                .inset_0(),
            )
            .when(ring, |d| {
                // The album cover, round, in the middle of the ring.
                let gap = if style == Visualizer::Halo { 0. } else { 20. };
                d.child(div().absolute().inset_0().flex().items_center().justify_center().children(
                    track.map(|t| cover(t.cover.as_ref(), &t.album, px(radius * 2. - gap), px(radius))),
                ))
            });

        let drawing = div().relative().flex_none().w(px(w)).h(px(h)).child(drawing);
        let drawing = div().flex_none().px_12().pt_12().pb_4().child(drawing);
        let lyrics = lyrics.map(|lyrics| match layout.lyrics {
            LyricPlace::Left => div().flex_none().w(px(taken_w)).pl_12().pt_12().pb_4().child(lyrics),
            LyricPlace::Right => div().flex_none().w(px(taken_w)).pr_12().pt_12().pb_4().child(lyrics),
            LyricPlace::Above => div().flex_none().w_full().px_12().pt_4().child(lyrics),
            LyricPlace::Below => div().flex_none().w_full().px_12().pb_4().child(lyrics),
        });
        let body = div().flex().flex_1().min_h_0().overflow_hidden().map(|d| match layout.lyrics {
            LyricPlace::Left => d.flex_row().children(lyrics).child(drawing),
            LyricPlace::Right => d.flex_row().child(drawing).children(lyrics),
            LyricPlace::Above => d.flex_col().children(lyrics).child(drawing),
            LyricPlace::Below => d.flex_col().child(drawing).children(lyrics),
        });
        let panel = options.then(|| self.visual_options_panel(p, cx));

        // The buttons at the right end of the strip.
        let undo = self.visual_undo.is_some();
        let buttons = h_flex()
            .w(px(320.))
            .gap_1()
            .justify_end()
            .child(
                icon_button("visual-options-button", Lucide::SlidersHorizontal, "Options").selected(options).on_click(
                    cx.listener(|this, _, _, cx| {
                        this.visual_options = !this.visual_options;
                        // There isn't room for both in a small window.
                        this.visual_styles = false;
                        this.show_visual_controls(cx);
                        cx.notify();
                    }),
                ),
            )
            .child(
                icon_button(
                    "visual-reset",
                    if undo { Lucide::Undo2 } else { Lucide::RotateCcw },
                    if undo { "Undo the reset" } else { "Reset the cover and lyrics layout" },
                )
                .disabled(!undo && self.settings.visual_layout_is_default())
                .on_click(cx.listener(|this, _, _, cx| this.reset_visual_layout(cx))),
            )
            .child(icon_button("visual-lock", Lucide::LockOpen, "Lock: hide the controls until you unlock").on_click(
                cx.listener(|this, _, _, cx| {
                    this.visual_locked = true;
                    this.visual_options = false;
                    this.visual_styles = false;
                    // Shows for a moment how to unlock it again.
                    this.show_visual_controls(cx);
                    cx.notify();
                }),
            ))
            .child(
                icon_button(
                    "close-visualizer",
                    IconName::Close,
                    if fullscreen { "Close visualiser (Esc leaves fullscreen)" } else { "Close visualiser (Esc)" },
                )
                .on_click(cx.listener(|this, _, _, cx| this.close_visualizer(cx))),
            );
        let name = STYLES.iter().find(|(s, _)| *s == style).map_or("", |(_, name)| name);
        let picker = h_flex()
            .gap_1()
            .items_center()
            .child(
                icon_button("visual-style-before", IconName::ChevronLeft, "Previous style")
                    .on_click(cx.listener(|this, _, _, cx| this.step_style(-1, cx))),
            )
            .child(
                Button::new("visual-style-button")
                    .outline()
                    .rounded(ButtonRounded::Size(px(20.)))
                    .icon(Icon::new(Lucide::LayoutGrid))
                    .label(name)
                    .min_w(px(148.))
                    .selected(styles)
                    .tooltip("All styles")
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.visual_styles = !this.visual_styles;
                        this.visual_options = false;
                        this.show_visual_controls(cx);
                        cx.notify();
                    })),
            )
            .child(
                icon_button("visual-style-after", IconName::ChevronRight, "Next style")
                    .on_click(cx.listener(|this, _, _, cx| this.step_style(1, cx))),
            );
        let menu = styles.then(|| {
            div()
                .absolute()
                .left_0()
                .right_0()
                .bottom(px(VISUAL_STRIP))
                .flex()
                .justify_center()
                .child(self.visual_style_menu(p, cx))
        });

        v_flex()
            .id("visualizer")
            .absolute()
            .inset_0()
            .occlude()
            .bg(p.surface)
            .text_color(p.on_surface)
            // A click anywhere brings the controls back.
            .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| this.show_visual_controls(cx)))
            .child(self.visual_backdrop(viewport))
            .child(
                h_flex()
                    .id("visual-stage")
                    .flex_1()
                    .min_h_0()
                    .items_stretch()
                    // A click beside the style menu closes it.
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _, _, cx| {
                            if std::mem::take(&mut this.visual_styles) {
                                cx.notify();
                            }
                        }),
                    )
                    .child(v_flex().w(px(stage)).flex_none().h_full().children(info).child(body))
                    .children(panel),
            )
            .child(
                // The strip's area always takes its space and listens for the
                // pointer; the controls inside come and go.
                div()
                    .id("visual-controls")
                    .flex_none()
                    .h(px(VISUAL_STRIP))
                    .on_mouse_move(cx.listener(|this, _, _, cx| this.show_visual_controls(cx)))
                    .relative()
                    // The symphh mark keeps the corner while the controls are
                    // away, fading out as they come back.
                    .children((self.settings.visual_logo && controls < 1.).then(|| {
                        h_flex()
                            .absolute()
                            .inset_0()
                            .px_8()
                            .gap_3()
                            .items_center()
                            .opacity(1. - controls)
                            .child(logo(px(36.), p))
                            .child(
                                div()
                                    .font_family(DISPLAY_FONT)
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(p.on_surface_variant)
                                    .child("sympHH"),
                            )
                    }))
                    // Locked, there is only the way out, away from the lock button.
                    .children((controls > 0. && self.visual_locked).then(|| {
                        h_flex().size_full().items_center().justify_center().opacity(controls).child(
                            Button::new("visual-unlock")
                                .outline()
                                .rounded(ButtonRounded::Size(px(20.)))
                                .icon(Icon::new(Lucide::Lock))
                                .label("Unlock controls")
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.visual_locked = false;
                                    this.show_visual_controls(cx);
                                    cx.notify();
                                })),
                        )
                    }))
                    .children((controls > 0. && !self.visual_locked).then(|| {
                        h_flex()
                            .size_full()
                            .px_8()
                            .gap_6()
                            .items_center()
                            .justify_between()
                            .opacity(controls)
                            .child(h_flex().w(px(320.)).gap_3().items_center().children(
                                track.map(|t| {
                                    h_flex()
                                        .gap_3()
                                        .items_center()
                                        .min_w_0()
                                        .child(cover(t.cover.as_ref(), &t.album, px(48.), px(10.)))
                                        .child(
                                            v_flex()
                                                .min_w_0()
                                                .child(
                                                    div()
                                                        .text_sm()
                                                        .font_weight(FontWeight::MEDIUM)
                                                        .truncate()
                                                        .child(t.title.clone()),
                                                )
                                                .child(
                                                    div()
                                                        .text_xs()
                                                        .text_color(p.on_surface_variant)
                                                        .truncate()
                                                        .child(t.artist.clone()),
                                                ),
                                        )
                                }),
                            ))
                            .child(picker)
                            // As wide as the track on the left, so the styles stay in the middle.
                            .child(buttons)
                    })),
            )
            .children(menu)
    }

    /// Settings > About: what this is, and thanks to everything it stands on.
    fn about_tab(&self, p: Palette, _cx: &mut Context<Self>) -> AnyElement {
        let card = |title: &'static str| {
            v_flex()
                .p_5()
                .gap_4()
                .rounded(px(16.))
                .bg(p.surface_container_low)
                .child(div().font_family(DISPLAY_FONT).text_lg().font_weight(FontWeight::MEDIUM).child(title))
        };
        // One thank-you: a name that opens its site, and what sympHH owes it.
        let thanks = |n: usize, group: &'static str, (name, what, url): (&'static str, &'static str, &'static str)| {
            h_flex()
                .gap_6()
                .items_start()
                .child(
                    div()
                        .id((group, n))
                        .w(px(200.))
                        .flex_none()
                        .text_color(p.primary)
                        .cursor_pointer()
                        .hover(|s| s.underline())
                        .on_click(move |_, _, cx| cx.open_url(url))
                        .child(name),
                )
                .child(div().flex_1().min_w_0().text_sm().text_color(p.on_surface_variant).child(what))
        };
        let group = |title: &'static str, id: &'static str, rows: &[(&'static str, &'static str, &'static str)]| {
            card(title).children(rows.iter().enumerate().map(|(n, row)| thanks(n, id, *row)))
        };
        v_flex()
            .gap_4()
            .child(
                card("sympHH")
                    .child(
                        h_flex()
                            .gap_4()
                            .items_center()
                            .child(logo(px(56.), p))
                            .child(
                                v_flex()
                                    .flex_1()
                                    .min_w_0()
                                    .child(div().child(format!("Version {}", crate::update::CURRENT)))
                                    .child(div().text_sm().text_color(p.on_surface_variant).child(
                                        "A music player for local folders, Navidrome and other Subsonic servers, \
                                         and Jellyfin. Free software under the GNU General Public License, version 3.",
                                    )),
                            ),
                    )
                    .child(h_flex().child(
                        Button::new("about-source")
                            .outline()
                            .rounded(ButtonRounded::Size(px(20.)))
                            .label("Source code and releases")
                            .on_click(|_, _, cx| cx.open_url("https://github.com/symphh-rs/symphh-player")),
                    )),
            )
            .child(group("Thanks to the free services", "thanks-service", &ABOUT_SERVICES))
            .child(group("Built with", "thanks-built", &ABOUT_BUILT_WITH))
            .child(group("Inspired by", "thanks-inspired", &ABOUT_INSPIRED_BY))
            .into_any_element()
    }

    /// The Add to playlist dialog: pick a playlist, or name a new one.
    fn playlist_picker(&self, tracks: &[TrackKey], p: Palette, cx: &mut Context<Self>) -> impl IntoElement {
        let what = match tracks {
            [one] => self.library.by_key.get(one).map(|&i| self.library.tracks[i].title.clone()).unwrap_or_default(),
            many => plural(many.len(), "track"),
        };
        let rows: Vec<_> = self
            .collections
            .playlists
            .iter()
            .enumerate()
            .map(|(n, list)| {
                let id = list.id.clone();
                h_flex()
                    .id(("pick-playlist", n))
                    .h(px(52.))
                    .flex_none()
                    .px_3()
                    .gap_3()
                    .items_center()
                    .rounded(px(12.))
                    .cursor_pointer()
                    .hover(|s| s.bg(p.hover()))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        if let Some(tracks) = this.adding.take() {
                            this.add_to_playlist(&id, tracks, cx);
                        }
                        this.focus.focus(window, cx);
                        cx.notify();
                    }))
                    .child(Icon::new(Lucide::ListMusic).text_color(p.on_surface_variant))
                    .child(div().flex_1().min_w_0().truncate().child(list.name.clone()))
                    .child(
                        div().flex_none().text_sm().text_color(p.on_surface_variant).child(plural(list.tracks.len(), "track")),
                    )
            })
            .collect();
        div()
            .id("picker-scrim")
            .absolute()
            .inset_0()
            .occlude()
            .flex()
            .items_center()
            .justify_center()
            .bg(gpui_kit::black().opacity(0.5))
            .on_click(cx.listener(|this, _, window, cx| {
                this.adding = None;
                this.focus.focus(window, cx);
                cx.notify();
            }))
            .child(
                v_flex()
                    .id("picker-card")
                    .w(px(440.))
                    .max_h(px(560.))
                    .p_6()
                    .gap_4()
                    .rounded(px(28.))
                    .bg(p.surface_container_high)
                    .on_click(|_, _, cx| cx.stop_propagation())
                    .child(
                        v_flex()
                            .gap_1()
                            .child(div().font_family(DISPLAY_FONT).text_size(px(24.)).child("Add to playlist"))
                            .child(div().text_sm().text_color(p.on_surface_variant).truncate().child(what)),
                    )
                    .when(!rows.is_empty(), |card| {
                        card.child(
                            v_flex().id("picker-list").flex_1().min_h_0().overflow_y_scrollbar().children(rows),
                        )
                    })
                    .child(
                        h_flex()
                            .gap_3()
                            .items_end()
                            .child(
                                v_flex()
                                    .flex_1()
                                    .gap_1()
                                    .child(div().text_xs().text_color(p.on_surface_variant).child("New playlist"))
                                    .child(Input::new(&self.new_playlist)),
                            )
                            .child(
                                Button::new("create-and-add")
                                    .primary()
                                    .rounded(ButtonRounded::Size(px(20.)))
                                    .label("Create and add")
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        // No empty playlist for tracks that have left the library.
                                        if this.adding.as_ref().is_some_and(|t| held_tracks(&this.library, t).is_empty()) {
                                            this.adding = None;
                                            this.focus.focus(window, cx);
                                            cx.notify();
                                            return;
                                        }
                                        // Needs a name; stays open until there is one.
                                        if let Some(id) = this.create_playlist(window, cx) {
                                            if let Some(tracks) = this.adding.take() {
                                                this.add_to_playlist(&id, tracks, cx);
                                            }
                                        }
                                    })),
                            ),
                    ),
            )
    }

    /// The Ctrl+/ overlay listing every shortcut. Click outside or press Escape to close.
    fn shortcuts_overlay(&self, p: Palette, cx: &mut Context<Self>) -> impl IntoElement {
        let half = SHORTCUTS.len().div_ceil(2);
        let column = |rows: &[(&'static str, &'static str)]| {
            v_flex().flex_1().gap_3().children(rows.iter().map(|(keys, what)| {
                h_flex()
                    .gap_4()
                    .justify_between()
                    .items_center()
                    .child(div().text_sm().child(*what))
                    .children(Keystroke::parse(keys).ok().map(Kbd::new))
            }))
        };
        div()
            .id("shortcuts-scrim")
            .absolute()
            .inset_0()
            .occlude()
            .flex()
            .items_center()
            .justify_center()
            .bg(gpui_kit::black().opacity(0.5))
            .on_click(cx.listener(|this, _, _, cx| {
                this.show_shortcuts = false;
                cx.notify();
            }))
            .child(
                v_flex()
                    .id("shortcuts-card")
                    .w(px(680.))
                    .p_6()
                    .gap_5()
                    .rounded(px(28.))
                    .bg(p.surface_container_high)
                    .on_click(|_, _, cx| cx.stop_propagation())
                    .child(div().font_family(DISPLAY_FONT).text_size(px(24.)).child("Keyboard shortcuts"))
                    .child(
                        h_flex()
                            .gap_8()
                            .items_start()
                            .child(column(&SHORTCUTS[..half]))
                            .child(column(&SHORTCUTS[half..])),
                    ),
            )
            .with_animation(
                "shortcuts-in",
                Animation::new(Duration::from_millis(140)).with_easing(ease_in_out),
                |scrim, t| scrim.opacity(t),
            )
    }

    fn settings_page(&self, p: Palette, cx: &mut Context<Self>) -> AnyElement {
        let tab = self.settings_tab;
        let theme = match self.settings.theme {
            ThemeChoice::System => 0,
            ThemeChoice::Light => 1,
            ThemeChoice::Dark => 2,
            ThemeChoice::Black => 3,
        };
        let card = |title: &'static str| {
            v_flex()
                .p_5()
                .gap_5()
                .rounded(px(16.))
                .bg(p.surface_container_low)
                .child(div().font_family(DISPLAY_FONT).text_lg().font_weight(FontWeight::MEDIUM).child(title))
        };
        scroll_page("settings", &self.page_scroll)
            .child(
                v_flex().gap_4().child(headline("Settings")).child(h_flex().child(segmented(
                    "settings-tab",
                    &["Appearance", "Playback", "Lyrics", "Library", "Shortcuts", "About"],
                    tab,
                    cx.listener(|this, picked: &Vec<usize>, _, cx| {
                        this.settings_tab = picked.first().copied().unwrap_or(0);
                        cx.notify();
                    }),
                ))),
            )
            .children((tab == 1).then(|| self.playback_tab(p, cx)))
            .children((tab == 0).then(|| {
                card("Appearance")
                    .child(setting_row(
                        "Theme",
                        "System follows your desktop. Black is dark with true-black surfaces, for OLED screens.",
                        segmented(
                            "theme",
                            &["System", "Light", "Dark", "Black"],
                            theme,
                            cx.listener(|this, picked: &Vec<usize>, window, cx| {
                                this.settings.theme = match picked.first() {
                                    Some(1) => ThemeChoice::Light,
                                    Some(2) => ThemeChoice::Dark,
                                    Some(3) => ThemeChoice::Black,
                                    _ => ThemeChoice::System,
                                };
                                this.save_settings();
                                // Black changes surface colours, so the scheme is rebuilt.
                                let _ = window;
                                this.recolor(cx);
                                cx.notify();
                            }),
                        ),
                        p,
                    ))
                    .child(setting_row(
                        "Colour from cover art",
                        "Tint the app to match the playing album. Off uses the palette below.",
                        Switch::new("cover-color")
                            .checked(self.settings.cover_color)
                            .accessibility_label("Colour from cover art")
                            .on_click(cx.listener(|this, on: &bool, _, cx| {
                                this.settings.cover_color = *on;
                                this.save_settings();
                                this.recolor(cx);
                                cx.notify();
                            })),
                        p,
                    ))
                    .child(setting_row(
                        "Palette",
                        "Used when colour from cover art is off, or a track has no cover.",
                        h_flex().gap_2().children(material::PALETTES.iter().enumerate().map(|(i, (name, seed))| {
                            let (seed, selected) = (*seed, self.settings.palette == *seed);
                            div()
                                .id(("palette", i))
                                .size(px(32.))
                                .flex()
                                .items_center()
                                .justify_center()
                                .rounded_full()
                                .bg(rgb(seed))
                                .cursor_pointer()
                                .when(selected, |d| {
                                    d.border_2()
                                        .border_color(p.on_surface)
                                        .child(Icon::new(IconName::Check).small().text_color(gpui_kit::white()))
                                })
                                .tooltip(move |window, cx| gpui_kit::component::tooltip::Tooltip::new(*name).build(window, cx))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.settings.palette = seed;
                                    this.save_settings();
                                    this.recolor(cx);
                                }))
                        })),
                        p,
                    ))
                    .child(setting_row(
                        "Colour style",
                        "How strongly the colour shows: from calm to bold, or no colour at all.",
                        segmented(
                            "color-style",
                            &["Tonal", "Vibrant", "Expressive", "Faithful", "Mono"],
                            match self.settings.color_style {
                                ColorStyle::Tonal => 0,
                                ColorStyle::Vibrant => 1,
                                ColorStyle::Expressive => 2,
                                ColorStyle::Faithful => 3,
                                ColorStyle::Mono => 4,
                            },
                            cx.listener(|this, picked: &Vec<usize>, _, cx| {
                                this.settings.color_style = match picked.first() {
                                    Some(1) => ColorStyle::Vibrant,
                                    Some(2) => ColorStyle::Expressive,
                                    Some(3) => ColorStyle::Faithful,
                                    Some(4) => ColorStyle::Mono,
                                    _ => ColorStyle::Tonal,
                                };
                                this.save_settings();
                                this.recolor(cx);
                            }),
                        ),
                        p,
                    ))
                    .child(setting_row(
                        "Wavy progress bar",
                        "On the now-playing page, the played part ripples while music plays.",
                        Switch::new("wavy-seek-setting")
                            .checked(self.settings.wavy_seek)
                            .accessibility_label("Wavy progress bar")
                            .on_click(cx.listener(|this, on: &bool, _, cx| {
                                this.settings.wavy_seek = *on;
                                this.save_settings();
                                cx.notify();
                            })),
                        p,
                    ))
                    .child(setting_row(
                        "Animate progress bar",
                        "The cover's colours flow along the bar while music plays. Off, they stand still.",
                        Switch::new("animate-progress-setting")
                            .checked(self.settings.animate_progress)
                            .accessibility_label("Animate progress bar")
                            .on_click(cx.listener(|this, on: &bool, _, cx| {
                                this.settings.animate_progress = *on;
                                this.save_settings();
                                cx.notify();
                            })),
                        p,
                    ))
                    .child(setting_row(
                        "Visualiser colours",
                        "Colours from the cover that flow through the drawing, or the theme's one colour.",
                        segmented(
                            "visual-colours",
                            &["Gradient", "Single colour"],
                            if self.settings.visual_gradient { 0 } else { 1 },
                            cx.listener(|this, picked: &Vec<usize>, _, cx| {
                                this.settings.visual_gradient = picked.first() != Some(&1);
                                this.save_settings();
                                cx.notify();
                            }),
                        ),
                        p,
                    ))
            }))
            .children((tab == 2).then(|| {
                card("Lyrics")
                    .child(setting_row(
                        "Text size",
                        "How large lyrics are on the now-playing page.",
                        segmented(
                            "lyrics-size",
                            &["Small", "Medium", "Large", "Huge"],
                            match self.settings.lyrics_size {
                                LyricsSize::Small => 0,
                                LyricsSize::Medium => 1,
                                LyricsSize::Large => 2,
                                LyricsSize::Huge => 3,
                            },
                            cx.listener(|this, picked: &Vec<usize>, _, cx| {
                                this.settings.lyrics_size = match picked.first() {
                                    Some(0) => LyricsSize::Small,
                                    Some(2) => LyricsSize::Large,
                                    Some(3) => LyricsSize::Huge,
                                    _ => LyricsSize::Medium,
                                };
                                this.save_settings();
                                // Line positions change with the size: find the current line again.
                                this.lyric_line = None;
                                cx.notify();
                            }),
                        ),
                        p,
                    ))
                    .child(setting_row(
                        "Fade at the edges",
                        "Lyrics dissolve at the top and bottom of their panel instead of being cut off.",
                        Switch::new("lyrics-fade")
                            .checked(self.settings.lyrics_fade)
                            .accessibility_label("Fade lyrics at the edges")
                            .on_click(cx.listener(|this, on: &bool, _, cx| {
                                this.settings.lyrics_fade = *on;
                                this.save_settings();
                                cx.notify();
                            })),
                        p,
                    ))
                    .child(setting_row(
                        "Furigana over kanji",
                        "In Japanese lyrics, prints each kanji's reading in small kana above it.",
                        Switch::new("furigana")
                            .checked(self.settings.furigana)
                            .accessibility_label("Furigana over kanji")
                            .on_click(cx.listener(|this, on: &bool, _, cx| {
                                this.settings.furigana = *on;
                                this.save_settings();
                                this.lyric_line = None;
                                cx.notify();
                            })),
                        p,
                    ))
                    .child(setting_row(
                        "Romanise Chinese, Japanese and Korean",
                        "Shows how each line is pronounced, in Latin letters, under the original.",
                        Switch::new("romanize")
                            .checked(self.settings.romanize_lyrics)
                            .accessibility_label("Romanise Chinese, Japanese and Korean lyrics")
                            .on_click(cx.listener(|this, on: &bool, _, cx| {
                                this.settings.romanize_lyrics = *on;
                                this.save_settings();
                                this.lyric_line = None;
                                cx.notify();
                            })),
                        p,
                    ))
            }))
            .children((tab == 3).then(|| {
                card("Library")
                    .child(setting_row(
                        "Fetch missing lyrics and covers",
                        "Looks them up online (lrclib.net, Apple, MusicBrainz) when a track's source has none. \
                         Sends only the title, artist and album.",
                        Switch::new("auto-fetch")
                            .checked(self.settings.auto_fetch)
                            .accessibility_label("Fetch missing lyrics and covers")
                            .on_click(cx.listener(|this, on: &bool, _, cx| {
                                this.settings.auto_fetch = *on;
                                this.save_settings();
                                this.lyrics = Lyrics::Unloaded;
                                this.fetch_online_covers(cx);
                                cx.notify();
                            })),
                        p,
                    ))
                    .child(setting_row(
                        "Keep played songs on disk",
                        "Off: a song from a server is held in memory while it plays, with the next one \
                         beside it when both fit in 256 MB, and is gone afterwards. On: songs are saved \
                         to a cache on this computer, use almost no memory, and play again without \
                         downloading.",
                        Switch::new("song-cache")
                            .checked(self.settings.song_cache)
                            .accessibility_label("Keep played songs on disk")
                            .on_click(cx.listener(|this, on: &bool, _, cx| {
                                this.settings.song_cache = *on;
                                this.save_settings();
                                cx.notify();
                            })),
                        p,
                    ))
                    .child(setting_row(
                        "Song cache size",
                        "When the cache is full, the songs played longest ago are removed.",
                        h_flex()
                            .gap_3()
                            .items_center()
                            .when(!self.settings.song_cache, |d| d.opacity(0.5))
                            .child(
                                v_flex()
                                    .w(px(120.))
                                    .items_end()
                                    .child(div().text_sm().child(megabytes(self.settings.song_cache_mb as u64)))
                                    .child(div().text_xs().text_color(p.on_surface_variant).child(format!(
                                        "{} used",
                                        megabytes(sources::song_cache_used() / (1024 * 1024))
                                    ))),
                            )
                            .child(
                                div()
                                    .w(px(200.))
                                    .child(Slider::new(&self.song_cache_slider).accessibility_label("Song cache size")),
                            )
                            .child(
                                Button::new("clear-song-cache")
                                    .ghost()
                                    .rounded(ButtonRounded::Size(px(20.)))
                                    .label("Clear")
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        sources::shrink_song_cache(0, &this.songs_in_use());
                                        cx.notify();
                                    })),
                            ),
                        p,
                    ))
                    .child(setting_row(
                        "Update automatically",
                        "Looks for a newer release on GitHub when sympHH starts, downloads it, and \
                         installs it the next time sympHH starts.",
                        Switch::new("auto-update")
                            .checked(self.settings.auto_update)
                            .accessibility_label("Update automatically")
                            .on_click(cx.listener(|this, on: &bool, _, cx| {
                                this.settings.auto_update = *on;
                                this.save_settings();
                                if *on {
                                    this.check_for_update(cx);
                                }
                                cx.notify();
                            })),
                        p,
                    ))
                    .child(
                        h_flex()
                            .gap_6()
                            .items_center()
                            .justify_between()
                            .child(
                                v_flex()
                                    .flex_1()
                                    .min_w_0()
                                    .child(div().child(format!("sympHH {}", crate::update::CURRENT)))
                                    .child(div().text_xs().text_color(p.on_surface_variant).child(match &self.update {
                                        UpdateState::Idle => "Not checked for updates yet.".to_string(),
                                        UpdateState::Checking => "Looking for a newer version…".to_string(),
                                        UpdateState::UpToDate => "This is the newest version.".to_string(),
                                        UpdateState::Downloading(v) => format!("Downloading {v}…"),
                                        UpdateState::Ready(v) => {
                                            format!("{v} is downloaded and will be installed when sympHH next starts.")
                                        }
                                        UpdateState::Available(v) => format!(
                                            "{v} is available. This copy can't update itself; get it from the download page."
                                        ),
                                        UpdateState::Failed(why) => format!("Could not update: {why}"),
                                    })),
                            )
                            .child(
                                Button::new("check-updates")
                                    .outline()
                                    .rounded(ButtonRounded::Size(px(20.)))
                                    .label(if matches!(self.update, UpdateState::Ready(_)) {
                                        "Restart to update"
                                    } else {
                                        "Check now"
                                    })
                                    .disabled(matches!(
                                        self.update,
                                        UpdateState::Checking | UpdateState::Downloading(_)
                                    ))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        if matches!(this.update, UpdateState::Ready(_)) {
                                            this.restart_to_update(cx);
                                        } else {
                                            this.check_for_update(cx);
                                        }
                                    })),
                            ),
                    )
                    .child(setting_row(
                    "Show albums as",
                    "Also switchable from the Albums page.",
                    segmented(
                        "albums-as",
                        &["Grid", "List"],
                        if self.settings.albums_grid { 0 } else { 1 },
                        cx.listener(|this, picked: &Vec<usize>, _, cx| {
                            this.settings.albums_grid = picked.first() != Some(&1);
                            this.save_settings();
                            cx.notify();
                        }),
                    ),
                    p,
                ))
            }))
            .children((tab == 5).then(|| self.about_tab(p, cx)))
            .children((tab == 4).then(|| {
                card("Keyboard shortcuts").child(v_flex().gap_3().children(SHORTCUTS.iter().map(|(keys, what)| {
                    h_flex()
                        .justify_between()
                        .items_center()
                        .child(div().child(*what))
                        .children(Keystroke::parse(keys).ok().map(Kbd::new))
                })))
            }))
            .children((tab == 4).then(|| {
                div()
                    .text_sm()
                    .text_color(p.on_surface_variant)
                    .child("Right-click a track, album, artist or queued track for more actions.")
            }))
            .into_any_element()
    }

    fn home_page(&self, p: Palette, cx: &mut Context<Self>) -> AnyElement {
        let lib = &self.library;
        let recent_albums: Vec<usize> = lib.recent_albums.iter().copied().take(12).collect();
        let recent_tracks: Vec<usize> = lib.recent_tracks.iter().copied().take(30).collect();
        let album_cards: Vec<_> = recent_albums.into_iter().map(|i| self.album_card(i, p, cx)).collect();
        let track_rows: Vec<_> = recent_tracks
            .iter()
            .enumerate()
            .map(|(n, &i)| {
                let queue = recent_tracks.clone();
                let row = self
                    .track_row(("new", n), i, None, p)
                    .on_click(cx.listener(move |this, _, window, cx| this.play(queue.clone(), n, window, cx)));
                self.track_menu(row, i, cx)
            })
            .collect();
        scroll_page("home", &self.page_scroll)
            .child(
                v_flex().gap_1().child(headline("Home")).child(
                    div().text_sm().text_color(p.on_surface_variant).child(format!(
                        "{} · {} · {}",
                        plural(self.enabled_sources().count(), "source"),
                        plural(lib.albums.len(), "album"),
                        plural(lib.tracks.len(), "track"),
                    )),
                ),
            )
            .child(section(
                "Recently added",
                h_flex()
                    .id("recent-albums")
                    .w_full()
                    .gap_2()
                    .track_scroll(&self.recent_scroll)
                    .overflow_x_scroll()
                    .children(album_cards),
            ))
            .child(section("New tracks", v_flex().children(track_rows)))
            .into_any_element()
    }

    fn album_card(&self, index: usize, p: Palette, cx: &mut Context<Self>) -> AnyElement {
        let row = self.album_card_plain(index, p, cx);
        self.album_menu(row, index, cx)
    }

    fn album_card_plain(&self, index: usize, p: Palette, cx: &mut Context<Self>) -> Stateful<Div> {
        let album = &self.library.albums[index];
        let view = View::Album { artist: album.artist.clone(), title: album.title.clone() };
        v_flex()
            .id(("album-card", index))
            .flex_none()
            .w(px(184.))
            .p_2()
            .gap_2()
            .rounded(px(20.))
            .cursor_pointer()
            .hover(|s| s.bg(p.hover()))
            .on_click(cx.listener(move |this, _, window, cx| this.go(view.clone(), window, cx)))
            .child(cover(album.cover.as_ref(), &album.title, px(168.), px(16.)))
            .child(
                v_flex()
                    .px_1()
                    .child(div().text_sm().font_weight(FontWeight::MEDIUM).truncate().child(album.title.clone()))
                    .child(div().text_xs().text_color(p.on_surface_variant).truncate().child(album.artist.clone())),
            )
    }

    /// One track line. `number` replaces the cover with a track number.
    fn track_row(&self, id: impl Into<ElementId>, index: usize, number: Option<u32>, p: Palette) -> Stateful<Div> {
        let track = &self.library.tracks[index];
        let current = self.is_current(track);
        let source = self.source(&track.source_id).map(|s| s.label()).unwrap_or("");
        h_flex()
            .id(id)
            .h(ROW)
            .w_full()
            .flex_none()
            .px_3()
            .gap_4()
            .items_center()
            .rounded(px(12.))
            .cursor_pointer()
            .when(current, |d| d.bg(p.secondary_container))
            .when(!current, |d| d.hover(|s| s.bg(p.hover())))
            .child(match number {
                Some(n) => div()
                    .w(px(40.))
                    .flex_none()
                    .text_sm()
                    .text_center()
                    .text_color(p.on_surface_variant)
                    .child(if n == 0 { "–".to_string() } else { n.to_string() })
                    .into_any_element(),
                None => cover(self.library.cover_of(index), &track.album, px(40.), px(8.)),
            })
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .text_sm()
                            .font_weight(FontWeight::MEDIUM)
                            .truncate()
                            .when(current, |d| d.text_color(p.primary))
                            .child(track.title.clone()),
                    )
                    .child(div().text_xs().text_color(p.on_surface_variant).truncate().child(track.artist.clone())),
            )
            .when(number.is_none(), |row| {
                row.child(
                    div()
                        .w(px(200.))
                        .flex_none()
                        .text_sm()
                        .text_color(p.on_surface_variant)
                        .truncate()
                        .child(track.album.clone()),
                )
            })
            .child(
                div().w(px(20.)).flex_none().children(
                    self.is_liked(&track.key()).then(|| Icon::new(IconName::Heart).small().text_color(p.primary)),
                ),
            )
            .child(h_flex().w(px(88.)).flex_none().child(chip(source, p)))
            .child(
                div()
                    .w(px(52.))
                    .flex_none()
                    .text_sm()
                    .text_right()
                    .text_color(p.on_surface_variant)
                    .child(if track.secs == 0 { "–".to_string() } else { format_time(track.secs) }),
            )
    }

    /// Every track in the library.
    fn tracks_page(&self, p: Palette, cx: &mut Context<Self>) -> AnyElement {
        let count = self.track_view.len();
        let list = uniform_list(
            "all-tracks",
            count,
            cx.processor(move |this, range: Range<usize>, _, cx| {
                let p = cx.m3();
                range
                    .map(|n| {
                        let index = this.track_view[n];
                        let row = this.track_row(("all-track", n), index, None, p).on_click(cx.listener(
                            move |this, _, window, cx| this.play(this.track_view.clone(), n, window, cx),
                        ));
                        this.track_menu(row, index, cx)
                    })
                    .collect::<Vec<_>>()
            }),
        );
        let shell = cx.entity().downgrade();
        let pill = |id: &'static str| Button::new(id).rounded(ButtonRounded::Size(px(20.))).disabled(count == 0);
        let actions = h_flex()
            .flex_none()
            .px_8()
            .pb_4()
            .gap_2()
            .child(
                pill("play-all").primary().icon(Icon::new(IconName::Play)).label("Play all").on_click(cx.listener(
                    |this, _, window, cx| {
                        this.shuffle = false;
                        this.play(this.track_view.clone(), 0, window, cx)
                    },
                )),
            )
            .child(pill("shuffle-all").icon(Icon::new(Lucide::Shuffle)).label("Shuffle all").on_click(cx.listener(
                |this, _, window, cx| this.shuffle_all(this.track_view.clone(), window, cx),
            )))
            .child(pill("add-all").icon(Icon::new(Lucide::ListStart)).label("Add all").dropdown_menu(
                move |menu, _, _| {
                    menu.item(menu_item(
                        &shell,
                        "Play next",
                        Rc::new(|this, w, cx| this.enqueue_rest(this.track_view.clone(), true, w, cx)),
                    ))
                    .item(menu_item(
                        &shell,
                        "Add to end of queue",
                        Rc::new(|this, w, cx| this.enqueue_rest(this.track_view.clone(), false, w, cx)),
                    ))
                },
            ));
        list_page()
            .child(
                h_flex()
                    .flex_none()
                    .px_8()
                    .pt_8()
                    .pb_3()
                    .gap_4()
                    .items_end()
                    .justify_between()
                    .child(
                        v_flex().gap_1().child(headline("Tracks")).child(
                            div().text_sm().text_color(p.on_surface_variant).child(plural(count, "track")),
                        ),
                    )
                    .child(segmented(
                        "track-sort",
                        &["Title", "Artist", "Recently added"],
                        match self.track_sort {
                            TrackSort::Title => 0,
                            TrackSort::Artist => 1,
                            TrackSort::Added => 2,
                        },
                        cx.listener(|this, picked: &Vec<usize>, _, cx| {
                            this.track_sort = match picked.first() {
                                Some(1) => TrackSort::Artist,
                                Some(2) => TrackSort::Added,
                                _ => TrackSort::Title,
                            };
                            this.refresh_track_view();
                            cx.notify();
                        }),
                    )),
            )
            .child(actions)
            .child(scrolling_list(list, &self.tracks_scroll))
            .into_any_element()
    }

    /// Liked songs first, then the user's playlists, with a way to make one,
    /// then those each server keeps.
    fn playlists_page(&self, p: Palette, cx: &mut Context<Self>) -> AnyElement {
        let entry = |id: ElementId,
                     icon: Icon,
                     name: String,
                     mark: Option<&'static str>,
                     count: usize,
                     view: View,
                     cx: &mut Context<Self>| {
            h_flex()
                .id(id)
                .h(px(72.))
                .px_4()
                .gap_4()
                .items_center()
                .rounded(px(16.))
                .bg(p.surface_container_low)
                .cursor_pointer()
                .hover(|s| s.bg(p.surface_container_high))
                .on_click(cx.listener(move |this, _, window, cx| this.go(view.clone(), window, cx)))
                .child(
                    div()
                        .size(px(44.))
                        .flex()
                        .flex_none()
                        .items_center()
                        .justify_center()
                        .rounded(px(12.))
                        .bg(p.secondary_container)
                        .child(icon.text_color(p.on_secondary_container)),
                )
                .child(div().flex_1().min_w_0().font_weight(FontWeight::MEDIUM).truncate().child(name))
                .children(mark.map(|mark| chip(mark, p)))
                .child(div().flex_none().text_sm().text_color(p.on_surface_variant).child(plural(count, "track")))
        };
        let liked = entry(
            "liked-songs".into(),
            Icon::new(IconName::Heart),
            "Liked songs".to_string(),
            None,
            self.collections.liked.len(),
            View::Liked,
            cx,
        );
        let rows: Vec<_> = self
            .collections
            .playlists
            .iter()
            .enumerate()
            .map(|(n, list)| {
                entry(
                    ("playlist", n).into(),
                    Icon::new(Lucide::ListMusic),
                    list.name.clone(),
                    None,
                    list.tracks.len(),
                    View::Playlist(list.id.clone()),
                    cx,
                )
            })
            .collect();
        let servers: Vec<_> = self
            .enabled_sources()
            .filter_map(|source| {
                let kept = self.server_playlists.get(&source.id)?;
                if kept.lists.is_empty() && kept.error.is_none() {
                    return None;
                }
                let host = source.host()?;
                let error = kept.error.as_ref().map(|reason| {
                    div().text_sm().text_color(p.error).child(format!("Could not load playlists: {reason}"))
                });
                let rows: Vec<_> = kept
                    .lists
                    .iter()
                    .map(|list| {
                        let (icon, mark) =
                            if list.smart { (Lucide::Sparkles, Some("Smart")) } else { (Lucide::ListMusic, None) };
                        entry(
                            // Two servers may give their playlists the same ids.
                            SharedString::from(format!("server-playlist-{}-{}", source.id, list.id)).into(),
                            Icon::new(icon),
                            list.name.clone(),
                            mark,
                            list.songs,
                            View::ServerPlaylist { source: source.id.clone(), id: list.id.clone() },
                            cx,
                        )
                    })
                    .collect();
                Some(
                    v_flex()
                        .gap_4()
                        .child(
                            v_flex()
                                .gap_1()
                                .child(
                                    div()
                                        .font_family(DISPLAY_FONT)
                                        .text_lg()
                                        .font_weight(FontWeight::MEDIUM)
                                        .child(format!("On {host}")),
                                )
                                .child(
                                    div()
                                        .text_sm()
                                        .text_color(p.on_surface_variant)
                                        .child("As the server has them. They can't be changed here."),
                                )
                                .children(error),
                        )
                        .child(v_flex().gap_2().children(rows)),
                )
            })
            .collect();
        let naming = self.naming_playlist.then(|| {
            h_flex()
                .p_4()
                .gap_3()
                .items_end()
                .rounded(px(16.))
                .bg(p.surface_container_low)
                .child(
                    v_flex()
                        .flex_1()
                        .gap_1()
                        .child(div().text_xs().text_color(p.on_surface_variant).child("Playlist name"))
                        .child(Input::new(&self.new_playlist)),
                )
                .child(
                    Button::new("cancel-playlist")
                        .ghost()
                        .rounded(ButtonRounded::Size(px(20.)))
                        .label("Cancel")
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.naming_playlist = false;
                            this.focus.focus(window, cx);
                            cx.notify();
                        })),
                )
                .child(
                    Button::new("create-playlist")
                        .primary()
                        .rounded(ButtonRounded::Size(px(20.)))
                        .label("Create playlist")
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.create_playlist(window, cx);
                        })),
                )
        });
        scroll_page("playlists", &self.page_scroll)
            .child(
                h_flex()
                    .justify_between()
                    .items_end()
                    .gap_4()
                    .child(
                        v_flex().gap_1().child(headline("Playlists")).child(
                            div()
                                .text_sm()
                                .text_color(p.on_surface_variant)
                                .child("Your playlists are kept on this computer. Right-click a track or album to add it to one."),
                        ),
                    )
                    .child(
                        Button::new("new-playlist")
                            .primary()
                            .rounded(ButtonRounded::Size(px(20.)))
                            .icon(Icon::new(IconName::Plus))
                            .label("New playlist")
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.naming_playlist = true;
                                this.new_playlist.update(cx, |input, cx| input.focus(window, cx));
                                cx.notify();
                            })),
                    ),
            )
            .children(naming)
            .child(v_flex().gap_2().child(liked).children(rows))
            .children(servers)
            .into_any_element()
    }

    /// The tracks of a playlist, each playing the list from there. `inside` is
    /// the user's own playlist they are in, which they can be taken out of.
    fn playlist_rows(&self, tracks: Vec<usize>, inside: Option<String>, cx: &mut Context<Self>) -> UniformList {
        // Shared by the rows: it can be the whole library, and they are made
        // again with every redraw.
        let tracks = Rc::new(tracks);
        uniform_list(
            "playlist-tracks",
            tracks.len(),
            cx.processor(move |this, range: Range<usize>, _, cx| {
                let p = cx.m3();
                range
                    .filter_map(|n| {
                        let index = *tracks.get(n)?;
                        let queue = tracks.clone();
                        let row = this
                            .track_row(("playlist-track", n), index, None, p)
                            .on_click(cx.listener(move |this, _, window, cx| this.play(queue.to_vec(), n, window, cx)));
                        Some(this.track_menu_in(row, index, inside.clone(), cx))
                    })
                    .collect::<Vec<_>>()
            }),
        )
    }

    /// Liked songs (`id` is `None`) or one playlist.
    fn track_list_page(&self, id: Option<String>, p: Palette, cx: &mut Context<Self>) -> AnyElement {
        let (name, tracks, saved) = match &id {
            None => ("Liked songs".to_string(), self.liked_tracks(), self.collections.liked.len()),
            Some(id) => match self.playlist(id) {
                Some(list) => (list.name.clone(), self.playlist_tracks(id), list.tracks.len()),
                None => {
                    return empty_state(Lucide::ListMusic, "Playlist not found", "It may have been deleted.", p)
                        .into_any_element();
                }
            },
        };
        let count = tracks.len();
        // Tracks whose source is still loading, or was removed, can't be shown.
        let hidden = saved - count;
        let confirming = id.is_some() && self.confirm_delete == id;
        let play_all = tracks.clone();
        let list = self.playlist_rows(tracks, id.clone(), cx);
        let delete = id.clone().map(|id| {
            let button = Button::new("delete-playlist")
                .rounded(ButtonRounded::Size(px(20.)))
                .label(if confirming { "Confirm delete" } else { "Delete playlist" });
            let button = if confirming { button.danger() } else { button.ghost() };
            button.on_click(cx.listener(move |this, _, window, cx| {
                if this.confirm_delete.as_ref() == Some(&id) {
                    this.delete_playlist(&id, window, cx);
                } else {
                    this.confirm_delete = Some(id.clone());
                    cx.notify();
                }
            }))
        });
        list_page()
            .child(
                v_flex()
                    .flex_none()
                    .px_8()
                    .pt_6()
                    .pb_4()
                    .gap_3()
                    .child(back_button(
                        "Playlists",
                        cx.listener(|this, _, window, cx| this.go(View::Playlists, window, cx)),
                    ))
                    .child(
                        h_flex()
                            .gap_4()
                            .items_end()
                            .justify_between()
                            .child(
                                v_flex().gap_1().min_w_0().child(headline_text(name)).child(
                                    div().text_sm().text_color(p.on_surface_variant).child(track_count(count, hidden)),
                                ),
                            )
                            .child(
                                h_flex().gap_2().flex_none().children(delete).child(
                                    Button::new("play-list")
                                        .primary()
                                        .rounded(ButtonRounded::Size(px(20.)))
                                        .icon(Icon::new(IconName::Play))
                                        .label("Play")
                                        .disabled(count == 0)
                                        .on_click(cx.listener(move |this, _, window, cx| {
                                            this.play(play_all.clone(), 0, window, cx)
                                        })),
                                ),
                            ),
                    ),
            )
            .child(if count == 0 {
                div()
                    .flex_1()
                    .px_8()
                    .text_sm()
                    .text_color(p.on_surface_variant)
                    .child(if id.is_none() {
                        "No liked songs yet. Press L while a track plays, or right-click a track and choose Like."
                    } else {
                        "This playlist is empty. Right-click a track or album and choose Add to it."
                    })
            } else {
                scrolling_list(list, &self.playlist_scroll)
            })
            .into_any_element()
    }

    /// A playlist its server keeps: to play, not to change.
    fn server_playlist_page(&self, source: &str, id: &str, p: Palette, cx: &mut Context<Self>) -> AnyElement {
        let kept = self.server_playlists.get(source);
        let info = kept.and_then(|kept| kept.lists.iter().find(|list| list.id == id));
        let loading = self.fetching.contains(&playlist_request(source, id));
        if info.is_none() && !loading {
            return empty_state(Lucide::ListMusic, "Playlist not found", "It is no longer on the server.", p)
                .into_any_element();
        }
        let name = info.map(|list| list.name.clone()).unwrap_or_default();
        let smart = info.is_some_and(|list| list.smart);
        let host = self.source(source).and_then(SourceConfig::host).unwrap_or_default();
        let fetched = kept.and_then(|kept| kept.songs.get(id)).map(Vec::len);
        let tracks = self.server_playlist_tracks(source, id).unwrap_or_default();
        let count = tracks.len();
        let (shown, hidden) = match fetched {
            // Songs the library doesn't hold (yet) can't be shown.
            Some(songs) => (count, songs - count),
            // Until they are fetched, the server's own count stands in.
            None => (info.map_or(0, |list| list.songs), 0),
        };
        let play_all = tracks.clone();
        let list = self.playlist_rows(tracks, None, cx);
        let (from, playlist) = (source.to_string(), id.to_string());
        list_page()
            .child(
                v_flex()
                    .flex_none()
                    .px_8()
                    .pt_6()
                    .pb_4()
                    .gap_3()
                    .child(back_button(
                        "Playlists",
                        cx.listener(|this, _, window, cx| this.go(View::Playlists, window, cx)),
                    ))
                    .child(
                        h_flex()
                            .gap_4()
                            .items_end()
                            .justify_between()
                            .child(
                                v_flex().gap_1().min_w_0().child(headline_text(name)).child(
                                    div()
                                        .text_sm()
                                        .text_color(p.on_surface_variant)
                                        .child(server_playlist_detail(smart, shown, hidden, &host)),
                                ),
                            )
                            .child(
                                h_flex()
                                    .gap_2()
                                    .flex_none()
                                    .child(
                                        Button::new("refresh-playlist")
                                            .ghost()
                                            .rounded(ButtonRounded::Size(px(20.)))
                                            .icon(Icon::new(Lucide::RefreshCw))
                                            .label("Refresh")
                                            .disabled(loading)
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                this.fetch_playlist(&from, &playlist, cx)
                                            })),
                                    )
                                    .child(
                                        Button::new("play-list")
                                            .primary()
                                            .rounded(ButtonRounded::Size(px(20.)))
                                            .icon(Icon::new(IconName::Play))
                                            .label("Play")
                                            .disabled(count == 0)
                                            .on_click(cx.listener(move |this, _, window, cx| {
                                                this.play(play_all.clone(), 0, window, cx)
                                            })),
                                    ),
                            ),
                    ),
            )
            .child(if count == 0 {
                div().flex_1().px_8().text_sm().text_color(p.on_surface_variant).child(no_rows_text(
                    fetched,
                    loading,
                    self.is_syncing(source),
                    self.synced.contains_key(source),
                ))
            } else {
                scrolling_list(list, &self.playlist_scroll)
            })
            .into_any_element()
    }

    fn search_page(&self, query: &str, p: Palette, cx: &mut Context<Self>) -> AnyElement {
        if self.results.is_empty() {
            return empty_state(
                Lucide::Disc3,
                "Nothing found",
                &format!("No title, artist or album contains “{query}”."),
                p,
            )
            .into_any_element();
        }
        list_page()
            .child(page_header(headline("Search"), plural(self.results.len(), "track"), p))
            .child(
                scrolling_list(
                uniform_list(
                    "search-results",
                    self.results.len(),
                    cx.processor(move |this, range: Range<usize>, _, cx| {
                        let p = cx.m3();
                        range
                            .map(|n| {
                                let row = this.track_row(("result", n), this.results[n], None, p).on_click(cx.listener(
                                    move |this, _, window, cx| this.play(this.results.clone(), n, window, cx),
                                ));
                                this.track_menu(row, this.results[n], cx)
                            })
                            .collect::<Vec<_>>()
                    }),
                ),
                &self.results_scroll,
            ),
            )
            .into_any_element()
    }

    fn albums_page(&self, p: Palette, cx: &mut Context<Self>) -> AnyElement {
        let grid = self.settings.albums_grid;
        let sort = match self.album_sort {
            AlbumSort::Added => 0,
            AlbumSort::Title => 1,
            AlbumSort::Artist => 2,
        };
        let chips: Vec<_> = std::iter::once((None, "All sources".to_string()))
            .chain(self.enabled_sources().map(|s| (Some(s.id.clone()), s.label().to_string())))
            .enumerate()
            .map(|(n, (id, label))| {
                let selected = self.source_filter == id;
                filter_chip(("source-chip", n), label, selected, p).on_click(cx.listener(move |this, _, _, cx| {
                    this.source_filter = id.clone();
                    this.refresh_album_view();
                    cx.notify();
                }))
            })
            .collect();
        let count = self.album_view.len();
        let columns = self.columns.max(1);

        let list = if grid {
            uniform_list(
                "album-grid",
                count.div_ceil(columns),
                cx.processor(move |this, range: Range<usize>, _, cx| {
                    let p = cx.m3();
                    let columns = this.columns.max(1);
                    range
                        .map(|row| {
                            let cards: Vec<_> = (row * columns..((row + 1) * columns).min(this.album_view.len()))
                                .map(|n| this.album_card(this.album_view[n], p, cx))
                                .collect();
                            h_flex().h(px(244.)).w_full().gap_2().items_start().children(cards)
                        })
                        .collect::<Vec<_>>()
                }),
            )
        } else {
            uniform_list(
                "album-list",
                count,
                cx.processor(move |this, range: Range<usize>, _, cx| {
                    let p = cx.m3();
                    range.map(|n| this.album_row(this.album_view[n], p, cx)).collect::<Vec<_>>()
                }),
            )
        };

        list_page()
            .child(
                h_flex()
                    .flex_none()
                    .px_8()
                    .pt_8()
                    .pb_3()
                    .gap_4()
                    .items_end()
                    .justify_between()
                    .child(
                        v_flex().gap_1().child(headline("Albums")).child(
                            div().text_sm().text_color(p.on_surface_variant).child(plural(count, "album")),
                        ),
                    )
                    .child(
                        h_flex()
                            .gap_3()
                            .items_center()
                            .child(segmented(
                                "album-sort",
                                &["Recently added", "Title", "Artist"],
                                sort,
                                cx.listener(|this, picked: &Vec<usize>, _, cx| {
                                    this.album_sort = match picked.first() {
                                        Some(1) => AlbumSort::Title,
                                        Some(2) => AlbumSort::Artist,
                                        _ => AlbumSort::Added,
                                    };
                                    this.refresh_album_view();
                                    cx.notify();
                                }),
                            ))
                            .child(
                                ButtonGroup::new("album-layout")
                                    .outline()
                                    .child(
                                        Button::new("as-grid")
                                            .icon(Icon::new(Lucide::LayoutGrid))
                                            .tooltip("Grid")
                                            .selected(grid),
                                    )
                                    .child(
                                        Button::new("as-list")
                                            .icon(Icon::new(Lucide::List))
                                            .tooltip("List")
                                            .selected(!grid),
                                    )
                                    .on_click(cx.listener(|this, picked: &Vec<usize>, _, cx| {
                                        this.settings.albums_grid = picked.first() != Some(&1);
                                        this.save_settings();
                                        cx.notify();
                                    })),
                            ),
                    ),
            )
            .child(h_flex().flex_none().px_8().pb_4().gap_2().flex_wrap().children(chips))
            .child(if count == 0 {
                div()
                    .flex_1()
                    .px_8()
                    .text_sm()
                    .text_color(p.on_surface_variant)
                    .child("No albums from this source yet.")
            } else {
                scrolling_list(list, &self.albums_scroll)
            })
            .into_any_element()
    }

    fn album_row(&self, index: usize, p: Palette, cx: &mut Context<Self>) -> AnyElement {
        let row = self.album_row_plain(index, p, cx);
        self.album_menu(row, index, cx)
    }

    fn album_row_plain(&self, index: usize, p: Palette, cx: &mut Context<Self>) -> Stateful<Div> {
        let album = &self.library.albums[index];
        let view = View::Album { artist: album.artist.clone(), title: album.title.clone() };
        h_flex()
            .id(("album-row", index))
            .h(ROW)
            .w_full()
            .flex_none()
            .px_3()
            .gap_4()
            .items_center()
            .rounded(px(12.))
            .cursor_pointer()
            .hover(|s| s.bg(p.hover()))
            .on_click(cx.listener(move |this, _, window, cx| this.go(view.clone(), window, cx)))
            .child(cover(album.cover.as_ref(), &album.title, px(40.), px(8.)))
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .child(div().text_sm().font_weight(FontWeight::MEDIUM).truncate().child(album.title.clone()))
                    .child(div().text_xs().text_color(p.on_surface_variant).truncate().child(album.artist.clone())),
            )
            .child(
                div()
                    .flex_none()
                    .text_sm()
                    .text_color(p.on_surface_variant)
                    .child(plural(album.tracks.len(), "track")),
            )
    }

    fn artists_page(&self, p: Palette, cx: &mut Context<Self>) -> AnyElement {
        list_page()
            .child(page_header(headline("Artists"), plural(self.library.artists.len(), "artist"), p))
            .child(
                scrolling_list(
                uniform_list(
                    "artists",
                    self.library.artists.len(),
                    cx.processor(move |this, range: Range<usize>, _, cx| {
                        let p = cx.m3();
                        range.map(|i| this.artist_row(i, p, cx)).collect::<Vec<_>>()
                    }),
                ),
                &self.artists_scroll,
            ),
            )
            .into_any_element()
    }

    fn artist_row(&self, index: usize, p: Palette, cx: &mut Context<Self>) -> AnyElement {
        let row = self.artist_row_plain(index, p, cx);
        self.artist_menu(row, index, cx)
    }

    fn artist_row_plain(&self, index: usize, p: Palette, cx: &mut Context<Self>) -> Stateful<Div> {
        let artist = &self.library.artists[index];
        let view = View::Artist(artist.name.clone());
        h_flex()
            .id(("artist-row", index))
            .h(ROW)
            .w_full()
            .flex_none()
            .px_3()
            .gap_4()
            .items_center()
            .rounded(px(12.))
            .cursor_pointer()
            .hover(|s| s.bg(p.hover()))
            .on_click(cx.listener(move |this, _, window, cx| this.go(view.clone(), window, cx)))
            .child(art(hue_of(&artist.name), px(40.), px(20.)))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_sm()
                    .font_weight(FontWeight::MEDIUM)
                    .truncate()
                    .child(artist.name.clone()),
            )
            .child(
                div()
                    .flex_none()
                    .text_sm()
                    .text_color(p.on_surface_variant)
                    .child(plural(artist.albums.len(), "album")),
            )
    }

    fn artist_page(&self, name: &str, p: Palette, cx: &mut Context<Self>) -> AnyElement {
        let Some(artist) = self.library.artists.iter().find(|a| a.name == name) else {
            return empty_state(Lucide::MicVocal, "Artist not found", "It may have been removed from its source.", p)
                .into_any_element();
        };
        let cards: Vec<_> = artist.albums.iter().map(|&i| self.album_card(i, p, cx)).collect();
        scroll_page("artist", &self.page_scroll)
            .child(back_button("Artists", cx.listener(|this, _, window, cx| this.go(View::Artists, window, cx))))
            .child(
                v_flex()
                    .gap_1()
                    .child(headline_text(artist.name.clone()))
                    .child(div().text_sm().text_color(p.on_surface_variant).child(plural(artist.albums.len(), "album"))),
            )
            .child(h_flex().flex_wrap().gap_2().children(cards))
            .into_any_element()
    }

    fn album_page(&self, artist: &str, title: &str, p: Palette, cx: &mut Context<Self>) -> AnyElement {
        let Some(album) = self.library.albums.iter().find(|a| a.artist == artist && a.title == title) else {
            return empty_state(Lucide::Disc3, "Album not found", "It may have been removed from its source.", p)
                .into_any_element();
        };
        let tracks = album.tracks.clone();
        let total: u32 = tracks.iter().map(|&i| self.library.tracks[i].secs).sum();
        let play_all = tracks.clone();
        let rows: Vec<_> = tracks
            .iter()
            .enumerate()
            .map(|(n, &i)| {
                let queue = tracks.clone();
                let row = self
                    .track_row(("album-track", n), i, Some(self.library.tracks[i].number), p)
                    .on_click(cx.listener(move |this, _, window, cx| this.play(queue.clone(), n, window, cx)));
                self.track_menu(row, i, cx)
            })
            .collect();
        scroll_page("album", &self.page_scroll)
            .child(back_button("Albums", cx.listener(|this, _, window, cx| this.go(View::Albums, window, cx))))
            .child(
                h_flex()
                    .gap_6()
                    .items_end()
                    .child(cover(album.cover.as_ref(), &album.title, px(168.), px(20.)))
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .gap_2()
                            .child(headline_text(album.title.clone()))
                            .child(div().text_sm().text_color(p.on_surface_variant).child(format!(
                                "{} · {} · {}",
                                album.artist,
                                plural(tracks.len(), "track"),
                                format_time(total)
                            )))
                            .child(
                                h_flex().pt_2().child(
                                    Button::new("play-album")
                                        .primary()
                                        .rounded(ButtonRounded::Size(px(20.)))
                                        .icon(Icon::new(IconName::Play))
                                        .label("Play")
                                        .on_click(cx.listener(move |this, _, window, cx| {
                                            this.play(play_all.clone(), 0, window, cx)
                                        })),
                                ),
                            ),
                    ),
            )
            .child(v_flex().children(rows))
            .into_any_element()
    }

    fn sources_page(&self, p: Palette, cx: &mut Context<Self>) -> AnyElement {
        let form = self.form.open.then(|| self.server_form(p, cx).into_any_element());
        let cards: Vec<_> = self.sources.iter().map(|s| self.source_card(s, p, cx).into_any_element()).collect();
        scroll_page("sources", &self.page_scroll)
            .child(
                h_flex()
                    .justify_between()
                    .items_end()
                    .gap_4()
                    .child(
                        v_flex().gap_1().child(headline("Sources")).child(
                            div()
                                .text_sm()
                                .text_color(p.on_surface_variant)
                                .child("Library, search and playback span every source."),
                        ),
                    )
                    .child(
                        h_flex()
                            .gap_2()
                            .child(
                                Button::new("add-folder")
                                    .outline()
                                    .rounded(ButtonRounded::Size(px(20.)))
                                    .icon(Icon::new(IconName::Plus))
                                    .label("Add folder")
                                    .on_click(cx.listener(|this, _, _, cx| this.add_folder(cx))),
                            )
                            .child(
                                Button::new("add-server")
                                    .primary()
                                    .rounded(ButtonRounded::Size(px(20.)))
                                    .icon(Icon::new(IconName::Plus))
                                    .label("Add server")
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.form.open = true;
                                        this.form.error = None;
                                        cx.notify();
                                    })),
                            ),
                    ),
            )
            .children(form)
            .child(if cards.is_empty() {
                div()
                    .text_sm()
                    .text_color(p.on_surface_variant)
                    .child("No sources yet. Add a folder or a server to fill your library.")
                    .into_any_element()
            } else {
                v_flex().gap_2().children(cards).into_any_element()
            })
            .into_any_element()
    }

    fn server_form(&self, p: Palette, cx: &mut Context<Self>) -> Div {
        let form = &self.form;
        let busy = form.busy;
        let insecure = form.url.read(cx).value().trim().starts_with("http://");
        let kind_button = |id: &'static str, label: &'static str, kind: ServerKind, cx: &mut Context<Self>| {
            let button = Button::new(id).rounded(ButtonRounded::Size(px(20.))).label(label);
            let button = if form.kind == kind { button.primary() } else { button.outline() };
            button.disabled(busy).on_click(cx.listener(move |this, _, _, cx| {
                this.form.kind = kind;
                this.form.error = None;
                cx.notify();
            }))
        };
        let field = |label: &'static str, input: &Entity<InputState>| {
            v_flex()
                .gap_1()
                .child(div().text_xs().text_color(p.on_surface_variant).child(label))
                .child(Input::new(input).disabled(busy))
        };
        v_flex()
            .p_5()
            .gap_4()
            .rounded(px(16.))
            .bg(p.surface_container_low)
            .child(div().text_lg().font_weight(FontWeight::MEDIUM).child("Add a server"))
            .child(
                h_flex()
                    .gap_2()
                    .child(kind_button("kind-subsonic", "Navidrome / Subsonic", ServerKind::Subsonic, cx))
                    .child(kind_button("kind-jellyfin", "Jellyfin", ServerKind::Jellyfin, cx)),
            )
            .child(field("Server address", &form.url))
            .when(insecure, |d| {
                d.child(
                    div()
                        .text_xs()
                        .text_color(p.on_surface_variant)
                        .child("http:// sends your sign-in unencrypted. Use it only on a network you trust."),
                )
            })
            .child(
                h_flex()
                    .gap_4()
                    .child(field("Username", &form.username).flex_1())
                    .child(field("Password", &form.password).flex_1()),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(p.on_surface_variant)
                    .child("Your password is used once to sign in and is not saved. Only a sign-in token is kept."),
            )
            .when_some(form.error.clone(), |d, error| d.child(div().text_sm().text_color(p.error).child(error)))
            .child(
                h_flex()
                    .justify_end()
                    .gap_2()
                    .child(
                        Button::new("cancel-server")
                            .ghost()
                            .rounded(ButtonRounded::Size(px(20.)))
                            .label("Cancel")
                            .disabled(busy)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.form.open = false;
                                this.form.error = None;
                                cx.notify();
                            })),
                    )
                    .child(
                        Button::new("connect-server")
                            .primary()
                            .rounded(ButtonRounded::Size(px(20.)))
                            .label(if busy { "Connecting…" } else { "Connect" })
                            .disabled(busy)
                            .on_click(cx.listener(|this, _, window, cx| this.connect_server(window, cx))),
                    ),
            )
    }

    fn source_card(&self, source: &SourceConfig, p: Palette, cx: &mut Context<Self>) -> Div {
        let id = source.id.clone();
        let icon = if matches!(source.kind, SourceKind::Local { .. }) { Lucide::HardDrive } else { Lucide::Server };
        let count = self.synced.get(&id).map(|t| t.len());
        let (state, failed) = match self.status.get(&id) {
            _ if !source.enabled => (count.map_or("Off".into(), |n| format!("{} hidden", plural(n, "track"))), false),
            Some(Status::Syncing) => ("Syncing…".to_string(), false),
            Some(Status::Failed(err)) => (err.clone(), true),
            Some(Status::Ready) | None => (count.map(|n| plural(n, "track")).unwrap_or_default(), false),
        };
        let confirming = self.confirm_remove.as_deref() == Some(id.as_str());
        let syncing = matches!(self.status.get(&id), Some(Status::Syncing));
        let remove = Button::new(SharedString::from(format!("remove-{id}")))
            .rounded(ButtonRounded::Size(px(20.)))
            .label(if confirming { "Confirm remove" } else { "Remove" });
        let remove = if confirming { remove.danger() } else { remove.ghost() };

        h_flex()
            .p_4()
            .gap_4()
            .items_center()
            .rounded(px(16.))
            .bg(p.surface_container_low)
            .child(
                div()
                    .size(px(40.))
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_center()
                    .rounded_full()
                    .bg(p.secondary_container)
                    .child(Icon::new(icon).small().text_color(p.on_secondary_container)),
            )
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .when(!source.enabled, |d| d.opacity(0.6))
                    .child(div().text_sm().font_weight(FontWeight::MEDIUM).child(source.label()))
                    .child(div().text_xs().text_color(p.on_surface_variant).truncate().child(source.location()))
                    .when(failed, |d| d.child(div().text_xs().text_color(p.error).child(state.clone()))),
            )
            .when(!failed, |d| d.child(div().flex_none().text_sm().text_color(p.on_surface_variant).child(state)))
            .child(
                Button::new(SharedString::from(format!("rescan-{id}")))
                    .ghost()
                    .rounded(ButtonRounded::Size(px(20.)))
                    .label("Rescan")
                    .disabled(syncing || !source.enabled)
                    .on_click(cx.listener({
                        let source = source.clone();
                        move |this, _, _, cx| this.sync(source.clone(), cx)
                    })),
            )
            .child(remove.on_click(cx.listener({
                let id = id.clone();
                move |this, _, window, cx| {
                    if this.confirm_remove.as_deref() == Some(id.as_str()) {
                        this.remove_source(&id, window, cx);
                    } else {
                        this.confirm_remove = Some(id.clone());
                    }
                    cx.notify();
                }
            })))
            .child(
                Switch::new(SharedString::from(format!("enable-{id}")))
                    .checked(source.enabled)
                    .accessibility_label(format!("Show songs from {} {}", source.label(), source.location()))
                    .on_click(cx.listener(move |this, on: &bool, window, cx| this.enable_source(&id, *on, window, cx))),
            )
    }

    // ---- Now playing ---------------------------------------------------

    fn player_bar(&self, p: Palette, cx: &mut Context<Self>) -> impl IntoElement {
        let track = self.current();
        let idle = track.is_none();
        let secs = track.map(|t| t.secs).unwrap_or(0);
        let source = track.and_then(|t| self.source(&t.source_id)).map(|s| s.label());
        let bar_seek = self.bar_seek.clone();
        let now_playing = match track {
            Some(t) => h_flex()
                .id("now-playing")
                .w(px(320.))
                .p_1()
                .gap_3()
                .items_center()
                .rounded(px(16.))
                .cursor_pointer()
                .hover(|s| s.bg(p.hover()))
                .on_click(cx.listener(|this, _, window, cx| this.toggle_now_playing(window, cx)))
                .child(cover(t.cover.as_ref(), &t.album, px(56.), px(12.)))
                .child(
                    v_flex()
                        .flex_1()
                        .min_w_0()
                        .child(div().text_sm().font_weight(FontWeight::MEDIUM).truncate().child(t.title.clone()))
                        .child(
                            div()
                                .text_xs()
                                .text_color(p.on_surface_variant)
                                .truncate()
                                .child(if self.loading { "Loading…".to_string() } else { t.artist.clone() }),
                        ),
                )
                .child({
                    let (key, liked) = (t.key(), self.is_liked(&t.key()));
                    icon_button("bar-like", IconName::Heart, if liked { "Unlike" } else { "Like" })
                        .selected(liked)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            this.toggle_like(key.clone(), cx);
                        }))
                }),
            None => h_flex()
                .id("now-playing")
                .w(px(320.))
                .text_sm()
                .text_color(p.on_surface_variant)
                .child("Nothing playing"),
        };

        h_flex()
            .h(px(96.))
            .flex_none()
            .px_4()
            .gap_6()
            .items_center()
            .child(now_playing)
            .child(
                v_flex()
                    .flex_1()
                    .items_center()
                    .gap_1()
                    .child(
                        h_flex()
                            .gap_2()
                            .items_center()
                            .child(
                                icon_button("shuffle", Lucide::Shuffle, "Shuffle")
                                    .selected(self.shuffle)
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.toggle_shuffle(cx);
                                    })),
                            )
                            .child(
                                icon_button("previous", Lucide::SkipBack, "Previous")
                                    .disabled(idle)
                                    .on_click(cx.listener(|this, _, window, cx| this.previous(window, cx))),
                            )
                            .child(
                                // A fixed slot: the button changes shape inside it, so its
                                // neighbours never move.
                                h_flex().w(px(72.)).flex_none().justify_center().child(
                                Button::new("play")
                                    .primary()
                                    .large()
                                    .rounded(ButtonRounded::Size(if self.playing { px(20.) } else { px(14.) }))
                                    .w(if self.playing { px(72.) } else { px(48.) })
                                    .h(px(40.))
                                    .icon(Icon::new(if self.playing { IconName::Pause } else { IconName::Play }))
                                    .tooltip(if self.playing { "Pause" } else { "Play" })
                                    .disabled(idle || self.loading)
                                    .on_click(cx.listener(|this, _, window, cx| this.toggle_play(window, cx))),
                                ),
                            )
                            .child(
                                icon_button("next", Lucide::SkipForward, "Next")
                                    .disabled(idle)
                                    .on_click(cx.listener(|this, _, window, cx| this.next(false, window, cx))),
                            )
                            .child(
                                icon_button(
                            "repeat",
                            if self.settings.playback.repeat == Repeat::One { Lucide::Repeat1 } else { Lucide::Repeat },
                            match self.settings.playback.repeat {
                                Repeat::Off => "Repeat is off",
                                Repeat::All => "Repeating the queue",
                                Repeat::One => "Repeating this track",
                            },
                        )
                                    .selected(self.settings.playback.repeat != Repeat::Off)
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.cycle_repeat(cx);
                                    })),
                            ),
                    )
                    .child(
                        h_flex()
                            .w_full()
                            .max_w(px(560.))
                            .gap_3()
                            .items_center()
                            .child(time_label(format_time(self.elapsed), p).text_right())
                            .child(div().flex_1().child(bar_seek))
                            .child(time_label(if secs == 0 { "–".into() } else { format_time(secs) }, p)),
                    ),
            )
            .child(
                h_flex()
                    .w(px(320.))
                    .justify_end()
                    .gap_3()
                    .items_center()
                    .when_some(source, |d, label| d.child(chip(label, p)))
                    .child(Icon::new(Lucide::Volume2).small().text_color(p.on_surface_variant))
                    // The now-playing page has its own volume slider, and two
                    // sliders drawn from one state fight over where it is.
                    .child(div().w(px(112.)).when(self.view != View::Player, |d| {
                        d.child(Slider::new(&self.volume).accessibility_label("Volume"))
                    })),
            )
    }
}

impl Shell {
    /// The navigation rail and the page beside it.
    fn main_area(&self, immersive: bool, p: Palette, cx: &mut Context<Self>) -> Div {
        let page = if self.page_keeps(cx) {
            let style = StyleRefinement::default().flex_1().min_h_0().w_full();
            self.page_pane.clone().cached(style).into_any_element()
        } else {
            self.page(p, cx)
        };
        let rail = self.rail_pane.clone().cached(StyleRefinement::default().w(RAIL).h_full().flex_none());
        // The gap below belongs to the row: as a margin of the page it would
        // add to its full height, and centring would then push the page up.
        h_flex().flex_1().min_h_0().when(immersive, |d| d.pb_3()).child(rail).child(
            v_flex()
                .flex_1()
                .min_w_0()
                .h_full()
                .mr_3()
                .rounded(px(24.))
                .bg(p.surface)
                .overflow_hidden()
                .children(self.notice_bar(p, cx))
                .child(page),
        )
    }

    /// The player bar, which slides away when the now-playing page opens and
    /// back when it closes. `None` once it is out of sight.
    fn sliding_bar(&self, immersive: bool, p: Palette, cx: &mut Context<Self>) -> Option<AnyElement> {
        const SLIDE: Duration = Duration::from_millis(260);
        // A little longer than the slide, so its last frame is always drawn.
        if immersive && (!self.mode_animates || self.mode_since.elapsed() > SLIDE * 2) {
            return None;
        }
        let bar = div().flex_none().overflow_hidden().child(self.player_bar(p, cx));
        if !self.mode_animates {
            return Some(bar.h(px(96.)).into_any_element());
        }
        let slide = Animation::new(SLIDE).with_easing(ease_in_out);
        Some(
            bar.with_animation(("bar-slide", self.mode_epoch), slide, move |bar, t| {
                let shown = if immersive { 1. - t } else { t };
                bar.h(px(96. * shown)).opacity(shown)
            })
            .into_any_element(),
        )
    }
}

/// Which of the two seek bars.
#[derive(Clone, Copy, PartialEq)]
enum SeekPlace {
    /// On the now-playing page.
    Page,
    /// In the bar along the bottom.
    Bar,
}

/// A seek bar as a view of its own, so that moving it doesn't make the
/// cached parts of the window (see `Pane`) build again.
struct SeekBar {
    shell: WeakEntity<Shell>,
    place: SeekPlace,
    /// Draws a plain bar again once it has moved.
    wake: Option<Task<()>>,
}

impl SeekBar {
    fn new(place: SeekPlace, cx: &mut Context<Shell>) -> Entity<Self> {
        let shell = cx.entity().downgrade();
        cx.new(|_| Self { shell, place, wake: None })
    }
}

impl Render for SeekBar {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = cx.m3();
        let place = self.place;
        let drawn = self.shell.update(cx, |shell, cx| {
            // While the visualiser is open it moves the colours to the music.
            if !shell.visualizer_open {
                shell.advance_flow(QUIET_ENERGY, p, cx);
            }
            let (id, cell) = match place {
                SeekPlace::Page => ("page-seek", &shell.page_seek_bounds),
                SeekPlace::Bar => ("bar-seek", &shell.bar_seek_bounds),
            };
            let moving = shell.playing && !shell.loading && shell.scrub.is_none();
            let secs = shell.current().map(|t| t.secs).unwrap_or(0);
            let width = f32::from(cell.get().size.width);
            let every_frame = shell.settings.wavy_seek || shell.settings.animate_progress;
            let wait = seek_redraw(every_frame, width, secs, shell.settings.playback.speed);
            (shell.wavy_seek(id, cell, p, cx).into_any_element(), wait.filter(|_| moving))
        });
        let Ok((bar, wait)) = drawn else { return div().into_any_element() };
        self.wake = wait.map(|wait| wake_after(wait, cx));
        bar
    }
}

/// A large part of the window that doesn't move with the music.
#[derive(Clone, Copy, PartialEq)]
enum Part {
    /// The navigation rail.
    Rail,
    /// The library page.
    Page,
    /// The queue or lyrics beside the player.
    Side,
}

/// Holds one such part. It is built again only when the shell reports a
/// change, or when something inside it asks (hovering, scrolling, a loaded
/// cover); every other frame reuses what was drawn before.
struct Pane {
    shell: WeakEntity<Shell>,
    part: Part,
    /// Draws the lyrics again when the next line starts.
    wake: Option<Task<()>>,
    _shell_changes: Subscription,
}

impl Pane {
    fn new(part: Part, cx: &mut Context<Shell>) -> Entity<Self> {
        let shell = cx.entity();
        cx.new(|cx| Self {
            shell: shell.downgrade(),
            part,
            wake: None,
            _shell_changes: cx.observe(&shell, |_, _, cx| cx.notify()),
        })
    }
}

impl Render for Pane {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = cx.m3();
        let part = self.part;
        let drawn = self.shell.update(cx, |shell, cx| match part {
            Part::Rail => (h_flex().child(shell.nav_rail(p, cx)), None),
            Part::Page => (v_flex().child(shell.page(p, cx)), None),
            Part::Side => {
                if shell.settings.player_panel == PlayerPanel::Lyrics {
                    shell.follow_lyrics(window);
                }
                (h_flex().children(shell.side_panel(p, cx)), shell.lyrics_wait())
            }
        });
        let Ok((content, wait)) = drawn else { return div() };
        self.wake = wait.map(|wait| wake_after(wait, cx));
        content.size_full()
    }
}

/// Draw this view again after `wait`, unless the task is dropped first.
fn wake_after<V: 'static>(wait: Duration, cx: &mut Context<V>) -> Task<()> {
    cx.spawn(async move |this, cx| {
        cx.background_executor().timer(wait).await;
        this.update(cx, |_, cx| cx.notify()).ok();
    })
}

impl Render for Shell {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // A colour scheme change fades in over a few frames.
        if material::animate(cx) {
            window.request_animation_frame();
        }
        let p = cx.m3();
        // Rail 88 + pane margin 12 + list padding 44; each card is 184 wide with an 8 gap.
        let room = f32::from(window.viewport_size().width) - 88. - 12. - 44.;
        self.columns = (((room + 8.) / 192.).floor() as usize).max(1);
        // The now-playing page has its own controls, so the bottom bar steps aside for it.
        let immersive = self.view == View::Player
            && self.current().is_some()
            && self.search.read(cx).value().trim().is_empty();
        // Title bar 52 above; player bar 96 (or a 12 margin) below; rail 88 and margin 12 beside.
        let viewport = window.viewport_size();
        let below = if immersive { 12. } else { 96. };
        self.pane = (f32::from(viewport.width) - 100., f32::from(viewport.height) - 52. - below);
        if immersive != self.was_immersive {
            self.was_immersive = immersive;
            self.mode_epoch += 1;
            self.mode_since = std::time::Instant::now();
            self.mode_animates = true;
        }
        // Nothing left to visualise once the queue is empty.
        if self.visualizer_open && self.current().is_none() {
            self.visualizer_open = false;
        }
        // Keep the screen on while the visualiser shows music playing, and only then.
        let watching = self.visualizer_open && self.playing;
        if watching && self.awake.is_none() && !self.awake_unavailable {
            self.awake = keepawake::Builder::default()
                .display(true)
                .idle(true)
                .reason("Showing the music visualiser")
                .app_name("sympHH")
                .app_reverse_domain("io.github.symphh-rs.symphh")
                .create()
                .inspect_err(|err| log::warn!("could not keep the screen awake: {err}"))
                .ok();
            self.awake_unavailable = self.awake.is_none();
        } else if !watching {
            self.awake = None;
        }
        if self.visualizer_open && self.playing {
            // The ASCII styles are plain text, so nothing else asks for the next frame.
            window.request_animation_frame();
        }
        if self.visualizer_open {
            // Fresh levels every frame; they fall away on their own when paused.
            let (samples, rate) = match (&self.player, self.playing) {
                (Some(player), true) => player.recent(),
                _ => (Vec::new(), 0),
            };
            let now = std::time::Instant::now();
            let seconds = now.duration_since(self.visual_frame).as_secs_f32();
            self.visual_frame = now;
            // The circular styles read as slow with the smoothing that suits bars.
            self.analyzer.set_quick(is_ring(self.settings.visualizer));
            self.analyzer.step(&samples, rate, seconds);
            self.levels = self.analyzer.levels().to_vec();
            if self.settings.visualizer == Visualizer::Wave {
                // Each layer eases towards its newest waveform at its own pace,
                // and all of them settle back to a flat line when paused. A
                // layer is scaled by its own recent peak, so loud and quiet
                // music fill the same height and nothing is ever clipped flat.
                let fade = (-seconds.min(0.1) * 0.8).exp();
                for ((layer, shown), peak) in
                    WAVE_LAYERS.iter().zip(self.wave.chunks_mut(WAVE_POINTS)).zip(self.wave_peaks.iter_mut())
                {
                    let target = crate::visualizer::scope_layer(
                        &samples, WAVE_POINTS, layer.span, layer.back, layer.blur, layer.lock,
                    );
                    let pull = 1. - (-seconds.min(0.1) * layer.pull).exp();
                    for (shown, new) in shown.iter_mut().zip(target) {
                        *shown += (new - *shown) * pull;
                    }
                    // Measured after easing, which itself flattens busy sound.
                    let loudest = shown.iter().fold(0f32, |top, v| top.max(v.abs()));
                    *peak = (*peak * fade).max(loudest);
                }
            }
            // The ring turns while music plays: a full turn about every 50 seconds,
            // a little quicker when the music is loud.
            if self.playing {
                let energy = self.levels.iter().sum::<f32>() / self.levels.len().max(1) as f32;
                self.visual_turn = (self.visual_turn + seconds.min(0.1) * (0.08 + 0.25 * energy)) % std::f32::consts::TAU;
                self.advance_flow(energy, p, cx);
            } else {
                self.advance_flow(0., p, cx);
            }
            match self.settings.visualizer {
                Visualizer::Halo => self.halo_trail.step(&self.levels, seconds),
                Visualizer::Ridges => self.ridge_trail.step(&self.levels, seconds),
                Visualizer::Led => self.peaks.step(&crate::visualizer::pairs(&self.levels), seconds),
                Visualizer::Dots => self.beats.step(self.levels.iter().take(6).sum::<f32>() / 6., seconds),
                _ => {}
            }
            self.renew_backdrop(window, cx);
            // The ring and the lyric lines glide to their places.
            let place = across(self.settings.visual_layout.ring);
            self.visual_ring_at = crate::visualizer::glide(self.visual_ring_at, place, seconds, 9., 9.);
            let sung = match &self.lyrics {
                Lyrics::Ready(lines) if lines.iter().any(|line| line.at.is_some()) => {
                    Some(current_lyric(lines, self.exact_position()).map_or(-1., |line| line as f32))
                }
                _ => None,
            };
            self.visual_lyric_at = sung.map(|line| match self.visual_lyric_at {
                Some(at) => crate::visualizer::glide(at, line, seconds, 8., 3.5),
                None => line,
            });
            if self.visual_ring_at != place || self.visual_lyric_at != sung {
                window.request_animation_frame();
            }
            if !self.playing && self.levels.iter().chain(&self.wave).any(|l| l.abs() > 0.0005) {
                window.request_animation_frame();
            }
        }
        // The visualiser's lyric line needs the lyrics too.
        if self.visualizer_open && self.settings.visual_lyrics && matches!(self.lyrics, Lyrics::Unloaded) {
            self.load_lyrics(cx);
        }
        if immersive
            && self.settings.player_panel == PlayerPanel::Lyrics
            && matches!(self.lyrics, Lyrics::Unloaded)
        {
            self.load_lyrics(cx);
        }
        // The visualiser covers the whole window, so nothing under it is built.
        let covered = self.visualizer_open;
        let main = (!covered).then(|| self.main_area(immersive, p, cx));
        let title = (!covered).then(|| self.title_bar(p, cx).into_any_element());
        let bar = if covered { None } else { self.sliding_bar(immersive, p, cx) };
        let visualizer = self.visualizer_open.then(|| self.visualizer_view(window, p, cx).into_any_element());
        let picker = self.adding.clone().map(|tracks| self.playlist_picker(&tracks, p, cx).into_any_element());
        let shortcuts = self.show_shortcuts.then(|| self.shortcuts_overlay(p, cx).into_any_element());
        // Shortcuts need focus somewhere inside the window.
        if window.focused(cx).is_none() {
            self.focus.focus(window, cx);
        }
        let tab = |view: View| move |this: &mut Self, window: &mut Window, cx: &mut Context<Self>| this.go(view.clone(), window, cx);
        let (home, albums, artists, sources, settings) =
            (tab(View::Home), tab(View::Albums), tab(View::Artists), tab(View::Sources), tab(View::Settings));
        let (all_tracks, playlists) = (tab(View::Tracks), tab(View::Playlists));
        v_flex()
            .relative()
            .key_context("Shell")
            .track_focus(&self.focus)
            .on_action(cx.listener(|this, _: &TogglePlay, window, cx| this.toggle_play(window, cx)))
            .on_action(cx.listener(|this, _: &NextTrack, window, cx| this.next(false, window, cx)))
            .on_action(cx.listener(|this, _: &PreviousTrack, window, cx| this.previous(window, cx)))
            .on_action(cx.listener(|this, _: &SeekForward, _, cx| {
                this.seek_by(this.settings.playback.seek_step as f32, cx)
            }))
            .on_action(cx.listener(|this, _: &SeekBack, _, cx| {
                this.seek_by(-(this.settings.playback.seek_step as f32), cx)
            }))
            .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, _, cx| {
                // Close the player page's volume or speed pill once the pointer
                // has left it. Its bounds are known a frame after it opens.
                let area = this.pill_bounds.get();
                let known = area.size.width > px(140.);
                if this.open_pill.is_some() && event.pressed_button.is_none() && known && !area.contains(&event.position)
                {
                    this.open_pill = None;
                    this.pill_bounds.set(Bounds::default());
                    cx.notify();
                }
            }))
            .on_action(cx.listener(|this, _: &VolumeUp, window, cx| this.change_volume(0.05, window, cx)))
            .on_action(cx.listener(|this, _: &VolumeDown, window, cx| this.change_volume(-0.05, window, cx)))
            .on_action(cx.listener(|this, _: &ToggleMute, window, cx| this.toggle_mute(window, cx)))
            .on_action(cx.listener(|this, _: &ToggleShuffle, _, cx| {
                this.toggle_shuffle(cx);
            }))
            .on_action(cx.listener(|this, _: &ToggleRepeat, _, cx| {
                this.cycle_repeat(cx);
            }))
            .on_action(cx.listener(|this, _: &FocusSearch, window, cx| {
                this.search.update(cx, |input, cx| input.focus(window, cx));
            }))
            .on_action(cx.listener(|this, _: &ToggleNowPlaying, window, cx| this.toggle_now_playing(window, cx)))
            .on_action(cx.listener(|this, _: &GoBack, window, cx| this.go_back(window, cx)))
            .on_action(cx.listener(|this, _: &ToggleVisualizer, window, cx| {
                if this.visual_locked {
                    // Shows the way to unlock it.
                    this.show_visual_controls(cx);
                } else if this.visualizer_open {
                    this.close_visualizer(cx);
                } else {
                    this.open_visualizer(window, cx);
                }
            }))
            .on_action(cx.listener(|this, _: &ShowShortcuts, _, cx| {
                this.show_shortcuts = !this.show_shortcuts;
                cx.notify();
            }))
            .on_action(cx.listener(move |this, _: &GoHome, window, cx| home(this, window, cx)))
            .on_action(cx.listener(move |this, _: &GoTracks, window, cx| all_tracks(this, window, cx)))
            .on_action(cx.listener(move |this, _: &GoPlaylists, window, cx| playlists(this, window, cx)))
            .on_action(cx.listener(|this, _: &ToggleTranslation, _, cx| this.toggle_translation(false, cx)))
            .on_action(cx.listener(|this, _: &ToggleLike, _, cx| {
                if let Some(key) = this.current().map(|t| t.key()) {
                    this.toggle_like(key, cx);
                }
            }))
            .on_action(cx.listener(move |this, _: &GoAlbums, window, cx| albums(this, window, cx)))
            .on_action(cx.listener(move |this, _: &GoArtists, window, cx| artists(this, window, cx)))
            .on_action(cx.listener(move |this, _: &GoSources, window, cx| sources(this, window, cx)))
            .on_action(cx.listener(move |this, _: &OpenSettings, window, cx| settings(this, window, cx)))
            .size_full()
            .bg(p.surface_container)
            .text_color(p.on_surface)
            // First, so that it sees scrolling before the lists do.
            .child(self.momentum.catcher())
            .children(title)
            .children(main)
            .children(bar)
            .children(visualizer)
            .children(picker)
            .children(shortcuts)
    }
}

fn single(value: SliderValue) -> f32 {
    match value {
        SliderValue::Single(v) | SliderValue::Range(_, v) => v,
    }
}

/// A whole number with commas between thousands.
fn thousands(n: usize) -> String {
    let text = n.to_string();
    let mut digits = String::new();
    for (i, ch) in text.chars().enumerate() {
        if i > 0 && (text.len() - i) % 3 == 0 {
            digits.push(',');
        }
        digits.push(ch);
    }
    digits
}

fn plural(n: usize, noun: &str) -> String {
    let digits = thousands(n);
    if n == 1 { format!("{digits} {noun}") } else { format!("{digits} {noun}s") }
}

/// How many tracks a list shows, and how many of its own it can't.
fn track_count(shown: usize, hidden: usize) -> String {
    let count = plural(shown, "track");
    if hidden > 0 { format!("{count} · {hidden} not available right now") } else { count }
}

/// What `Shell::fetching` holds while a server playlist's songs are asked for.
fn playlist_request(source: &str, playlist: &str) -> String {
    format!("{source}\n{playlist}")
}

/// The line under a server playlist's name. An empty `host` is left out.
fn server_playlist_detail(smart: bool, shown: usize, hidden: usize, host: &str) -> String {
    let kind = if smart { "Smart playlist · " } else { "" };
    let place = if host.is_empty() { String::new() } else { format!(" · on {host}") };
    format!("{kind}{}{place}", track_count(shown, hidden))
}

/// What a server playlist's page says in place of rows. `fetched` is how many
/// songs the server sent, if it was asked yet; `read` is whether its library
/// has been read before.
fn no_rows_text(fetched: Option<usize>, loading: bool, syncing: bool, read: bool) -> &'static str {
    const RETRY: &str = "It could not be loaded. Press Refresh to try again.";
    match fetched {
        None if loading => "Loading…",
        None => RETRY,
        Some(0) => "This playlist is empty on the server.",
        Some(_) if syncing => "Its songs will show once this server's library has been read.",
        Some(_) if !read => "This server's library could not be read. Press Rescan for it on the Sources page.",
        Some(_) => RETRY,
    }
}

/// A page that scrolls as a whole, from the position kept in `scroll`.
fn scroll_page(id: &'static str, scroll: &ScrollHandle) -> ScrollPage {
    ScrollPage { id, scroll: scroll.clone(), content: v_flex().p_8().gap_8() }
}

/// Like `overflow_y_scrollbar`, which keeps the position to itself and
/// forgets it when the page isn't drawn, as while the visualiser covers it.
#[derive(IntoElement)]
struct ScrollPage {
    id: &'static str,
    scroll: ScrollHandle,
    content: Div,
}

impl ParentElement for ScrollPage {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.content.extend(elements);
    }
}

impl RenderOnce for ScrollPage {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let area = div()
            .id(self.id)
            .size_full()
            .flex()
            .flex_col()
            .track_scroll(&self.scroll)
            .overflow_y_scroll()
            .lock_scroll_axis()
            .child(self.content.flex_none().w_full().min_h_full());
        v_flex()
            .relative()
            .flex_1()
            .min_h_0()
            .w_full()
            .min_w_0()
            .overflow_hidden()
            .child(ScrollBounce::new((ElementId::from(self.id), "bounce"), &self.scroll, area))
            .child(Scrollbar::vertical(&self.scroll))
    }
}

/// A page whose body is a virtual list that does its own scrolling.
fn list_page() -> Div {
    v_flex().flex_1().min_h_0().w_full().min_w_0().pb_3().pr_1()
}

fn page_header(title: impl IntoElement, detail: String, p: Palette) -> Div {
    v_flex()
        .flex_none()
        .px_8()
        .pt_8()
        .pb_4()
        .gap_1()
        .child(title)
        .child(div().text_sm().text_color(p.on_surface_variant).child(detail))
}

fn headline(text: &'static str) -> Div {
    div().font_family(DISPLAY_FONT).text_size(px(32.)).line_height(px(40.)).child(text)
}

fn headline_text(text: String) -> Div {
    div().font_family(DISPLAY_FONT).text_size(px(32.)).line_height(px(40.)).truncate().child(text)
}

/// How many points each layer of the Wave style has.
const WAVE_POINTS: usize = 256;

/// One waveform of the Wave style.
struct WaveLayer {
    /// How many samples it shows, and how far back from the newest they end.
    span: usize,
    back: usize,
    /// How many samples are averaged together; more is smoother.
    blur: usize,
    /// Held still on a zero crossing, or left to drift.
    lock: bool,
    /// How much of the half-height its loudest point reaches; negative draws
    /// it upside down.
    height: f32,
    /// How quickly it follows the sound; higher is twitchier.
    pull: f32,
    stroke: f32,
    opacity: f32,
}

/// The main wave first, then two quieter ones behind it: a looser one with
/// more detail, and an upside-down echo of a moment ago.
const WAVE_LAYERS: [WaveLayer; 3] = [
    WaveLayer { span: 2048, back: 0, blur: 96, lock: true, height: 0.7, pull: 16., stroke: 3., opacity: 1. },
    WaveLayer { span: 1536, back: 0, blur: 56, lock: false, height: 0.5, pull: 22., stroke: 2., opacity: 0.5 },
    WaveLayer { span: 2048, back: 2048, blur: 128, lock: true, height: -0.4, pull: 10., stroke: 2., opacity: 0.35 },
];

/// A place from left to right as a number, -1.0 to 1.0.
fn across(place: Across) -> f32 {
    match place {
        Across::Left => -1.,
        Across::Centre => 0.,
        Across::Right => 1.,
    }
}

/// Whether a visualiser style is drawn around the cover.
fn is_ring(style: Visualizer) -> bool {
    matches!(style, Visualizer::Ring | Visualizer::RingBands | Visualizer::Halo)
}

/// Whether a visualiser style can be drawn in flowing colours.
fn has_flow(style: Visualizer) -> bool {
    use Visualizer::*;
    matches!(style, Line | Ring | RingBands | Halo | Ridges | Dots | Led)
}

/// What the visualisers and the progress bar are drawn with.
#[derive(Clone)]
pub enum Ink {
    Single(Hsla),
    /// Colours that run along the shape and join up at its ends.
    Flow { colours: Rc<[Hsla]>, drift: f32 },
}

impl Ink {
    /// The colour `along` (0..=1) the shape.
    pub fn at(&self, along: f32) -> Hsla {
        match self {
            Ink::Single(colour) => *colour,
            Ink::Flow { colours, drift } => material::colour_along(colours, along - drift),
        }
    }

    /// The colour of a layer `back` (0..=1) from the front, or up from the
    /// bottom. One colour gets fainter instead.
    pub fn layer(&self, back: f32) -> Hsla {
        match self {
            Ink::Single(colour) => colour.opacity(1. - 0.6 * back),
            Ink::Flow { .. } => self.at(back),
        }
    }

    /// Draw a line through `points`. `behind` is what it is drawn over, for
    /// lines that let some of it through.
    fn line(&self, points: &[Point<Pixels>], width: f32, alpha: f32, behind: Hsla, window: &mut Window) {
        // A path has one colour, so a flowing line is drawn in short pieces.
        // Their round ends overlap, which only a solid colour hides.
        const PIECE: usize = 3;
        let last = points.len().saturating_sub(1);
        let (piece, line_cap) = match self {
            Ink::Single(_) => (last.max(1), LineCap::Butt),
            Ink::Flow { .. } => (PIECE, LineCap::Round),
        };
        for start in (0..last).step_by(piece) {
            let end = (start + piece).min(last);
            let options = StrokeOptions { line_width: width, line_cap, ..Default::default() };
            let mut line = PathBuilder::default().with_style(PathStyle::Stroke(options));
            line.move_to(points[start]);
            points[start + 1..=end].iter().for_each(|to| line.line_to(*to));
            let colour = self.at((start + end) as f32 / 2. / last as f32).opacity(alpha);
            if let Ok(path) = line.build() {
                window.paint_path(path, if alpha < 1. { behind.blend(colour) } else { colour });
            }
        }
    }
}

/// Draw one of the drawn (non-ASCII) visualiser styles into `bounds`.
fn paint_visualizer(
    style: Visualizer,
    levels: &[f32],
    bounds: Bounds<Pixels>,
    radius: f32,
    // How far the circular styles have turned, in radians.
    turn: f32,
    ink: &Ink,
    p: Palette,
    window: &mut Window,
) {
    let n = levels.len().max(1);
    let (left, top) = (f32::from(bounds.origin.x), f32::from(bounds.origin.y));
    let (width, height) = (f32::from(bounds.size.width), f32::from(bounds.size.height));
    let at = |x: f32, y: f32| point(px(x), px(y));
    match style {
        Visualizer::Bars => {
            let slot = width / n as f32;
            let bar = (slot * 0.62).max(2.);
            for (i, level) in levels.iter().enumerate() {
                let tall = (level * height).max(bar.min(6.));
                let x = left + i as f32 * slot + (slot - bar) / 2.;
                let rect = Bounds::new(at(x, top + height - tall), size(px(bar), px(tall)));
                window.paint_quad(fill(rect, p.primary).corner_radii(px(bar / 2.)));
            }
        }
        Visualizer::Line | Visualizer::Fill => {
            // A smooth curve through the bands instead of straight joins.
            let levels = &crate::visualizer::curve(levels, 8, false);
            let n = levels.len().max(1);
            let x_of = |i: usize| left + width * i as f32 / (n - 1).max(1) as f32;
            let y_of = |level: f32| top + height - 3. - level * (height - 6.);
            if style == Visualizer::Fill {
                let mut area = PathBuilder::fill();
                area.move_to(at(left, top + height));
                for (i, level) in levels.iter().enumerate() {
                    area.line_to(at(x_of(i), y_of(*level)));
                }
                area.line_to(at(left + width, top + height));
                area.close();
                if let Ok(path) = area.build() {
                    window.paint_path(path, p.primary.opacity(0.3));
                }
            }
            let points: Vec<_> = levels.iter().enumerate().map(|(i, level)| at(x_of(i), y_of(*level))).collect();
            ink.line(&points, 3., 1., p.surface, window);
        }
        Visualizer::Wave => {
            // Here `levels` holds the layers' waveforms, -1.0..=1.0 around the
            // middle, one after another. The faint ones are drawn first.
            let mid = top + height / 2.;
            let rest = Bounds::new(at(left, mid - 0.5), size(px(width), px(1.)));
            window.paint_quad(fill(rest, p.outline_variant));
            for (layer, wave) in WAVE_LAYERS.iter().zip(levels.chunks(WAVE_POINTS)).rev() {
                let mut line = PathBuilder::stroke(px(layer.stroke));
                for (i, value) in wave.iter().enumerate() {
                    let x = left + width * i as f32 / (wave.len() - 1).max(1) as f32;
                    let to = at(x, mid - value.clamp(-1., 1.) * (height / 2. - 4.));
                    if i == 0 { line.move_to(to) } else { line.line_to(to) }
                }
                if let Ok(path) = line.build() {
                    window.paint_path(path, ink.at(0.5).opacity(layer.opacity));
                }
            }
        }
        Visualizer::Ring | Visualizer::RingBands => {
            let (cx, cy) = (left + width / 2., top + height / 2.);
            // The loudest the ring may reach is the edge of the drawing.
            let reach = (width.min(height) / 2. - radius - 10.).max(12.);
            // Mirror the bands so the ring is symmetric left to right, and
            // smooth them into many more points than there are bands.
            let mirrored: Vec<f32> = levels.iter().chain(levels.iter().rev()).copied().collect();
            let around = crate::visualizer::curve(&mirrored, 3, true);
            let total = around.len();
            // Quiet detail is lifted so the ring is never a bare circle.
            let lift = |level: f32| level.powf(0.7);
            let spot = |i: usize, r: f32| {
                let angle = std::f32::consts::TAU * i as f32 / total as f32 - std::f32::consts::FRAC_PI_2 + turn;
                at(cx + r * angle.cos(), cy + r * angle.sin())
            };
            if style == Visualizer::Ring {
                // A soft filled halo under the line, then the line itself.
                let outline = |extra: f32| -> Vec<Point<Pixels>> {
                    (0..total).map(|i| spot(i, radius + 8. + lift(around[i]) * reach * extra)).collect()
                };
                let mut halo = PathBuilder::fill();
                for (i, to) in outline(1.).into_iter().enumerate() {
                    if i == 0 { halo.move_to(to) } else { halo.line_to(to) }
                }
                halo.close();
                if let Ok(path) = halo.build() {
                    window.paint_path(path, p.primary.opacity(0.16));
                }
                // An echo of the shape closer in gives it depth.
                let behind = p.surface.blend(p.primary.opacity(0.16));
                for (extra, width, alpha) in [(0.55, 2., 0.45), (1., 3., 1.)] {
                    let mut points = outline(extra);
                    points.extend(points.first().copied());
                    ink.line(&points, width, alpha, behind, window);
                }
            } else {
                // Spokes: every other point, each a rounded bar growing outwards,
                // with a short echo of itself pointing inwards.
                for i in (0..total).step_by(2) {
                    let level = lift(around[i]);
                    let mut spoke = PathBuilder::stroke(px(4.));
                    spoke.move_to(spot(i, radius + 8.));
                    spoke.line_to(spot(i, radius + 12. + level * reach));
                    if let Ok(path) = spoke.build() {
                        window.paint_path(path, ink.at(i as f32 / total as f32).opacity(0.55 + 0.45 * level));
                    }
                }
            }
        }
        // Each has its own painter.
        Visualizer::Halo | Visualizer::Ridges | Visualizer::Dots | Visualizer::Led => {}
        Visualizer::AsciiBars | Visualizer::AsciiWave => {}
    }
}

/// Everything there is to know to draw a visualiser style.
#[derive(Clone)]
struct Drawing {
    style: Visualizer,
    levels: Vec<f32>,
    motion: Motion,
    ink: Ink,
    /// How far the ring has turned.
    turn: f32,
    p: Palette,
}

impl Drawing {
    /// Size of the cover in the middle of a ring style, as a share of the
    /// drawing's shorter side. It swells with the bass.
    fn cover_radius(&self) -> f32 {
        let bass = self.levels.iter().take(8).sum::<f32>() / 8.;
        if self.style == Visualizer::Halo { 0.29 * (1. + 0.12 * bass) } else { 0.3 * (1. + 0.08 * bass) }
    }

    fn paint(&self, bounds: Bounds<Pixels>, window: &mut Window) {
        let Self { style, levels, motion, ink, turn, p } = self;
        let radius = f32::from(bounds.size.width.min(bounds.size.height)) * self.cover_radius();
        match motion {
            Motion::Halo(past) => drawing::paint_halo(past, bounds, radius, ink, *p, window),
            Motion::Ridges { past, part, number } => {
                drawing::paint_ridges(levels, (past, *part, *number), bounds, ink, *p, window)
            }
            Motion::Beats(ages) => drawing::paint_dots(levels, ages, bounds, ink, *p, window),
            Motion::Peaks(peaks) => drawing::paint_led(levels, peaks, bounds, ink, *p, window),
            Motion::None if matches!(style, Visualizer::AsciiBars | Visualizer::AsciiWave) => {
                drawing::paint_ascii(*style, levels, bounds, p.primary, window)
            }
            Motion::None => paint_visualizer(*style, levels, bounds, radius, *turn, ink, *p, window),
        }
    }
}

/// A size in megabytes as people write it: "850 MB", "1 GB", "2.5 GB".
fn megabytes(mb: u64) -> String {
    if mb < 1024 {
        format!("{mb} MB")
    } else if mb % 1024 == 0 {
        format!("{} GB", mb / 1024)
    } else {
        format!("{:.1} GB", mb as f64 / 1024.)
    }
}

/// The song cache slider runs from 100 MB to 30 GB. Its scale is stretched so
/// the small sizes are not crammed into the first few pixels: position
/// 0.0..=1.0 maps to a size that multiplies evenly along the way.
fn cache_size_at(position: f32) -> u32 {
    let (least, most) = sources::SONG_CACHE_MB;
    let exact = least as f64 * (most as f64 / least as f64).powf(position.clamp(0., 1.) as f64);
    // Land on round numbers: steps of 50 MB below 1 GB, half gigabytes above.
    let step = if exact < 1024. { 50. } else { 512. };
    ((exact / step).round() * step).clamp(least as f64, most as f64) as u32
}

/// Where the slider sits for a size; the inverse of `cache_size_at`.
fn cache_slider_position(mb: u32) -> f32 {
    let (least, most) = sources::SONG_CACHE_MB;
    let mb = mb.clamp(least, most) as f64;
    ((mb / least as f64).ln() / (most as f64 / least as f64).ln()) as f32
}

/// The symphh mark: a pair of notes joined by a wave, on a rounded tile.
/// Both take the theme's colours, so it follows the palette and the cover.
fn logo(size: Pixels, p: Palette) -> Div {
    div().flex().flex_none().items_center().justify_center().size(size).rounded(size * 0.28).bg(p.primary).child(
        svg().path("icons/symphh.svg").size(size).text_color(p.surface),
    )
}

/// The frame of the panel beside the player: a title and a detail line,
/// with an optional control to their right, then content. A control too wide
/// to fit beside the title goes under it.
fn panel_frame(title: &'static str, detail: String, action: Option<AnyElement>, p: Palette) -> Div {
    v_flex().flex_1().min_w_0().h_full().pb_3().pr_1().child(
        h_flex()
            .flex_none()
            .flex_wrap()
            .px_8()
            .pb_4()
            .gap_x_4()
            .gap_y_2()
            .items_center()
            .justify_between()
            .child(
                v_flex()
                    .flex_1()
                    .min_w(px(200.))
                    .gap_1()
                    .child(div().font_family(DISPLAY_FONT).text_lg().font_weight(FontWeight::MEDIUM).child(title))
                    .child(div().text_sm().text_color(p.on_surface_variant).truncate().child(detail)),
            )
            .children(action),
    )
}

/// A virtual list with a scrollbar beside it.
fn scrolling_list(list: UniformList, handle: &UniformListScrollHandle) -> Div {
    div()
        .relative()
        .flex_1()
        .min_h_0()
        .w_full()
        .child(list.track_scroll(handle).size_full().pl_5().pr_6())
        .child(Scrollbar::vertical(handle))
}

/// M3 segmented buttons: one choice out of a few.
fn segmented(
    id: &'static str,
    labels: &[&'static str],
    selected: usize,
    on_pick: impl Fn(&Vec<usize>, &mut Window, &mut App) + 'static,
) -> ButtonGroup {
    ButtonGroup::new(id)
        .outline()
        .children(
            labels.iter().enumerate().map(|(i, label)| Button::new(*label).label(*label).selected(i == selected)),
        )
        .on_click(on_pick)
}

/// Segmented buttons that pick one of `options`, each a value and its name.
fn choices<T: Copy + PartialEq + 'static>(
    id: &'static str,
    options: &[(T, &'static str)],
    selected: T,
    usable: bool,
    on_pick: impl Fn(&T, &mut Window, &mut App) + 'static,
) -> ButtonGroup {
    let values: Vec<T> = options.iter().map(|(value, _)| *value).collect();
    ButtonGroup::new(id)
        .outline()
        .disabled(!usable)
        // Of equal width where the group is given more room than it needs.
        .children(options.iter().map(|(value, label)| {
            Button::new(*label).label(*label).flex_1().selected(*value == selected)
        }))
        .on_click(move |picked: &Vec<usize>, window, cx| {
            if let Some(value) = picked.first().and_then(|&n| values.get(n)) {
                on_pick(value, window, cx);
            }
        })
}

/// M3 filter chip.
fn filter_chip(id: impl Into<ElementId>, label: String, selected: bool, p: Palette) -> Stateful<Div> {
    h_flex()
        .id(id)
        .flex_none()
        .h(px(32.))
        .px_3()
        .gap_1()
        .items_center()
        .rounded(px(8.))
        .text_sm()
        .cursor_pointer()
        .map(|d| {
            if selected {
                d.bg(p.secondary_container)
                    .text_color(p.on_secondary_container)
                    .child(Icon::new(IconName::Check).small())
            } else {
                d.border_1().border_color(p.outline).text_color(p.on_surface_variant).hover(|s| s.bg(p.hover()))
            }
        })
        .child(label)
}

/// One row on the Settings page: label and detail on the left, control on the right.
fn setting_row(label: &'static str, detail: &'static str, control: impl IntoElement, p: Palette) -> Div {
    h_flex()
        .gap_6()
        .items_center()
        .justify_between()
        .child(
            v_flex()
                .flex_1()
                .min_w_0()
                .child(div().child(label))
                .child(div().text_xs().text_color(p.on_surface_variant).child(detail)),
        )
        .child(control)
}

fn section(title: &'static str, content: impl IntoElement) -> impl IntoElement {
    v_flex()
        .w_full()
        .min_w_0()
        .gap_3()
        .child(div().font_family(DISPLAY_FONT).text_lg().font_weight(FontWeight::MEDIUM).child(title))
        .child(content)
}

fn empty_state(icon: Lucide, title: &str, body: &str, p: Palette) -> Div {
    v_flex()
        .flex_1()
        .items_center()
        .justify_center()
        .gap_3()
        .p_8()
        .child(
            div()
                .size(px(72.))
                .flex()
                .items_center()
                .justify_center()
                .rounded_full()
                .bg(p.secondary_container)
                .child(Icon::new(icon).with_size(px(32.)).text_color(p.on_secondary_container)),
        )
        .child(div().text_xl().child(title.to_string()))
        .child(
            div()
                .max_w(px(420.))
                .text_sm()
                .text_center()
                .text_color(p.on_surface_variant)
                .child(body.to_string()),
        )
}

fn back_button(
    label: &'static str,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    h_flex().child(
        Button::new("back")
            .ghost()
            .rounded(ButtonRounded::Size(px(20.)))
            .icon(Icon::new(IconName::ArrowLeft))
            .label(label)
            .on_click(on_click),
    )
}

/// Cover art from the cache, or a tonal placeholder derived from `seed`. The
/// placeholder also shows while the image loads, so covers never pop in from blank.
fn cover(path: Option<&PathBuf>, seed: &str, size: Pixels, radius: Pixels) -> AnyElement {
    let hue = hue_of(seed);
    match path {
        Some(path) => img(path.clone())
            .flex_none()
            .size(size)
            .rounded(radius)
            .object_fit(ObjectFit::Cover)
            .with_loading(move || art(hue, size, radius).into_any_element())
            .with_fallback(move || art(hue, size, radius).into_any_element())
            .into_any_element(),
        None => art(hue, size, radius).into_any_element(),
    }
}

/// M3 assist chip, used to show which source a track comes from and to mark
/// a playlist as "Smart".
fn chip(label: &'static str, p: Palette) -> impl IntoElement {
    div()
        .flex_none()
        .h(px(24.))
        .px_2()
        .flex()
        .items_center()
        .rounded(px(8.))
        .border_1()
        .border_color(p.outline_variant)
        .text_xs()
        .text_color(p.on_surface_variant)
        .child(label)
}

fn time_label(text: String, p: Palette) -> Div {
    div().w(px(48.)).text_xs().text_color(p.on_surface_variant).child(text)
}

fn icon_button(id: &'static str, icon: impl Into<Icon>, tooltip: &'static str) -> Button {
    Button::new(id).ghost().rounded(ButtonRounded::Size(px(20.))).icon(icon.into()).tooltip(tooltip)
}

/// How lively the music counts as when it isn't being measured, 0..=1.
const QUIET_ENERGY: f32 = 0.33;

/// How long the seek bar can wait before it is drawn again while music plays.
/// `None` means it is drawn with every frame of the screen, which the moving
/// wave and colours need. A plain bar waits until it has moved half a pixel.
fn seek_redraw(every_frame: bool, width: f32, secs: u32, speed: f32) -> Option<Duration> {
    if every_frame {
        return None;
    }
    // The time beside the bar has to stay right too, so half a second at most.
    const LONGEST: f32 = 0.5;
    let pixels_a_second = width * speed / secs.max(1) as f32;
    let wait = if secs > 0 && pixels_a_second > 0. { (0.5 / pixels_a_second).min(LONGEST) } else { LONGEST };
    Some(Duration::from_secs_f32(wait))
}

/// Where these tracks are in the library now. Ones it does not hold are left out.
fn held_tracks(library: &Library, keys: &[TrackKey]) -> Vec<usize> {
    keys.iter().filter_map(|key| library.by_key.get(key).copied()).collect()
}

/// Library indices of an album's tracks, found the way its page finds it.
fn album_tracks(library: &Library, artist: &str, title: &str) -> Vec<usize> {
    let album = library.albums.iter().find(|a| a.artist == artist && a.title == title);
    album.map(|a| a.tracks.clone()).unwrap_or_default()
}

/// Library indices of an artist's tracks, album by album.
fn artist_tracks(library: &Library, name: &str) -> Vec<usize> {
    let artist = library.artists.iter().find(|a| a.name == name);
    artist.into_iter().flat_map(|a| &a.albums).flat_map(|&i| library.albums[i].tracks.iter().copied()).collect()
}

/// The entries of a server's playlist that the library does not hold, each
/// once, in the order they first come up.
fn unknown_tracks(known: &HashMap<TrackKey, usize>, entries: &[Track]) -> Vec<Track> {
    let mut seen = HashSet::new();
    entries
        .iter()
        .filter(|track| {
            let key = track.key();
            !known.contains_key(&key) && seen.insert(key)
        })
        .cloned()
        .collect()
}

/// Where things are in a queue that some tracks were taken out of.
#[derive(Debug, PartialEq)]
struct Thinned {
    /// The playing track, or the one after it if that was taken out. Can be
    /// past the end when nothing follows.
    position: usize,
    /// Whether the playing track was taken out.
    playing_went: bool,
    lined_up: Option<usize>,
}

/// Take the tracks that `gone` picks out of a queue. `lined_up` has already
/// been handed to the player to follow the one at `position`, so it stays
/// for as long as that one does. `None` when nothing had to go.
fn thin_out<T>(
    queue: &mut Vec<T>,
    position: usize,
    lined_up: Option<usize>,
    gone: impl Fn(&T) -> bool,
) -> Option<Thinned> {
    let playing_went = queue.get(position).is_some_and(&gone);
    let lined_up = lined_up.filter(|_| !playing_went);
    let stays: Vec<bool> = queue.iter().enumerate().map(|(n, item)| lined_up == Some(n) || !gone(item)).collect();
    if stays.iter().all(|stays| *stays) {
        return None;
    }
    // A place moves up by as many as went before it.
    let moved = |place: usize| stays.iter().take(place).filter(|stays| **stays).count();
    let thinned = Thinned { position: moved(position), playing_went, lined_up: lined_up.map(moved) };
    let mut each = stays.iter();
    queue.retain(|_| each.next().is_some_and(|stays| *stays));
    Some(thinned)
}

/// `items` in a random order. `random` gives a number below the one it gets.
fn mixed<T>(mut items: Vec<T>, mut random: impl FnMut(usize) -> usize) -> Vec<T> {
    // From the end, swap each with one of those not placed yet, or itself.
    for last in (1..items.len()).rev() {
        items.swap(last, random(last + 1));
    }
    items
}

/// How far the flowing colours have moved, in turns, `seconds` after `drift`.
/// `energy` is how lively the music is, 0..=1.
fn drifted(drift: f32, seconds: f32, energy: f32) -> f32 {
    (drift + seconds.min(0.1) * (0.06 + 0.12 * energy)) % 1.
}

/// Where to divide `length` pixels of a line whose colour changes along it.
fn colour_pieces(length: f32) -> Vec<(f32, f32)> {
    const LONGEST: f32 = 24.;
    let pieces = (length.max(0.) / LONGEST).ceil();
    let at = |n: f32| if n == pieces { length } else { n * LONGEST };
    (0..pieces as usize).map(|n| (at(n as f32), at(n as f32 + 1.))).collect()
}

#[cfg(test)]
mod tests {
    // Not `super::*`: GPUI has a `test` attribute of its own.
    use super::{
        Duration, HashMap, Library, Locator, PlaylistInfo, QUIET_ENERGY, ServerPlaylists, Thinned, Track, TrackKey, album_tracks,
        artist_tracks, colour_pieces, drifted, held_tracks, mixed, no_rows_text, seek_redraw, server_playlist_detail, thin_out,
        unknown_tracks,
    };

    #[test]
    fn a_hidden_sources_songs_leave_the_queue() {
        // Capitals are from the source that gets switched off.
        let thinned = |queue: &str, position, lined_up| {
            let mut queue: Vec<char> = queue.chars().collect();
            let result = thin_out(&mut queue, position, lined_up, |c| c.is_uppercase());
            (queue.into_iter().collect::<String>(), result)
        };
        let at = |position, playing_went, lined_up| Some(Thinned { position, playing_went, lined_up });
        assert_eq!(thinned("abc", 1, Some(2)), ("abc".into(), None), "nothing to do");
        assert_eq!(thinned("", 0, None), ("".into(), None));
        // The playing song goes on, wherever it ends up.
        assert_eq!(thinned("AbCdE", 3, None), ("bd".into(), at(1, false, None)));
        // It was hidden itself: the next one left takes its place.
        assert_eq!(thinned("aBCd", 1, None), ("ad".into(), at(1, true, None)));
        assert_eq!(thinned("aB", 1, None), ("a".into(), at(1, true, None)), "nothing follows");
        assert_eq!(thinned("AB", 0, Some(1)), ("".into(), at(0, true, None)));
        // The player already holds the lined-up song.
        assert_eq!(thinned("AbCD", 1, Some(3)), ("bD".into(), at(0, false, Some(1))));
        assert_eq!(thinned("Abc", 1, Some(2)), ("bc".into(), at(0, false, Some(1))));
    }

    #[test]
    fn a_mixed_list_has_every_song_once_in_any_place() {
        // A repeatable stand-in for the player's random numbers.
        let mut state = 0x9E37_79B9_7F4A_7C15_u64;
        let mut random = |below: usize| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            (state % below as u64) as usize
        };
        let songs: Vec<usize> = (0..200).collect();
        let first = mixed(songs.clone(), &mut random);
        let mut sorted = first.clone();
        sorted.sort();
        assert_eq!(sorted, songs, "nothing missing, nothing twice");
        assert_ne!(first, songs);
        assert_ne!(mixed(songs, &mut random), first, "another order the next time");

        // Of three songs, each comes first, second and last about equally often.
        let mut places = [[0; 3]; 3];
        for _ in 0..3000 {
            for (place, song) in mixed(vec![0, 1, 2], &mut random).into_iter().enumerate() {
                places[song][place] += 1;
            }
        }
        assert!(places.iter().flatten().all(|times| (850..1150).contains(times)), "{places:?}");
        assert!(mixed(Vec::<usize>::new(), &mut random).is_empty());
        assert_eq!(mixed(vec![7], &mut random), [7]);
    }

    #[test]
    fn colours_go_once_around_in_about_ten_seconds() {
        let after = |seconds: u32| (0..seconds * 60).fold(0., |drift, _| drifted(drift, 1. / 60., QUIET_ENERGY));
        assert!((0.4..0.6).contains(&after(5)), "{}", after(5));
        let around = after(10);
        assert!(around < 0.1 || around > 0.9, "{around}");
        assert!(drifted(0., 1. / 60., 1.) > drifted(0., 1. / 60., 0.), "quicker when the music is loud");
        assert!(drifted(0.99, 0.1, 1.) < 0.1, "it starts over, rather than growing without end");
        // After a pause in drawing, the colours go on from where they were.
        assert!(drifted(0., 60., 0.) < 0.05);
    }

    #[test]
    fn a_line_is_divided_into_short_joined_pieces() {
        for length in [3., 24., 25., 560., 1999.5] {
            let pieces = colour_pieces(length);
            assert_eq!(pieces.first().unwrap().0, 0.);
            assert_eq!(pieces.last().unwrap().1, length);
            assert!(pieces.windows(2).all(|two| two[0].1 == two[1].0), "{length}: a gap");
            assert!(pieces.iter().all(|(from, to)| to > from && to - from <= 24.), "{length}: {pieces:?}");
        }
        assert!(colour_pieces(0.).is_empty(), "nothing has played yet");
    }

    #[test]
    fn a_moving_seek_bar_follows_the_screen() {
        assert_eq!(seek_redraw(true, 560., 240, 1.), None);
    }

    #[test]
    fn a_plain_seek_bar_waits_until_it_has_moved() {
        // 560 pixels in 280 seconds is two pixels a second.
        assert_eq!(seek_redraw(false, 560., 280, 1.), Some(Duration::from_millis(250)));
        // Twice the speed, half the wait.
        assert_eq!(seek_redraw(false, 560., 280, 2.), Some(Duration::from_millis(125)));
    }

    #[test]
    fn a_plain_seek_bar_never_waits_longer_than_the_clock() {
        let longest = Some(Duration::from_millis(500));
        assert_eq!(seek_redraw(false, 560., 36_000, 1.), longest, "a ten-hour track");
        assert_eq!(seek_redraw(false, 560., 0, 1.), longest, "a track of unknown length");
        assert_eq!(seek_redraw(false, 0., 280, 1.), longest, "a bar that was never laid out");
    }

    fn song(id: &str) -> Track {
        Track {
            source_id: "src".into(),
            locator: Locator::Subsonic(id.into()),
            title: id.into(),
            artist: "a".into(),
            album: "b".into(),
            album_artist: "a".into(),
            disc: 1,
            number: 0,
            secs: 0,
            added: 0,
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
    fn songs_new_to_the_library_are_added_once() {
        let known: HashMap<TrackKey, usize> = [(song("1").key(), 0)].into();
        let entries = [song("1"), song("2"), song("2"), song("3")];
        let new: Vec<String> = unknown_tracks(&known, &entries).into_iter().map(|t| t.title).collect();
        assert_eq!(new, ["2", "3"]);
        assert!(unknown_tracks(&known, &[song("1")]).is_empty());
    }

    #[test]
    fn a_playlists_new_songs_are_found_once_added_and_a_repeat_stays() {
        let entries = [song("1"), song("2"), song("2"), song("3")];
        let keys: Vec<TrackKey> = entries.iter().map(Track::key).collect();
        let mut tracks = vec![song("1")];
        let before = Library::build(tracks.clone());
        assert_eq!(held_tracks(&before, &keys).len(), 1);
        tracks.extend(unknown_tracks(&before.by_key, &entries));
        let after = Library::build(tracks);
        assert_eq!(after.tracks.len(), 3);
        let titles: Vec<&str> =
            held_tracks(&after, &keys).into_iter().map(|i| after.tracks[i].title.as_str()).collect();
        assert_eq!(titles, ["1", "2", "2", "3"]);
    }

    fn listed(id: &str, name: &str) -> PlaylistInfo {
        PlaylistInfo { id: id.into(), name: name.into(), songs: 2, smart: false }
    }

    #[test]
    fn a_servers_list_is_replaced_only_by_a_good_answer() {
        let mut kept = ServerPlaylists::default();
        kept.list_answered(Ok(vec![listed("p1", "Mix"), listed("p2", "Road trip")]));
        kept.store(listed("p1", "Mix"), "p1".into(), &[song("1")]);
        kept.store(listed("p2", "Road trip"), "p2".into(), &[song("2")]);

        kept.list_answered(Err(anyhow::anyhow!("no answer")));
        assert_eq!(kept.lists, [listed("p1", "Mix"), listed("p2", "Road trip")]);
        assert_eq!(kept.error.as_deref(), Some("no answer"));
        assert_eq!(kept.songs.len(), 2);

        kept.list_answered(Ok(vec![listed("p2", "Long road trip"), listed("p3", "New")]));
        assert_eq!(kept.lists, [listed("p2", "Long road trip"), listed("p3", "New")]);
        assert_eq!(kept.error, None);
        assert_eq!(kept.songs, HashMap::from([("p2".to_string(), vec![song("2").key()])]), "p1 is no longer listed");
    }

    #[test]
    fn a_fetched_playlist_is_kept_until_the_server_drops_it() {
        let mut kept = ServerPlaylists::default();
        kept.list_answered(Ok(vec![listed("p1", "Mix"), listed("p2", "Road trip")]));
        kept.store(listed("p1", "New mix"), "p1".into(), &[song("2"), song("1"), song("2")]);
        assert_eq!(kept.lists, [listed("p1", "New mix"), listed("p2", "Road trip")], "its row, in its place");
        assert_eq!(kept.songs["p1"], [song("2").key(), song("1").key(), song("2").key()]);
        kept.store(listed("p3", "Unlisted"), "p3".into(), &[]);
        assert_eq!(kept.lists.last(), Some(&listed("p3", "Unlisted")));
        assert!(kept.songs["p3"].is_empty());

        kept.forget("p1");
        assert_eq!(kept.lists, [listed("p2", "Road trip"), listed("p3", "Unlisted")]);
        assert!(!kept.songs.contains_key("p1") && kept.songs.contains_key("p3"));
    }

    #[test]
    fn an_open_menu_keeps_to_what_was_clicked() {
        let by = |id: &str, artist: &str, album: &str| Track {
            album_artist: artist.into(),
            album: album.into(),
            ..song(id)
        };
        let songs = [by("2", "Mira", "Tide"), by("3", "Mira", "Tide"), by("4", "Oak", "Tide")];
        let clicked = [songs[1].key()];
        let before = Library::build(songs.to_vec());
        // A playlist brings in a song that sorts in front of all the others.
        let mut more = songs.to_vec();
        more.push(by("1", "Abel", "First"));
        let after = Library::build(more);
        let titles = |tracks: Vec<usize>, library: &Library| -> Vec<String> {
            tracks.into_iter().map(|i| library.tracks[i].title.clone()).collect()
        };
        assert_ne!(held_tracks(&before, &clicked), held_tracks(&after, &clicked), "the song has moved");
        for library in [&before, &after] {
            assert_eq!(titles(held_tracks(library, &clicked), library), ["3"]);
            assert_eq!(titles(album_tracks(library, "Mira", "Tide"), library), ["2", "3"]);
            assert_eq!(titles(artist_tracks(library, "Oak"), library), ["4"]);
        }
        // What has left the library gives nothing to act on.
        let empty = Library::default();
        assert!(held_tracks(&empty, &clicked).is_empty());
        assert!(album_tracks(&empty, "Mira", "Tide").is_empty());
        assert!(artist_tracks(&empty, "Oak").is_empty());
    }

    #[test]
    fn a_server_playlist_says_what_it_is_and_where() {
        assert_eq!(server_playlist_detail(false, 41, 0, "music.example.org"), "41 tracks · on music.example.org");
        assert_eq!(server_playlist_detail(true, 1, 0, "h"), "Smart playlist · 1 track · on h");
        assert_eq!(
            server_playlist_detail(true, 48, 2, "h"),
            "Smart playlist · 48 tracks · 2 not available right now · on h"
        );
    }

    #[test]
    fn a_server_playlist_without_rows_says_why() {
        // Arguments: songs fetched, request under way, source syncing, source read.
        let retry = "It could not be loaded. Press Refresh to try again.";
        let empty = "This playlist is empty on the server.";
        let waiting = "Its songs will show once this server's library has been read.";
        for (syncing, read) in [(false, false), (false, true), (true, false), (true, true)] {
            assert_eq!(no_rows_text(None, true, syncing, read), "Loading…");
            assert_eq!(no_rows_text(None, false, syncing, read), retry);
        }
        // A refresh under way leaves what was shown last.
        for loading in [false, true] {
            for (syncing, read) in [(false, false), (false, true), (true, false), (true, true)] {
                assert_eq!(no_rows_text(Some(0), loading, syncing, read), empty);
            }
            assert_eq!(no_rows_text(Some(3), loading, true, false), waiting);
            assert_eq!(no_rows_text(Some(3), loading, true, true), waiting);
            assert_eq!(
                no_rows_text(Some(3), loading, false, false),
                "This server's library could not be read. Press Rescan for it on the Sources page."
            );
            assert_eq!(no_rows_text(Some(3), loading, false, true), retry);
        }
    }
}
