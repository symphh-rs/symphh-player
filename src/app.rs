//! The main window: title bar with search, navigation rail, library pages,
//! sources management and the now-playing bar.

mod album;
mod along;
mod arrange;
mod equaliser;
mod fades;
mod headphones;
mod key;
mod output;
mod playlists;
mod queue;
mod search;
mod shelves;
mod sleep;
mod start;
mod switcher;
mod together;
mod tone;
mod visual;
mod volume;

use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::cell::Cell;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Duration;

use gpui_kit::assets::IconName as Lucide;
use gpui_kit::base::ScrollBounce;
use gpui_kit::component::button::{Button, ButtonCustomVariant, ButtonRounded, ButtonVariants as _};
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::radio::Radio;
use gpui_kit::component::scroll::{ScrollableElement as _, Scrollbar, ScrollbarMode};
use gpui_kit::component::switch::Switch;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::kbd::Kbd;
use gpui_kit::component::menu::{ContextMenuExt as _, DropdownMenu as _, PopupMenuItem};
use gpui_kit::component::slider::{Slider, SliderEvent, SliderState, SliderValue};
use gpui_kit::component::{
    Disableable as _, Icon, IconName, InteractiveElementExt as _, Placement, Selectable as _, Side, Sizable as _, Theme, TitleBar, h_flex, v_flex,
};
use gpui_kit::prelude::*;
use gpui_kit::*;
use serde::{Deserialize, Serialize};

use crate::audio_info;
use crate::backdrop::{self, Mood};
use crate::dictionary::{self, Dictionary};
use crate::drawing::{self, Motion};
use crate::covers::Covers;
use crate::config::{self, Across, Collections, LyricPlace, Levelling, LyricsChoice, Playback, Playlist, Repeat, ColorStyle, LyricsSize, PlayerLayout, PlayerPanel, VisualLayout, Visualizer, Settings, SourceConfig, SourceKind, StreamingFormat, ThemeChoice, STREAMING_BITRATES};
use crate::library::{
    Library, LyricLine, LyricsTiming, Locator, SourceArtist, Track, TrackKey, current_lyric, format_time, hue_of, lyric_move,
    parse_lyrics, until_next_lyric,
};
use crate::equal;
use crate::kept::{self, Files};
use crate::media::{self, Media};
use crate::outputs::{self, News};
use crate::order::{self, Entry, Heard};
use crate::own::{self, Own, TapPlays};
use crate::material::{self, DISPLAY_FONT, Material as _, Palette, art};
use crate::player::{Audio, EQ_BANDS, EQ_PRESETS, EQ_RANGE, Player};
use crate::channels::MixLevel;
use crate::resample::{Quality, Resampling};
use crate::scrobble::{Listening, Reporter};
use crate::settings_search::Words;
use crate::sorting::{self, ALBUM_SORTS, ARTIST_SORTS, ArtistSort, TRACK_SORTS, TrackSort};
use crate::sources::subsonic::{PlaylistInfo, ServerLibrary};
use crate::sources::{self, Conversion, Fetched, ServerKind, Song, Waiting};
use crate::window_place::Follower;
use crate::words::plural;

use self::playlists::{Asking, Deleted};
use self::tone::Tone;

const ROW: Pixels = px(56.);
/// How often a Jellyfin server is told that a song is still on. It takes
/// five minutes without a word to mean that the song is over.
const STILL_PLAYING_EVERY: Duration = Duration::from_secs(30);
/// How long closing the app may wait for a server to be told that the song is
/// over.
const LAST_WORD: Duration = Duration::from_millis(500);
/// How long a track may be waited for before it is said.
const SAY_AFTER: Duration = Duration::from_millis(500);
/// A song put on this soon after another one is one of several that are passed
/// by, and is fetched only once it has been on for a moment.
const HURRY: Duration = Duration::from_millis(700);
const SETTLES: Duration = Duration::from_millis(350);
/// A track that breaks off this few seconds after the place where it did so
/// before gets no further by being asked for again.
const NO_FURTHER: f32 = 5.;
/// Width of the navigation rail.
const RAIL: Pixels = px(88.);
/// How much wider than a source's name the one is who is listened along with.
const ALONG_WIDER: f32 = 90.;
/// Where the Cutoff slider rests, in percent, while the cutoff is automatic.
const CUTOFF_RESTING: f32 = 95.;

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

/// The tabs of the Settings page, in their order.
const SETTINGS_TABS: [&str; 8] =
    ["Appearance", "Home", "Playback", "Equaliser", "Lyrics", "Library", "Shortcuts", "About"];

/// What a click on a song in a list can do.
const CLICK_PLAYS: [(TapPlays, &str); 3] =
    [(TapPlays::List, "Plays the list from it"), (TapPlays::One, "Plays only it"), (TapPlays::Next, "Plays it next")];

/// The choices of the sleep timer. `Shell::set_sleep` knows them by their place.
const SLEEP_CHOICES: [&str; 5] = ["Off", "15 min", "30 min", "60 min", "End of track"];

/// How many seconds the music fades before the sleep timer ends.
const SLEEP_FADES: [(u32, &str); 5] = [(0, "Off"), (10, "10 s"), (30, "30 s"), (60, "1 min"), (300, "5 min")];

/// Every shortcut, in the order the Settings page lists them. `{step}` stands
/// for the chosen number of seconds.
const SHORTCUTS: [(&str, &str); 28] = [
    ("space", "Play or pause"),
    (sec!("right"), "Next track"),
    (sec!("left"), "Previous track"),
    ("right", "Forward {step} seconds"),
    ("left", "Back {step} seconds"),
    (sec!("up"), "Volume up"),
    (sec!("down"), "Volume down"),
    ("m", "Mute"),
    ("s", "Shuffle"),
    ("r", "Repeat"),
    (sec!("f"), "Search"),
    ("n", "Open or close now playing"),
    ("down", "Go through the songs in the queue"),
    ("alt-up", "Move a song up in the queue"),
    ("alt-down", "Move a song down in the queue"),
    ("delete", "Take a song out of the queue"),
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

/// What a shortcut does, with Left and Right jumping by `step` seconds.
fn shortcut_does(what: &str, step: u32) -> String {
    what.replace("{step}", &step.to_string())
}

/// Free services sympHH asks for things, run by other people at their own cost.
/// Someone sympHH has to thank: what for in a word or two, who, what for in
/// a sentence, where they live, and an icon for what they do.
struct Credit {
    role: &'static str,
    name: &'static str,
    what: &'static str,
    url: &'static str,
    /// What they do, as a symbol: drawn for those with no mark of their own.
    icon: Lucide,
    /// Their own mark, where one could be had from them: a picture kept in
    /// `assets/credits`. Drawn in place of the icon.
    picture: Option<&'static str>,
}

const ABOUT_SERVICES: [Credit; 7] = [
    Credit { role: "Lyrics", name: "LRCLIB", what: "Lyrics, timed and plain, from a free and open database kept up by its community.", url: "https://lrclib.net", icon: Lucide::MicVocal, picture: Some("credits/lrclib.png") },
    Credit { role: "Original titles", name: "Apple Music catalogue", what: "Original titles of songs known by a translated one, to find their lyrics.", url: "https://music.apple.com", icon: Lucide::Apple, picture: Some("credits/apple-music.png") },
    Credit { role: "Which release", name: "MusicBrainz", what: "The open music encyclopedia, used to find which release an album is.", url: "https://musicbrainz.org", icon: Lucide::Brain, picture: Some("credits/musicbrainz.png") },
    Credit { role: "Album covers", name: "Cover Art Archive", what: "Album covers, a joint project of MusicBrainz and the Internet Archive.", url: "https://coverartarchive.org", icon: Lucide::Images, picture: None },
    Credit { role: "Translation", name: "MyMemory", what: "Machine translation of lyrics, within its free daily allowance.", url: "https://mymemory.translated.net", icon: Lucide::Languages, picture: Some("credits/mymemory.png") },
    Credit { role: "Headphone profiles", name: "AutoEq", what: "Equaliser profiles for thousands of measured headphones, by Jaakko Pasanen.", url: "https://github.com/jaakkopasanen/AutoEq", icon: Lucide::Headphones, picture: None },
    Credit { role: "Code, builds, updates", name: "GitHub", what: "Hosts the source code, builds the releases and serves the updates.", url: "https://github.com/symphh-rs/sympHH-desktop", icon: Lucide::Github, picture: Some("credits/github.png") },
];

/// The software, data and fonts inside sympHH.
const ABOUT_BUILT_WITH: [Credit; 16] = [
    Credit { role: "Language", name: "Rust", what: "The language sympHH is written in.", url: "https://www.rust-lang.org", icon: Lucide::Cog, picture: Some("credits/rust.png") },
    Credit { role: "Interface", name: "GPUI", what: "The interface framework from the Zed editor.", url: "https://github.com/zed-industries/gpui", icon: Lucide::AppWindow, picture: Some("credits/gpui.png") },
    Credit { role: "Widgets", name: "GPUI Kit", what: "Buttons, sliders, menus and the rest of the widgets, from Longbridge.", url: "https://github.com/longbridge/gpui-kit", icon: Lucide::Blocks, picture: Some("credits/gpui-kit.png") },
    Credit { role: "Icons", name: "Lucide", what: "The icons.", url: "https://lucide.dev", icon: Lucide::Shapes, picture: Some("credits/lucide.png") },
    Credit { role: "Audio", name: "rodio, Symphonia, opus1 and rubato", what: "Decoding, resampling and playing audio; opus1 decodes Opus.", url: "https://github.com/RustAudio/rodio", icon: Lucide::AudioWaveform, picture: Some("credits/rodio.png") },
    Credit { role: "Speed", name: "timestretch", what: "Keeping the pitch when music plays faster or slower.", url: "https://github.com/robmorgan/timestretch-rs", icon: Lucide::Gauge, picture: None },
    Credit { role: "Tags", name: "Lofty", what: "Reading tags and embedded covers from music files.", url: "https://github.com/Serial-ATA/lofty-rs", icon: Lucide::Tags, picture: None },
    Credit { role: "Japanese words", name: "Lindera and IPADIC", what: "Splitting Japanese into words and finding their readings, with the IPA dictionary.", url: "https://github.com/lindera/lindera", icon: Lucide::Scissors, picture: Some("credits/lindera.png") },
    Credit { role: "Japanese dictionary", name: "SudachiDict", what: "A larger dictionary for Japanese readings, from Works Applications.", url: "https://github.com/WorksApplications/SudachiDict", icon: Lucide::BookA, picture: Some("credits/sudachidict.png") },
    Credit { role: "Chinese readings", name: "pinyin", what: "Readings for Chinese lyrics.", url: "https://github.com/mozillazg/rust-pinyin", icon: Lucide::WholeWord, picture: None },
    Credit { role: "Colour", name: "material-colors", what: "Material You colour schemes from an album cover.", url: "https://github.com/Aiving/material-colors", icon: Lucide::Palette, picture: None },
    Credit { role: "Media keys", name: "souvlaki", what: "Media keys and desktop media controls.", url: "https://github.com/Sinono3/souvlaki", icon: Lucide::KeyboardMusic, picture: None },
    Credit { role: "Staying awake", name: "keepawake", what: "Keeping the screen on while the visualiser runs.", url: "https://github.com/segevfiner/keepawake-rs", icon: Lucide::Coffee, picture: None },
    Credit { role: "Network", name: "ureq", what: "Talking to servers.", url: "https://github.com/algesten/ureq", icon: Lucide::Globe, picture: None },
    Credit { role: "Text typeface", name: "Rubik", what: "The text typeface, by Hubert and Fischer, Meir Sadan and Cyreal.", url: "https://fonts.google.com/specimen/Rubik", icon: Lucide::Type, picture: Some("credits/google-fonts.png") },
    Credit { role: "Display typeface", name: "Gabarito", what: "The display typeface, by Naipe Foundry.", url: "https://fonts.google.com/specimen/Gabarito", icon: Lucide::ALargeSmall, picture: Some("credits/google-fonts.png") },
];

/// Where ideas came from, and what sympHH plays from.
const ABOUT_INSPIRED_BY: [Credit; 7] = [
    Credit { role: "Plays from", name: "Navidrome", what: "A music server sympHH plays from, and the Subsonic API it speaks.", url: "https://www.navidrome.org", icon: Lucide::Sailboat, picture: Some("credits/navidrome.png") },
    Credit { role: "Plays from", name: "Jellyfin", what: "The free media server sympHH plays from.", url: "https://jellyfin.org", icon: Lucide::Fish, picture: Some("credits/jellyfin.png") },
    Credit { role: "One player, every source", name: "Symfonium", what: "The idea of one player for every source.", url: "https://symfonium.app", icon: Lucide::Music4, picture: Some("credits/symfonium.png") },
    Credit { role: "Finding lyrics", name: "Feishin", what: "A desktop player for self-hosted music, and how it finds lyrics.", url: "https://github.com/jeffvli/feishin", icon: Lucide::Disc3, picture: Some("credits/feishin.png") },
    Credit { role: "Analysing sound", name: "cava", what: "How a good audio visualiser analyses sound.", url: "https://github.com/karlstav/cava", icon: Lucide::AudioLines, picture: None },
    Credit { role: "Material on Linux", name: "end-4 dots-hyprland and iNiR", what: "Material design on the Linux desktop.", url: "https://github.com/end-4/dots-hyprland", icon: Lucide::LayoutDashboard, picture: None },
    Credit { role: "Screenshot music", name: "NoCopyrightSounds", what: "The music in the screenshots.", url: "https://ncs.io", icon: Lucide::Headphones, picture: Some("credits/ncs.png") },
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
        Rc::new(move |this, window, cx| {
            let picked = this.keys_of(tracks(this));
            if !picked.is_empty() {
                // It has a field for a name too, which is the same one.
                this.stop_asking(window, cx);
                this.adding = Some(picked);
                cx.notify();
            }
        }),
    ))
}

/// The playlists a menu can add to, by id and name, as it is opened.
fn playlists_to_offer(shell: &WeakEntity<Shell>, cx: &App) -> Vec<(String, String)> {
    let listed = |this: &Shell, _: &App| this.own_playlists().map(|list| (list.id.clone(), list.name.clone())).collect();
    shell.read_with(cx, listed).unwrap_or_default()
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

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum View {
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

    /// The page this one belongs under: where Back leads when the way here
    /// is not known.
    fn parent(&self) -> Option<View> {
        match self {
            View::Album { .. } => Some(View::Albums),
            View::Artist(_) => Some(View::Artists),
            View::Liked | View::Playlist(_) | View::ServerPlaylist { .. } => Some(View::Playlists),
            View::Player | View::Settings => Some(View::Home),
            _ => None,
        }
    }
}

/// Somewhere the user was: a page, what the search box said over it, and how
/// far things were scrolled there.
#[derive(Clone, Debug, PartialEq)]
struct Place {
    view: View,
    /// What the search box said. With something in it, the results covered
    /// the page.
    query: String,
    /// How far the page, the Home page's row of albums and the search
    /// results were scrolled.
    page: Point<Pixels>,
    recent: Point<Pixels>,
    results: ListOffset,
    /// Whether the results showed all artists and all albums.
    whole: [bool; 2],
}

impl Place {
    /// A page opened anew: nothing searched for, and at its top.
    fn top_of(view: View) -> Self {
        Self {
            view,
            query: String::new(),
            page: Point::default(),
            recent: Point::default(),
            results: ListOffset::default(),
            whole: [false; 2],
        }
    }

    fn searching(&self) -> bool {
        !self.query.trim().is_empty()
    }
}

/// The places Back leads through, the one left last at the end.
#[derive(Default)]
struct Trail(Vec<Place>);

impl Trail {
    /// How many places are remembered.
    const MOST: usize = 50;

    /// The user leaves `from` for the page `to`. Returns the place to show.
    fn leave(&mut self, from: Place, to: View) -> Place {
        // A tab is a new start.
        if Tab::ALL.iter().any(|tab| tab.view() == to) {
            self.0.clear();
            return Place::top_of(to);
        }
        // Going to where one just came from is a step back: an album's
        // artist, from the album that was opened on the artist's page. Not
        // from the results of a search, though: those are a place to come
        // back to, and Back must not pass them by.
        if !from.searching() && self.0.last().is_some_and(|last| last.view == to && !last.searching()) {
            return self.0.pop().unwrap_or_else(|| Place::top_of(to));
        }
        // The page that is open already, asked for again, is no step.
        if from.view != to || from.searching() {
            self.0.push(from);
            if self.0.len() > Self::MOST {
                self.0.remove(0);
            }
        }
        Place::top_of(to)
    }

    /// Leave out the pages that are `gone`, and what is then the same step
    /// twice: a page that comes twice in a row, or the one that is `open`.
    fn forget(&mut self, open: &View, gone: impl Fn(&View) -> bool) {
        self.0.retain(|place| !gone(&place.view));
        self.0.dedup_by(|next, before| (&next.view, &next.query) == (&before.view, &before.query));
        self.0.pop_if(|last| last.view == *open && !last.searching());
    }

    /// One step back from the page `from`: the place left last, or the page
    /// `from` belongs under when the way to it is not known.
    fn back(&mut self, from: &View) -> Option<Place> {
        self.0.pop().or_else(|| from.parent().map(Place::top_of))
    }

    /// Where `back` would lead, without going there.
    fn before(&self, from: &View) -> Option<Place> {
        self.0.last().cloned().or_else(|| from.parent().map(Place::top_of))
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

/// How high the reading and the English under the sung line are, as shares
/// of the text size.
const READING_ROW: f32 = 0.8;
const ENGLISH_ROW: f32 = 0.95;

/// The sizes the visualiser's lyrics are set in, which depend on their room.
#[derive(Clone, Copy, Debug, PartialEq)]
struct LyricFit {
    /// Text size of the lines, and the height of a row of it with furigana
    /// over it (the same as without, when these lyrics have none).
    size: f32,
    text: f32,
    /// Room between one line and the next.
    gap: f32,
    /// The most the sung line has under it: its reading and its English.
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

    /// Height of a line that takes `rows` rows, `ruby` telling whether it
    /// has furigana over it. One without them keeps none of their room, or
    /// it would stand further from its neighbours than they from each other.
    fn line(&self, rows: usize, ruby: bool) -> f32 {
        rows as f32 * if ruby { self.text } else { self.size * 1.24 } + self.gap
    }

    /// Height of `lines` lines of one row, with the sung one in the exact middle.
    fn height(&self, lines: usize) -> f32 {
        lines as f32 * (self.text + self.gap) + 2. * self.extra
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

/// How much longer its furigana make a line of text of `size`: by what each
/// reading sticks out past its kanji. Kana are as wide as they are high, as
/// kanji are.
fn ruby_spread(pieces: &[crate::romanize::Ruby], size: f32) -> f32 {
    let over = |piece: &crate::romanize::Ruby| {
        let reading = piece.reading.as_ref()?.chars().count() as f32 * ruby_size(size);
        Some((reading - piece.text.chars().count() as f32 * size).max(0.))
    };
    pieces.iter().filter_map(over).sum()
}

/// How the lyrics beside the drawing stand in a room `room` wide when their
/// longest line is `longest` wide: `(where they begin, how wide they are)`.
/// They are as wide as that line, so that it needs no second row while there
/// is room for it, and stand in the middle, so that a song of short lines
/// does not hug one side and one of long lines does not run off the other.
///
/// Their width is whole device pixels at `scale`, which is what GPUI draws a
/// box on whatever width it is given. Each line's rows are counted at this
/// width to make room for them: set between two pixels, the lines would be
/// drawn a little narrower than that, and one that only just fitted would
/// wrap into a row it had no room for, cut off by the line below.
fn lyric_block(longest: f32, room: f32, scale: f32) -> (f32, f32) {
    // A little to spare: measured a hair short, a line would wrap after all.
    let width = (longest * 1.03 + 4.).min(room);
    let width = (width * scale).floor() / scale;
    ((room - width) / 2., width)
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

/// A dictionary on its way to this computer, or one that did not make it.
struct DictionaryDownload {
    /// The bytes downloaded so far.
    got: Arc<AtomicU64>,
    /// Set to stop it.
    cancel: Arc<AtomicBool>,
    running: bool,
    /// Why it failed, once it has.
    failed: Option<String>,
}

/// What is chosen on the first-start card: the dictionaries to get, and the
/// one of them to read with. The one in use is always one that is ticked.
#[derive(Clone, Debug, PartialEq)]
struct DictionaryChoice {
    ticked: Vec<Dictionary>,
    in_use: Option<Dictionary>,
}

impl DictionaryChoice {
    /// As the card opens: IPADIC, which is what sympHH read with while it
    /// had a dictionary built in.
    fn start() -> Self {
        Self { ticked: vec![Dictionary::Ipadic], in_use: Some(Dictionary::Ipadic) }
    }

    /// Tick a dictionary, or untick it. The first one ticked is the one in
    /// use; unticking the one in use hands that to another ticked one.
    fn toggle(&mut self, dictionary: Dictionary) {
        if self.ticked.contains(&dictionary) {
            dictionary::forget(&mut self.in_use, &mut self.ticked, dictionary);
        } else {
            dictionary::want(&mut self.in_use, &mut self.ticked, dictionary);
        }
    }

    /// Choose the one to read with, which also ticks it.
    fn mark(&mut self, dictionary: Dictionary) {
        dictionary::want(&mut self.in_use, &mut self.ticked, dictionary);
        self.in_use = Some(dictionary);
    }

    /// What the button that goes on says.
    fn button(&self) -> &'static str {
        if self.ticked.is_empty() { "Continue" } else { "Get and continue" }
    }
}

/// Where a dictionary stands, as its row in Settings shows it.
#[derive(Debug, PartialEq)]
enum DictionaryRow {
    Missing,
    /// Being downloaded, so many percent done.
    Downloading(u8),
    /// Its download failed, for this reason.
    Failed(String),
    Installed,
    InUse,
}

fn dictionary_row(
    dictionary: Dictionary,
    in_use: Option<Dictionary>,
    installed: bool,
    download: Option<&DictionaryDownload>,
) -> DictionaryRow {
    match download {
        Some(download) if download.running => {
            let got = download.got.load(std::sync::atomic::Ordering::Relaxed);
            // The last percent is the unpacking.
            DictionaryRow::Downloading((got * 100 / dictionary.pin().bytes.max(1)).min(99) as u8)
        }
        _ if installed && in_use == Some(dictionary) => DictionaryRow::InUse,
        _ if installed => DictionaryRow::Installed,
        Some(DictionaryDownload { failed: Some(reason), .. }) => DictionaryRow::Failed(reason.clone()),
        _ => DictionaryRow::Missing,
    }
}

/// Counts the times something was asked for, so that an answer can tell
/// whether it is still the one wanted. A dictionary is opened off the UI
/// thread, and of two changes close together the earlier may finish last.
#[derive(Default)]
struct Asked(u64);

impl Asked {
    /// Asked once more: the number of this asking.
    fn again(&mut self) -> u64 {
        self.0 += 1;
        self.0
    }

    /// Whether nothing was asked since asking number `asked`.
    fn is_latest(&self, asked: u64) -> bool {
        asked == self.0
    }
}

/// The buttons a dictionary's row has for where it stands. One whose
/// download failed can be tried again or given up: it stays wanted, and so
/// is fetched at every start, until it is.
fn dictionary_actions(row: &DictionaryRow) -> Vec<&'static str> {
    match row {
        DictionaryRow::Missing => vec!["Get"],
        DictionaryRow::Downloading(_) => vec!["Cancel"],
        DictionaryRow::Failed(_) => vec!["Get", "Cancel"],
        DictionaryRow::Installed => vec!["Use", "Remove"],
        DictionaryRow::InUse => vec!["Remove"],
    }
}

/// Whether to start downloading a dictionary: not when it is here already,
/// and not when a download of it is under way, however often it is asked for.
fn should_fetch(downloads: &HashMap<Dictionary, DictionaryDownload>, dictionary: Dictionary, installed: bool) -> bool {
    !installed && !downloads.get(&dictionary).is_some_and(|download| download.running)
}

/// The romanised reading of each lyric line and, for Japanese, its furigana,
/// with the dictionary in use now.
fn readings_of(lines: &[LyricLine]) -> (Vec<Option<String>>, Vec<Option<Vec<crate::romanize::Ruby>>>) {
    let japanese = crate::romanize::looks_japanese(lines.iter().map(|l| l.text.as_str()));
    let readings = lines.iter().map(|l| crate::romanize::romanize(&l.text, japanese)).collect();
    let ruby = lines.iter().map(|l| if japanese { crate::romanize::furigana(&l.text) } else { None }).collect();
    (readings, ruby)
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
    /// How many bytes have arrived, and how many there are.
    Downloading { version: String, got: u64, size: u64 },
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

/// The picture behind a page's banner, in the colours of a cover or of an
/// artist's picture, and what it was made from.
struct PageBackdrop {
    picture: Option<Arc<RenderImage>>,
    key: Option<(PathBuf, Mood)>,
    /// Counts the pictures, so that each one fades in on its own.
    made: usize,
    since: std::time::Instant,
}

impl PageBackdrop {
    fn new() -> Self {
        Self { picture: None, key: None, made: 0, since: std::time::Instant::now() }
    }

    /// The picture, filling the place it is put in, its corners rounded by
    /// `top` and `bottom`. New, it fades in; on coming back to the page it is
    /// simply there. `None` while there is no picture.
    fn drawn(&self, id: &'static str, top: Pixels, bottom: Pixels) -> Option<AnyElement> {
        const FADE: Duration = Duration::from_millis(260);
        let shown = img(ImageSource::Render(self.picture.clone()?))
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .rounded_t(top)
            .rounded_b(bottom)
            .object_fit(ObjectFit::Cover);
        Some(if self.since.elapsed() < FADE {
            shown.with_animation((id, self.made), Animation::new(FADE), |picture, t| picture.opacity(t)).into_any_element()
        } else {
            shown.into_any_element()
        })
    }
}

/// What the servers have said about artists. Kept until other sources are
/// shown or the app closes, by the artist's name in the library, so an answer
/// that comes late is still its own artist's.
#[derive(Default)]
struct Biographies {
    /// `None`: the server has nothing to say about them.
    known: HashMap<String, Option<String>>,
    /// Asked about, and not answered yet, with the source that is asked.
    asking: HashMap<String, String>,
    /// Asked in vain. Tried again when a page is next opened.
    failed: HashSet<String>,
}

impl Biographies {
    /// Whether a server should be asked about this artist now.
    fn wanted(&self, name: &str) -> bool {
        !self.known.contains_key(name) && !self.asking.contains_key(name) && !self.failed.contains(name)
    }

    fn asked(&mut self, name: &str, source: &str) {
        self.asking.insert(name.to_string(), source.to_string());
    }

    fn answered(&mut self, name: &str, source: &str, answer: Result<Option<String>, String>) {
        // Another source is shown by now: this is not its answer.
        if self.asking.get(name).is_none_or(|asked| asked != source) {
            return;
        }
        self.asking.remove(name);
        match answer {
            Ok(biography) => {
                self.known.insert(name.to_string(), biography);
            }
            Err(_) => {
                self.failed.insert(name.to_string());
            }
        }
    }

    /// The artist's biography, if a server gave one.
    fn of(&self, name: &str) -> Option<&str> {
        self.known.get(name)?.as_deref()
    }

    /// A page was opened: what failed before may be asked again.
    fn visit(&mut self) {
        self.failed.clear();
    }
}

pub struct Shell {
    view: View,
    /// The way back from the page that is open.
    trail: Trail,
    sources: Vec<SourceConfig>,
    status: HashMap<String, Status>,
    /// Tracks per source id, as last synced, and the songs a server playlist
    /// has brought in since. Until a source was read they are those it had
    /// before: `shelves` knows which have been.
    synced: HashMap<String, Vec<Track>>,
    shelves: shelves::Shelves,
    /// Songs per source id that a server playlist has brought in from a
    /// library that is switched off: only playlists show them.
    aside: HashMap<String, Vec<Track>>,
    /// Source id whose options are open on the Sources page.
    source_options: Option<String>,
    /// The list of sources to pick the shown one from is open.
    picking_source: bool,
    /// How far from the left edge of the shell the title bar's pill that
    /// opens it was last painted.
    source_pill_left: Rc<Cell<Pixels>>,
    /// The libraries of each server that was asked, or why that failed.
    server_libraries: HashMap<String, Result<Vec<ServerLibrary>, String>>,
    /// Each source's artists and the pictures it has of them, per source id.
    artist_pictures: HashMap<String, Vec<SourceArtist>>,
    /// Where the covers being downloaded right now will be kept, so that none
    /// is downloaded twice at once.
    downloading: HashSet<PathBuf>,
    /// The first-start card's choice so far, while the card is up: until the
    /// question which dictionary to get has been answered.
    dictionary_choice: Option<DictionaryChoice>,
    /// The dictionaries being downloaded, and those whose download failed.
    dictionary_downloads: HashMap<Dictionary, DictionaryDownload>,
    /// Whether the window is being redrawn for a download's progress.
    watching_downloads: bool,
    /// How often the dictionary to read with has been changed.
    reader_asked: Asked,
    /// Dictionaries to delete once nothing reads with them any more.
    dictionary_removals: Vec<Dictionary>,
    /// The playlists kept by servers, per source id.
    server_playlists: HashMap<String, ServerPlaylists>,
    /// What is being asked for: a source id for its list of playlists, or a
    /// `playlist_request` for the songs of one.
    fetching: HashSet<String>,
    library: Library,
    /// What the search box finds.
    results: search::Results,
    form: ServerForm,
    /// Source id waiting for a second click on Remove.
    confirm_remove: Option<String>,
    /// One-line message shown above the page (errors, notes).
    notice: Option<String>,
    settings: Settings,
    /// Liked songs and playlists.
    collections: Collections,
    /// What was played on this computer, for Home.
    history: crate::history::History,
    /// Track indices in the order the Tracks page shows them.
    track_view: Vec<usize>,
    /// How often each was played, while that page is sorted by it.
    track_plays: HashMap<usize, u32>,
    tracks_scroll: UniformListScrollHandle,
    playlist_scroll: UniformListScrollHandle,
    /// Field for the name of a playlist, a new one or one that is renamed.
    new_playlist: Entity<InputState>,
    asking: Option<Asking>,
    /// The playlist deleted last, for Undo.
    deleted: Option<Deleted>,
    /// Tracks waiting for a playlist to be picked in the Add to playlist dialog.
    /// By key: the library may be rebuilt while it is open.
    adding: Option<Vec<TrackKey>>,
    /// Show only albums with tracks from this source id.
    source_filter: Option<String>,
    /// Album indices after the filter and sort, as the Albums page shows them.
    album_view: Vec<usize>,
    /// Artist indices in the order the Artists page shows them.
    artist_view: Vec<usize>,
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
    /// How much of their room the lyrics have; the drawing has the rest. A
    /// song without lyrics leaves it all to the drawing.
    visual_lyric_room: crate::visualizer::LyricRoom,
    /// Where the ring stands while it has that room too, as `visual_ring_at`:
    /// in the middle, when it would otherwise keep to its side for lyrics
    /// that are not there.
    visual_ring_alone: f32,
    /// Whether the lyrics last shown had furigana, and what their sung line
    /// had under it: their room is kept as high while the next song's are
    /// looked for.
    visual_lyrics_were: (bool, f32),
    /// When the visualiser was opened.
    visual_opened: std::time::Instant,
    /// The menu of visualiser styles is open.
    visual_styles: bool,
    /// The layout before it was reset, whether lyrics were on, and the
    /// drawing and the controls.
    visual_undo: Option<(VisualLayout, bool, Own)>,
    /// In the order of `visual::Amount::ALL`.
    visual_sliders: [Entity<SliderState>; visual::Amount::ALL.len()],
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
    /// The panel that Focus hides on the now-playing page, to bring it back.
    last_panel: PlayerPanel,
    /// What the servers have said about artists.
    biographies: Biographies,
    /// The open artist's biography is shown whole.
    about_open: bool,
    /// The picture behind the banner of the artist's page seen last.
    artist_banner: PageBackdrop,
    /// The same behind the album that Home features.
    home_banner: PageBackdrop,
    /// Home: the albums its banner goes through and which of them shows,
    /// and the albums and artists of its random rows, until dealt again.
    home_featured: Vec<usize>,
    home_at: usize,
    home_explore: Vec<usize>,
    home_artists: Vec<usize>,
    /// How far each of Home's rows of cards is scrolled sideways.
    home_rows: HashMap<crate::home::Section, ScrollHandle>,
    /// Which Settings tab is showing, by its place in `SETTINGS_TABS`.
    settings_tab: usize,
    /// What is searched for on the Settings page.
    settings_search: Entity<InputState>,
    /// How wide a card of the Albums grid is, so that `columns` of them fill a row.
    card: f32,
    /// How wide Home's column of sections is, from the window width.
    home_room: f32,
    /// Smoothed loudness per frequency band, and the latest waveform, for the visualiser.
    levels: Vec<f32>,
    /// The Wave style's layers, one after another, eased from frame to frame.
    wave: Vec<f32>,
    /// Each Wave layer's recent loudest point, which its height is scaled by.
    wave_peaks: [f32; WAVE_LAYERS.len()],
    analyzer: crate::visualizer::Analyzer,
    /// When the visualiser last advanced, to know how much time a frame covers.
    visual_frame: std::time::Instant,
    /// How far the circular visualisers turn when rotation is on, in radians.
    /// It moves on either way: the backdrop drifts by it too.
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
    /// How the lyrics on screen are moved to fit the song: the delay and
    /// speed the user set for them, at rest otherwise.
    lyric_timing: LyricsTiming,
    /// Whether the lyrics on screen go on after the song has ended: they
    /// were timed to a longer version of it, and want fitting.
    lyric_longer: bool,
    /// Whether the dialog that sets them is open, over the Lyrics panel.
    timing_open: bool,
    /// Whether the Audio info panel is open, over the now-playing page.
    audio_info_open: bool,
    /// The Playback settings before they were reset, while Undo is on offer.
    playback_undo: Option<(Playback, Own)>,
    lyric_delay_slider: Entity<SliderState>,
    lyric_speed_slider: Entity<SliderState>,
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
    /// The covers and artists' pictures in memory, of which only so many are kept.
    covers: Entity<Covers>,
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
    queue_scroll: UniformListScrollHandle,

    /// Away while another output is looked for, and not there before the first.
    player: Option<Player>,
    /// Set while there is no output to play on.
    gone: Option<output::Gone>,
    /// Whether the song that plays gets on.
    steps: output::Steps,
    /// The system's media controls (MPRIS and the like), when available.
    media: Option<Media>,
    /// Last whole second reported to the system, to report each only once.
    media_second: u32,
    queue: Vec<Entry>,
    /// Bumped whenever the queue's contents change, so it gets saved.
    queue_rev: u64,
    /// What the saved session last recorded; a change triggers a save.
    saved: (u64, usize, u32, bool, bool, u32),
    /// Where to pick the track up when Play is next pressed with nothing
    /// loaded: where it was at the last launch, or where the seek bar was
    /// put since.
    resume_at: Option<u32>,
    /// Set by Play to say the next start should honour `resume_at`.
    resuming: bool,
    /// Seek to do as soon as the starting track is loaded.
    pending_seek: Option<u32>,
    position: usize,
    /// Bumped for every track start, so a slow download can't start a stale track.
    generation: u64,
    playing: bool,
    /// How many pauses have faded out, to tell them apart.
    pauses: u32,
    loading: bool,
    elapsed: u32,
    shuffle: bool,
    /// The track plays as part of its album, as it was when it was put on.
    in_order: bool,
    /// The queue position that follows the current track on its own, if any.
    /// Chosen when a track starts, so preloading and shuffle agree.
    next_up: Option<usize>,
    /// How many tracks right behind the current one were asked for with Play next.
    asked: usize,
    /// Which of the queue were on, for Previous and for shuffle.
    heard: Heard,
    /// What was just taken out of the queue.
    undo: Option<arrange::Undo>,
    /// The song in the queue that the keys are at.
    queue_mark: Option<order::Id>,
    /// The next track's audio, downloaded ahead of time (remote tracks only),
    /// with the copy it was asked for as.
    preloaded: Option<(TrackKey, Option<Conversion>, Fetched)>,
    /// What each song from a server turned out to be when it was last
    /// fetched for playing: its format, its size, whether it is a converted
    /// copy. By track, as the next song is opened while the playing one ends.
    arrived: HashMap<TrackKey, sources::Arrived>,
    /// Songs whose converted copy was no use in this run. They are fetched
    /// as they are from then on, so the copy is not downloaded again.
    unconvertible: HashSet<TrackKey>,
    /// What holds the playing track's audio, when it is a server's.
    playing_song: Option<Song>,
    /// Whether that is still on its way while it plays.
    coming: bool,
    /// Where the track was asked for again, after it had broken off there.
    taken_up: Option<f32>,
    /// Since when a track that is to sound has been waited for.
    silent_since: Option<std::time::Instant>,
    /// Whether that has taken long enough to say so.
    waits: bool,
    song_cache_slider: Entity<SliderState>,
    /// The streaming bitrate: one place for each of `STREAMING_BITRATES`.
    streaming_slider: Entity<SliderState>,
    /// The track being fetched to follow the playing one, and as what copy.
    preloading: Option<(TrackKey, Option<Conversion>)>,
    /// The fetching of the track that is on, and of the one to follow, while
    /// they are waited for. Without these they are given up.
    waiting: Option<Waiting>,
    waiting_next: Option<Waiting>,
    /// When the track that is on was put on, and whether that was right after
    /// another one: somebody is pressing "next" again and again.
    put_on: Option<std::time::Instant>,
    hurried: bool,
    /// The next track is already lined up in the player for a gapless join.
    gapless_queued: bool,
    /// What holds the audio of that one, when it is a server's.
    lined_up: Option<Song>,
    /// Seconds of crossfade the next start should use (set for automatic transitions).
    blend_next: Option<f32>,
    /// The listening to the track that sounds, when it is a server's: what
    /// that server is told about it comes from here.
    listening: Option<Listening>,
    reporter: Reporter,
    /// Who else listens, and who is listened along with.
    company: along::Company,
    /// When the track that was put on is first heard, if the one before fades
    /// out until then. Its server is told of it then.
    sounds_at: Option<std::time::Instant>,
    /// The groups on one's Jellyfin servers, and the one one is in.
    circle: together::Circle,
    /// When a server was last told something about the track that sounds.
    told: std::time::Instant,
    /// Stop when the current track ends, once.
    stop_after: bool,
    /// Pause at this time, or at the end of the current track.
    sleep_at: Option<std::time::Instant>,
    sleep_after_track: bool,
    /// How far the music has faded for it.
    dusk: sleep::Dusk,
    /// Which sleep timer choice is selected (0 is off), for the Settings page.
    sleep_choice: usize,
    /// Sliders of the Playback settings.
    eq_sliders: Vec<Entity<SliderState>>,
    preamp_slider: Entity<SliderState>,
    equaliser: equaliser::Equaliser,
    /// Settings that only the desktop app has.
    own: Own,
    /// Which of our files could not be read, and are left alone.
    files: Files,
    /// The songs asked for with Play next, as they were last saved.
    saved_asked: Option<start::Asked>,
    /// The music is to start by itself, once the library is read.
    starts_itself: bool,
    /// The page to open with, while the library it is a part of is not there yet.
    to_open: Option<View>,
    follower: Follower,
    /// Tells another copy of the app that this one is running.
    running: Option<std::fs::File>,
    /// Tells when the sound goes to another output.
    outputs: std::sync::mpsc::Receiver<News>,
    /// How much later the lyrics of every song come.
    every_lyric_slider: Entity<SliderState>,
    levelling_preamp_slider: Entity<SliderState>,
    unlevelled_slider: Entity<SliderState>,
    cutoff_slider: Entity<SliderState>,
    /// The cutoff in percent while its slider is held: it is set on release.
    cutoff_dragged: Option<f32>,
    balance_slider: Entity<SliderState>,
    /// In the order of `Tone::ALL`.
    tone_sliders: [Entity<SliderState>; Tone::ALL.len()],
    crossfade_slider: Entity<SliderState>,
    fade_slider: Entity<SliderState>,
    speed_slider: Entity<SliderState>,
    key_slider: Entity<SliderState>,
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
        let search = cx.new(|cx| {
            InputState::new(window, cx).placeholder(switcher::search_hint(settings.several_sources)).clean_on_escape()
        });
        let settings_search =
            cx.new(|cx| InputState::new(window, cx).placeholder("Search settings").clean_on_escape());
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
        let preamp_slider = equaliser::Equaliser::preamp_slider(playback.effects.preamp, cx);
        let mut files = Files::default();
        let own = Own::load(&mut files);
        let every_lyric_slider = cx.new(|_| {
            SliderState::new().min(-own::DELAY_MOST).max(own::DELAY_MOST).step(0.1).default_value(own.lyrics_delay)
        });
        let visual_sliders = visual::Amount::ALL.map(|amount| amount.slider(&own, cx));
        let outputs = {
            let (tell, outputs) = std::sync::mpsc::channel();
            outputs::watch(move |news| {
                let _ = tell.send(news);
            });
            outputs
        };
        let level_slider = |db: f32, cx: &mut Context<Self>| {
            let most = Playback::LEVEL_MOST;
            cx.new(|_| SliderState::new().min(-most).max(most).step(0.5).default_value(db))
        };
        let levelling_preamp_slider = level_slider(playback.levelling_preamp, cx);
        let unlevelled_slider = level_slider(playback.unlevelled_gain, cx);
        let cutoff_slider = cx.new(|_| {
            SliderState::new()
                .min(Resampling::CUTOFF_LEAST * 100.)
                .max(Resampling::CUTOFF_MOST * 100.)
                .step(1.)
                .default_value(playback.effects.resampling.cutoff.map_or(CUTOFF_RESTING, |cutoff| cutoff * 100.))
        });
        let balance_slider =
            cx.new(|_| SliderState::new().min(-1.).max(1.).step(0.05).default_value(playback.effects.balance));
        let tone_sliders = Tone::ALL.map(|tone| tone.slider(&playback.effects, cx));
        let song_cache_slider = cx.new(|_| {
            SliderState::new().min(0.).max(1.).step(0.005).default_value(cache_slider_position(settings.song_cache_mb))
        });
        let streaming_slider = cx.new(|_| {
            let last = (STREAMING_BITRATES.len() - 1) as f32;
            SliderState::new().min(0.).max(last).step(1.).default_value(bitrate_place(settings.streaming_bitrate) as f32)
        });
        let crossfade_slider = cx.new(|_| SliderState::new().min(0.).max(12.).step(0.5).default_value(playback.crossfade));
        let fade_slider = fades::slider(&own, cx);
        let speed_slider = cx.new(|_| SliderState::new().min(0.5).max(2.).step(0.05).default_value(playback.speed));
        let key_slider = key::slider(&playback, cx);
        let most = LyricsTiming::DELAY_MOST;
        let lyric_delay_slider = cx.new(|_| SliderState::new().min(-most).max(most).step(0.1).default_value(0.));
        let lyric_speed_slider = cx.new(|_| {
            SliderState::new().min(LyricsTiming::SPEED_LEAST).max(LyricsTiming::SPEED_MOST).step(0.01).default_value(1.)
        });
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
            cx.subscribe(&settings_search, |this, _, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    // What is found now is shown from its first line.
                    this.page_scroll.set_offset(point(px(0.), px(0.)));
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

        let new_playlist = cx.new(|cx| InputState::new(window, cx).placeholder("Late night drive"));
        let collections = files.take(kept::PLAYLISTS, config::load_collections());
        let sources = files.take(kept::SOURCES, config::load_sources());
        let player = match Player::open() {
            Ok(player) => Some(player),
            Err(err) => {
                log::warn!("{err:#}");
                None
            }
        };

        let last_panel =
            if settings.player_panel == PlayerPanel::Lyrics { PlayerPanel::Lyrics } else { PlayerPanel::Queue };
        let mut this = Self {
            view: View::Home,
            trail: Trail::default(),
            sources,
            status: HashMap::new(),
            synced: HashMap::new(),
            shelves: Default::default(),
            aside: HashMap::new(),
            source_options: None,
            picking_source: false,
            source_pill_left: Rc::default(),
            server_libraries: HashMap::new(),
            artist_pictures: HashMap::new(),
            downloading: HashSet::new(),
            dictionary_choice: (!settings.dictionary_asked).then(DictionaryChoice::start),
            dictionary_downloads: HashMap::new(),
            watching_downloads: false,
            reader_asked: Asked::default(),
            dictionary_removals: Vec::new(),
            server_playlists: HashMap::new(),
            fetching: HashSet::new(),
            library: Library::default(),
            results: search::Results::new(cx),
            form,
            confirm_remove: None,
            notice: None,
            settings,
            collections,
            history: config::load_history(),
            track_view: Vec::new(),
            track_plays: HashMap::new(),
            tracks_scroll: UniformListScrollHandle::new(),
            playlist_scroll: UniformListScrollHandle::new(),
            new_playlist,
            asking: None,
            deleted: None,
            adding: None,
            source_filter: None,
            album_view: Vec::new(),
            artist_view: Vec::new(),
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
            visual_lyric_room: Default::default(),
            visual_ring_alone: 0.,
            visual_lyrics_were: (false, 0.),
            visual_opened: std::time::Instant::now(),
            visual_styles: false,
            visual_undo: None,
            visual_sliders,
            halo_trail: crate::visualizer::Trail::new(1. / 60., drawing::HALO_LAYERS * drawing::HALO_LAG),
            ridge_trail: crate::visualizer::Trail::new(drawing::RIDGE_EVERY, drawing::RIDGES),
            peaks: Default::default(),
            beats: Default::default(),
            backdrop: None,
            backdrop_before: None,
            backdrop_since: std::time::Instant::now(),
            backdrop_key: None,
            last_panel,
            biographies: Biographies::default(),
            about_open: false,
            artist_banner: PageBackdrop::new(),
            home_banner: PageBackdrop::new(),
            home_featured: Vec::new(),
            home_at: 0,
            home_explore: Vec::new(),
            home_artists: Vec::new(),
            home_rows: crate::home::Section::ALL.iter().map(|section| (*section, ScrollHandle::new())).collect(),
            settings_tab: 0,
            settings_search,
            card: 184.,
            home_room: crate::home::room(960.),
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
            lyric_timing: LyricsTiming::default(),
            lyric_longer: false,
            timing_open: false,
            audio_info_open: false,
            playback_undo: None,
            lyric_delay_slider,
            lyric_speed_slider,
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
            covers: cx.new(|_| Covers::new()),
            page_seek_bounds: Rc::new(Cell::new(Bounds::default())),
            bar_seek_bounds: Rc::new(Cell::new(Bounds::default())),
            scrub: None,
            page_scroll: ScrollHandle::new(),
            recent_scroll: ScrollHandle::new(),
            albums_scroll: UniformListScrollHandle::new(),
            artists_scroll: UniformListScrollHandle::new(),
            queue_scroll: UniformListScrollHandle::new(),
            saved_asked: None,
            starts_itself: false,
            to_open: None,
            follower: Follower::default(),
            running: None,
            gone: player.is_none().then(output::Gone::at_start),
            steps: Default::default(),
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
            pauses: 0,
            loading: false,
            elapsed: 0,
            shuffle: false,
            in_order: false,
            next_up: None,
            asked: 0,
            heard: Heard::default(),
            undo: None,
            queue_mark: None,
            preloaded: None,
            arrived: HashMap::new(),
            unconvertible: HashSet::new(),
            playing_song: None,
            coming: false,
            taken_up: None,
            silent_since: None,
            waits: false,
            song_cache_slider,
            streaming_slider,
            preloading: None,
            waiting: None,
            waiting_next: None,
            put_on: None,
            hurried: false,
            gapless_queued: false,
            lined_up: None,
            blend_next: None,
            listening: None,
            reporter: Reporter::start(),
            company: along::Company::default(),
            sounds_at: None,
            circle: Default::default(),
            told: std::time::Instant::now(),
            stop_after: false,
            sleep_at: None,
            sleep_after_track: false,
            dusk: Default::default(),
            sleep_choice: 0,
            eq_sliders,
            preamp_slider,
            equaliser: equaliser::Equaliser::new(window, cx),
            own,
            files,
            outputs,
            every_lyric_slider,
            levelling_preamp_slider,
            unlevelled_slider,
            cutoff_slider,
            cutoff_dragged: None,
            balance_slider,
            tone_sliders,
            crossfade_slider,
            fade_slider,
            speed_slider,
            key_slider,
            rng: std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos() as u64)
                .unwrap_or(1)
                | 1,
            search,
            volume,
            _subscriptions,
        };
        this.equip_player(cx);
        this.watch_playback_sliders(cx);
        this.watch_tone(cx);
        this.watch_fades(cx);
        this.watch_key(cx);
        this.watch_search(window, cx);
        this.watch_playlist_name(window, cx);
        this.watch_visual(cx);
        this.watch_equaliser(window, cx);
        this.restore_session(window, cx);
        // By now all of them have been asked for.
        if this.files.unread(config::unread_files()) {
            this.save_settings();
        }
        this.notice = this.files.said();
        this.plan_start();
        let sources: Vec<SourceConfig> = this.shown_sources().cloned().collect();
        this.open_first_page(window, cx);
        this.take_from_shelves(sources.clone(), window, cx);
        for source in sources {
            this.sync(source, cx);
        }
        // Read Japanese with the dictionary in use, and fetch what is wanted
        // and not here: a download that failed or was cut off last time, or
        // other files than the last version read.
        this.read_with_dictionary(cx);
        if let Ok(root) = dictionary::root() {
            dictionary::clear_leftovers(&root);
            // Fetched only: which one is in use, or that none is, stays as chosen.
            for wanted in dictionary::missing(&root, &this.settings.dictionaries_wanted) {
                this.fetch_dictionary(wanted, cx);
            }
        }

        // The window is closing: whoever listens along is not to be left with
        // a song that nobody plays.
        cx.on_release(|this, _| {
            this.circle.close();
            this.track_over();
            this.remember_at_end();
            this.reporter.finish(LAST_WORD);
        })
        .detach();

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
                    while let Ok(news) = this.outputs.try_recv() {
                        match news {
                            News::Heard(heard) => this.output_heard(heard, window, cx),
                            News::HungUp => this.sound_system_went(cx),
                        }
                    }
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
        if matches!(self.update, UpdateState::Checking | UpdateState::Downloading { .. }) {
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
                (false, true) => UpdateState::Downloading { version: version.clone(), got: 0, size: offer.size },
                (false, false) => UpdateState::Available(version.clone()),
            };
            let downloading = matches!(state, UpdateState::Downloading { .. });
            this.update(cx, |this, cx| {
                this.update = state;
                cx.notify();
            })
            .ok();
            if !downloading {
                return;
            }
            let arrived = Arc::new(AtomicU64::new(0));
            let counting = arrived.clone();
            let fetching = cx.background_executor().spawn(async move { crate::update::download(&offer, &counting) });
            // Shows how far it is for as long as it lasts.
            let watching = this.clone();
            let telling = cx.spawn(async move |cx| {
                loop {
                    cx.background_executor().timer(Duration::from_millis(250)).await;
                    let now = arrived.load(Ordering::Relaxed);
                    let told = watching.update(cx, |this, cx| {
                        if let UpdateState::Downloading { got, .. } = &mut this.update
                            && *got != now
                        {
                            *got = now;
                            cx.notify();
                        }
                    });
                    if told.is_err() {
                        break;
                    }
                }
            });
            let fetched = fetching.await;
            drop(telling);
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
            Some(exe) => {
                // This copy ends here, and the song with it.
                self.circle.close();
                self.track_over();
                self.reporter.finish(LAST_WORD);
                crate::update::relaunch(&exe)
            }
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

    /// The sources whose songs are shown: the one picked, or those switched on.
    fn shown_sources(&self) -> impl Iterator<Item = &SourceConfig> {
        self.sources.iter().filter(|s| self.shows(&s.id))
    }

    /// Whether a source that is shown leaves out some of its server's libraries.
    fn hides_libraries(&self) -> bool {
        self.shown_sources().any(|s| !s.hidden_libraries.is_empty())
    }

    /// Whether a source's songs are in the library and everywhere one looks.
    fn shows(&self, id: &str) -> bool {
        self.settings.shows(&self.sources, id)
    }

    /// Whether a source's songs may be in the queue, which they also may while
    /// another source is the one that is shown.
    fn may_play(&self, id: &str) -> bool {
        self.settings.may_play(&self.sources, id)
    }

    /// Switch a source on or off, where several are shown together.
    fn enable_source(&mut self, id: &str, on: bool, window: &mut Window, cx: &mut Context<Self>) {
        if !self.save_enabled(id, on, cx) {
            return;
        }
        if !on {
            self.server_playlists.remove(id);
        }
        self.drop_hidden_songs(window, cx);
        self.rebuild(cx);
        if let Some(source) = self.source(id).filter(|_| on).cloned() {
            self.bring_in(source, window, cx);
        }
    }

    /// Keep whether a source is switched on. False if that could not be saved.
    fn save_enabled(&mut self, id: &str, on: bool, cx: &mut Context<Self>) -> bool {
        let Some(index) = self.sources.iter().position(|s| s.id == id) else { return false };
        let was = std::mem::replace(&mut self.sources[index].enabled, on);
        let saved = config::save_sources(&self.sources);
        if let Err(err) = &saved {
            self.sources[index].enabled = was;
            self.notice = Some(format!("Could not save the source: {err:#}"));
            cx.notify();
        }
        saved.is_ok()
    }

    /// Read a source that is shown from now on. One that was read since the
    /// start only lacks what is fetched while it is shown.
    fn bring_in(&mut self, source: SourceConfig, window: &mut Window, cx: &mut Context<Self>) {
        if self.shelves.is_read(&source.id) {
            self.fetch_playlists(source.clone(), cx);
            self.fetch_covers(source, cx);
            return;
        }
        self.take_from_shelves(vec![source.clone()], window, cx);
        if !self.is_syncing(&source.id) {
            self.sync(source, cx);
        }
    }

    /// Take songs out of the queue whose source was switched off or removed.
    /// If one of them is current, the next one left takes over.
    fn drop_hidden_songs(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // The songs of whoever is listened along with are its songs too.
        if self.company.leads() && self.current().is_some_and(|track| !self.may_play(&track.source_id)) {
            self.leave_along(window, cx);
            return;
        }
        // Nor is there a group without its server. One's own queue is seen to
        // when it is back.
        if self.shares() {
            if self.current().is_some_and(|track| !self.may_play(&track.source_id)) {
                self.leave_group(window, cx);
            }
            return;
        }
        // The one lined up to follow goes too, if the player still gives it back.
        let hidden = |n: usize| self.queue.get(n).is_some_and(|t| !self.may_play(&t.source_id));
        if self.gapless_queued && self.next_up.is_some_and(hidden) && !hidden(self.position) {
            self.unline(cx);
        }
        let mut queue = std::mem::take(&mut self.queue);
        let lined_up = self.next_up.filter(|_| self.gapless_queued);
        let thinned = thin_out(&mut queue, self.position, self.asked, lined_up, |t| !self.may_play(&t.source_id));
        self.queue = queue;
        let Some(thinned) = thinned else { return };
        self.queue_rev += 1;
        self.position = thinned.position;
        self.next_up = thinned.lined_up;
        self.asked = thinned.asked;
        if !thinned.playing_went {
            self.plan_next(cx);
            cx.notify();
            return;
        }
        let follows = self.position < self.queue.len();
        let go_on = (self.is_going() || self.loading)
            && !self.queue.is_empty()
            && (follows || self.settings.playback.repeat == Repeat::All);
        if !follows {
            self.position = 0;
        }
        self.stop();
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
                // The source may have been removed while it was syncing. When
                // other libraries were chosen, another sync is on its way.
                if this.source(&source.id).is_none_or(|now| now.hidden_libraries != source.hidden_libraries) {
                    return;
                }
                let now = (shelves::now(), std::time::Instant::now());
                let status = this.shelves.answered(&source.id, result, &mut this.synced, now);
                let read = matches!(status, Status::Ready);
                this.status.insert(source.id.clone(), status);
                if read {
                    if source.hidden_libraries.is_empty() {
                        this.aside.remove(&source.id);
                    }
                    this.keep_shelf(&source.id, cx);
                    this.rebuild(cx);
                    this.fetch_playlists(source.clone(), cx);
                    // Songs only the open playlist had brought in went with
                    // the old tracks: fetch it again to get them back.
                    if let View::ServerPlaylist { source: from, id } = this.view.clone()
                        && from == source.id
                    {
                        this.fetch_playlist(&from, &id, cx);
                    }
                    this.fetch_covers(source.clone(), cx);
                    this.fetch_artists(source, cx);
                } else {
                    // The songs from before may have ended the lookup for
                    // the other sources, and nothing else begins it again.
                    this.fetch_online_covers(cx);
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Whether a source can be asked for playlists: a Subsonic server that is
    /// shown.
    fn has_playlists(&self, id: &str) -> bool {
        self.shows(id) && self.source(id).is_some_and(|s| matches!(s.kind, SourceKind::Subsonic { .. }))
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
                // Meanwhile the source may have been removed, or others shown.
                if !this.shows(&source.id) {
                    return;
                }
                this.playlists_told(&source.id, |playlists| playlists.list_answered(result), cx);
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
                // Meanwhile the source may have been removed, or others shown.
                if !this.shows(&source.id) {
                    return;
                }
                match result {
                    Ok(Some((info, tracks))) => {
                        this.playlists_told(&source.id, |playlists| playlists.store(info, id, &tracks), cx);
                        if !this.shelves.is_read(&source.id) {
                            // The first sync failed, but the server answers now.
                            // Only then: a sync asks for the open playlist again,
                            // so one after every answer would never end.
                            if !this.is_syncing(&source.id) {
                                this.sync(source, cx);
                            }
                            return;
                        }
                        // Rows work by library position, so songs the library
                        // has not seen join it. Before the first sync they
                        // waited.
                        let new = unknown_tracks(&this.library.by_key, &tracks);
                        if new.is_empty() {
                            return;
                        }
                        // With a library switched off, a song the last sync
                        // did not bring is taken to be from there. If it is
                        // only new, the next sync puts it in its place.
                        let hides_some = this.source(&source.id).is_some_and(|s| !s.hidden_libraries.is_empty());
                        if let Some(synced) = this.synced.get_mut(&source.id) {
                            if hides_some {
                                this.aside.entry(source.id.clone()).or_default().extend(new);
                            } else {
                                synced.extend(new);
                                this.keep_shelf(&source.id, cx);
                            }
                            this.rebuild(cx);
                            this.fetch_covers(source, cx);
                        }
                    }
                    Ok(None) => {
                        this.playlists_told(&source.id, |playlists| playlists.forget(&id), cx);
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

    /// Ask a source for its artists and the pictures it has of them. This is
    /// apart from reading its tracks, so that the library never waits for it.
    fn fetch_artists(&mut self, source: SourceConfig, cx: &mut Context<Self>) {
        let task = cx.background_executor().spawn({
            let source = source.clone();
            async move { sources::artists(&source) }
        });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            this.update(cx, |this, cx| {
                // The source may have been removed meanwhile. Of one that is just
                // not shown they are kept, as they are asked for only once.
                if this.source(&source.id).is_none() {
                    return;
                }
                match result {
                    Ok(artists) => {
                        this.shelves.artists.insert(source.id.clone());
                        if this.artist_pictures.get(&source.id) != Some(&artists) {
                            this.artist_pictures.insert(source.id.clone(), artists);
                            this.keep_shelf(&source.id, cx);
                        }
                        this.show_artist_pictures(cx);
                        // Their page may be open already, still without its biography.
                        if let View::Artist(name) = this.view.clone() {
                            this.ask_biography(&name, cx);
                        }
                        cx.notify();
                        this.fetch_covers(source, cx);
                        this.tidy_covers(cx);
                    }
                    // The pictures known from before, if any, stay.
                    Err(err) => log::warn!("artists of {}: {err:#}", source.id),
                }
            })
            .ok();
        })
        .detach();
    }

    /// Give the library's artists the pictures the shown sources have of them.
    fn show_artist_pictures(&mut self, cx: &mut Context<Self>) {
        let listed: Vec<SourceArtist> =
            self.shown_sources().filter_map(|s| self.artist_pictures.get(&s.id)).flatten().cloned().collect();
        self.library.set_artist_pictures(&listed);
        self.make_collages(cx);
    }

    /// Make the collages that credits of several artists still lack, out of
    /// the pictures of theirs that are on disk by now.
    fn make_collages(&mut self, cx: &mut Context<Self>) {
        let mut wanted = self.library.wanted_collages();
        wanted.retain(|(collage, _)| self.downloading.insert(collage.clone()));
        if wanted.is_empty() {
            return;
        }
        cx.spawn(async move |this, cx| {
            let making = cx.background_executor().spawn({
                let wanted = wanted.clone();
                async move {
                    for (collage, pictures) in &wanted {
                        if let Err(err) = sources::collage::build(pictures, collage) {
                            log::warn!("collage not made: {err:#}");
                        }
                    }
                }
            });
            making.await;
            this.update(cx, |this, cx| {
                for (collage, _) in &wanted {
                    this.downloading.remove(collage);
                }
                if this.library.refresh_covers() {
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    /// Download the covers and artists' pictures a remote source has that are
    /// not cached yet, in batches, refreshing the library after each batch.
    /// What an earlier call is still downloading is left to it.
    fn fetch_covers(&mut self, source: SourceConfig, cx: &mut Context<Self>) {
        if !self.shows(&source.id) {
            return;
        }
        let mut missing: Vec<(String, PathBuf)> = self
            .synced
            .get(&source.id)
            .into_iter()
            .chain(self.aside.get(&source.id))
            .flatten()
            .filter_map(|t| Some((t.cover_id.clone()?, t.cover.clone()?)))
            .collect();
        missing.sort();
        missing.dedup();
        // Covers first: there are more places they show.
        let listed = self.artist_pictures.get(&source.id).map(Vec::as_slice).unwrap_or_default();
        missing.extend(wanted_pictures(&self.library, listed));
        missing.retain(|(_, path)| sources::wants_cover(path) && self.downloading.insert(path.clone()));
        // From here on it is known which are still to come.
        if self.adopt_queue_covers() {
            self.show_queue_covers(cx);
        }
        if missing.is_empty() {
            return;
        }
        cx.spawn(async move |this, cx| {
            let mut given_up = false;
            for batch in missing.chunks(16) {
                let task = cx.background_executor().spawn({
                    let (source, batch) = (source.clone(), batch.to_vec());
                    async move { sources::fetch_covers(&source, &batch) }
                });
                if let Err(err) = task.await {
                    log::warn!("covers for {}: {err:#}", source.id);
                    given_up = true;
                    break;
                }
                // Only fill in the new covers: no re-sort, no scroll jump.
                let alive = this.update(cx, |this, cx| {
                    let shown = this.shows(&source.id);
                    if shown && this.library.refresh_covers() {
                        cx.notify();
                    }
                    // The library may have had them already, from when the
                    // artists' pictures were put in or it was made anew. So
                    // the queue is looked at either way.
                    if this.adopt_queue_covers() {
                        this.show_queue_covers(cx);
                    }
                    if shown {
                        this.make_collages(cx);
                    }
                    // Of one left behind, those of the queue are still wanted.
                    shown || this.queue_awaits_covers(&source.id)
                });
                if !matches!(alive, Ok(true)) {
                    break;
                }
            }
            // Done or given up: either way these can be asked for again, and
            // the queue is kept with the covers it has now. Those that did not
            // come, though all were asked for, are not waited for any more.
            this.update(cx, |this, cx| {
                for (_, path) in &missing {
                    this.downloading.remove(path);
                }
                if !given_up && this.adopt_queue_covers() {
                    this.show_queue_covers(cx);
                }
                this.queue_rev += 1;
            })
            .ok();
        })
        .detach();
    }

    /// Clear out of the cover cache what nothing shows any more. A server that
    /// gives a cover a new id when it reads its files again leaves the old
    /// file behind each time.
    fn tidy_covers(&self, cx: &mut Context<Self>) {
        if !all_read(&self.settings, &self.sources, &self.status, &self.shelves.artists) {
            return;
        }
        let mut keep = covers_in_use(&self.synced, &self.library, self.own_queue().iter().map(|entry| &entry.track));
        keep.extend(self.current().and_then(|track| track.cover.clone()));
        keep.extend(self.aside.values().flatten().filter_map(|track| track.cover.clone()));
        cx.background_executor()
            .spawn(async move {
                let removed = sources::prune_covers(&keep);
                if removed > 0 {
                    log::info!("cleared {removed} unused files out of the cover cache");
                }
            })
            .detach();
    }

    /// Songs of a source that is not shown, as `known_songs` gives them: the
    /// library has none of it. Nothing for one that is shown.
    fn songs_out_of_sight(&self, source: &str, wanted: &HashSet<&Locator>) -> HashMap<Locator, Track> {
        if wanted.is_empty() || self.shows(source) {
            return HashMap::new();
        }
        known_songs(self.synced.get(source).into_iter().chain(self.aside.get(source)).flatten(), wanted)
    }

    /// Whether the queue, which goes on while another source is shown, has
    /// songs of this one whose covers may still come.
    fn queue_awaits_covers(&self, source: &str) -> bool {
        self.queue.iter().any(|t| t.source_id == source && t.cover.is_none() && t.cover_id.is_some())
    }

    /// Have queued tracks shown with the cover the library has for them, also
    /// those put aside while somebody else's are on. One that is replaced stays
    /// until the new one is here; `asked_soon`: no cover was asked for yet.
    /// Whether any changed.
    fn renew_queue_covers(&mut self, asked_soon: bool) -> bool {
        let aside = self.company.kept_mut().into_iter().chain(self.circle.kept_mut()).flat_map(|kept| &mut kept.queue);
        let coming = |cover: &PathBuf| asked_soon || self.downloading.contains(cover);
        self.library.renew_covers(self.queue.iter_mut().chain(aside).map(|entry| &mut entry.track), coming)
    }

    /// The queue has other covers: show that, also outside the window.
    fn show_queue_covers(&mut self, cx: &mut Context<Self>) {
        self.publish_media();
        self.update_scheme(cx);
        cx.notify();
    }

    /// Give queued tracks the covers that arrived after they were queued.
    /// Whether any changed.
    fn adopt_queue_covers(&mut self) -> bool {
        let mut changed = false;
        let mut give = |track: &mut Track, cover: Option<PathBuf>| {
            changed |= cover.is_some();
            track.cover = cover;
        };
        for source in self.sources.iter().map(|s| s.id.clone()).collect::<Vec<_>>() {
            let lacks = |t: &Track| t.cover.is_none() && t.source_id == source;
            let wanted = self.queue.iter().filter(|t| lacks(t)).map(|t| &t.locator).collect();
            let known = self.songs_out_of_sight(&source, &wanted);
            for track in self.queue.iter_mut().filter(|t| lacks(t)) {
                let cover = known.get(&track.locator).and_then(|known| known.cover.clone());
                give(track, cover);
            }
        }
        // One the library does not have can be of an album it has.
        let by_key = &self.library.by_key;
        for track in self.queue.iter_mut().filter(|t| t.cover.is_none() && !by_key.contains_key(&t.key())) {
            let album = self.library.albums.iter().find(|a| a.title == track.album && a.artist == track.album_artist);
            give(track, album.and_then(|a| a.cover.clone()));
        }
        self.renew_queue_covers(false) || changed
    }

    /// Rebuild the library from what each source that is shown last synced, and
    /// the songs a server playlist has brought in since.
    fn rebuild(&mut self, cx: &mut Context<Self>) {
        let of_shown = |kept: &HashMap<String, Vec<Track>>| -> Vec<Track> {
            self.shown_sources().filter_map(|s| kept.get(&s.id)).flatten().cloned().collect()
        };
        // What Home picked at random is noted by name: its places in the
        // library are about to change.
        let named = |album: &crate::library::Album| (album.artist.clone(), album.title.clone());
        let albums_of = |picks: &[usize]| -> Vec<(String, String)> {
            picks.iter().filter_map(|&album| self.library.albums.get(album)).map(named).collect()
        };
        let (featured, explore) = (albums_of(&self.home_featured), albums_of(&self.home_explore));
        let artists: Vec<String> =
            self.home_artists.iter().filter_map(|&artist| self.library.artists.get(artist)).map(|a| a.name.clone()).collect();
        self.library = Library::build_with(of_shown(&self.synced), of_shown(&self.aside));
        if self.renew_queue_covers(true) {
            self.queue_rev += 1;
            self.show_queue_covers(cx);
        }
        // Found again, it stays as it was, so that Home does not change under
        // the user with every sync. Others are picked only for a row that
        // has lost one of its own, or had none yet.
        let albums_now = || self.library.albums[..self.library.shown_albums].iter().map(named);
        let found = (
            crate::home::found_again(&featured, albums_now()),
            crate::home::found_again(&explore, albums_now()),
            crate::home::found_again(&artists, self.library.artists.iter().map(|artist| artist.name.clone())),
        );
        match found.0 {
            Some(featured) => self.home_featured = featured,
            None => self.deal(crate::home::Section::Featured),
        }
        match found.1 {
            Some(explore) => self.home_explore = explore,
            None => self.deal(crate::home::Section::Explore),
        }
        match found.2 {
            Some(artists) => self.home_artists = artists,
            None => self.deal(crate::home::Section::Artists),
        }
        self.show_artist_pictures(cx);
        if self.source_filter.as_ref().is_some_and(|id| !self.shows(id)) {
            self.source_filter = None;
        }
        self.refresh_album_view();
        self.refresh_track_view();
        self.refresh_artist_view();
        self.fetch_online_covers(cx);
        self.refresh_results(cx);
        cx.notify();
    }

    /// Apply the source filter and sort to the album list.
    fn refresh_album_view(&mut self) {
        let lib = &self.library;
        let mut view = self.own.album_sort.places(self.own.album_sort_back, lib);
        if let Some(source) = &self.source_filter {
            view.retain(|&i| lib.albums[i].tracks.iter().any(|&t| &lib.tracks[t].source_id == source));
        }
        self.album_view = view;
    }

    /// Order the Tracks page by the chosen sort.
    fn refresh_track_view(&mut self) {
        self.track_plays = match self.own.track_sort {
            TrackSort::Plays => sorting::plays(&self.library, &self.history),
            _ => HashMap::new(),
        };
        self.track_view = self.own.track_sort.places(self.own.track_sort_back, &self.library, &self.track_plays);
    }

    /// Order the Artists page by the chosen sort.
    fn refresh_artist_view(&mut self) {
        self.artist_view = self.own.artist_sort.places(self.own.artist_sort_back, &self.library);
    }

    fn save_collections(&mut self) {
        if self.files.leaves(kept::PLAYLISTS) {
            return;
        }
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

    /// How many of these songs count, as `counted` says.
    fn counted(&self, songs: &[TrackKey]) -> usize {
        counted(&self.settings, &self.sources, songs)
    }

    /// The user's own playlists that are listed: while one source is shown at a
    /// time, not those with songs of other sources only.
    fn own_playlists(&self) -> impl Iterator<Item = &Playlist> {
        self.collections.playlists.iter().filter(|list| self.settings.shows_list(&self.sources, &list.tracks))
    }

    /// Library indices of a server playlist's songs, in the server's order.
    /// `None` until they have been fetched.
    fn server_playlist_tracks(&self, source: &str, id: &str) -> Option<Vec<usize>> {
        let songs = self.server_playlists.get(source)?.songs.get(id)?;
        Some(held_tracks(&self.library, songs))
    }

    fn keys_of(&self, tracks: Vec<usize>) -> Vec<TrackKey> {
        tracks.into_iter().map(|i| self.library.tracks[i].key()).collect()
    }

    fn save_settings(&mut self) {
        if self.files.leaves(kept::SETTINGS) {
            return;
        }
        if let Err(err) = config::save_settings(&self.settings) {
            self.notice = Some(format!("Could not save settings: {err:#}"));
        }
    }

    /// The Streaming bitrate row's control: the number, and a slider that
    /// stops at the eight bitrates and nowhere else, each marked by a dot.
    /// Under Original there is nothing for it to set: it is dimmed and still.
    fn streaming_bitrate_control(&self, p: Palette) -> Div {
        let original = self.settings.streaming_format == StreamingFormat::Original;
        let at = bitrate_place(self.settings.streaming_bitrate);
        let last = (STREAMING_BITRATES.len() - 1) as f32;
        // The thumb is 16 across and stands with its middle on its place, so
        // the places are set in by half of it at both ends.
        let dots = (0..STREAMING_BITRATES.len()).filter(move |place| *place != at).map(move |place| {
            div()
                .absolute()
                .top(px(10.))
                .left(relative(place as f32 / last))
                .ml(px(-2.))
                .size(px(4.))
                .rounded_full()
                // On the filled part of the track, and on the rest of it.
                .bg(if place < at { p.surface } else { p.outline })
        });
        h_flex()
            .gap_3()
            .items_center()
            .when(original, |d| d.opacity(0.5))
            .child(
                div()
                    .w(px(120.))
                    .flex()
                    .justify_end()
                    .text_sm()
                    .child(format!("{} kbps", self.settings.streaming_bitrate)),
            )
            .child(
                div().w(px(266.)).px(px(8.)).child(
                    div()
                        .relative()
                        .w_full()
                        .h(px(24.))
                        .child(
                            Slider::new(&self.streaming_slider)
                                .disabled(original)
                                .accessibility_label("Streaming bitrate"),
                        )
                        .children(dots),
                ),
            )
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
                    if found {
                        this.library.refresh_covers();
                        cx.notify();
                        if this.adopt_queue_covers() {
                            this.show_queue_covers(cx);
                        }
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
            Some(player) if !self.loading && self.gone.is_none() && !player.finished() => player.position().as_secs_f32(),
            _ => self.elapsed as f32,
        }
    }

    /// Move the lyrics on screen to `timing`, and keep it for them: for this
    /// track, and for its own lyrics or the online ones, whichever these are.
    /// `save` also writes it to disk; a slider being dragged saves once let go.
    fn time_lyrics(&mut self, timing: LyricsTiming, save: bool, cx: &mut Context<Self>) {
        let (Some(key), Some((origin, _))) = (self.current().map(Track::key), self.lyric_origin) else { return };
        let timing = timing.tidied();
        let moved = timing != self.lyric_timing;
        self.lyric_timing = timing;
        self.collections.set_lyric_timing(key, origin == sources::LyricsOrigin::Online, timing);
        if save {
            self.save_collections();
        }
        if moved {
            // Another line may be the sung one now: find it again.
            self.lyric_line = None;
            cx.notify();
        }
    }

    /// Have the lyrics of every song come so many seconds later.
    fn delay_all_lyrics(&mut self, delay: f32, save: bool, cx: &mut Context<Self>) {
        self.own.lyrics_delay = delay;
        if save {
            self.save_own();
        }
        self.lyric_line = None;
        cx.notify();
    }

    /// A press on one of the dialog's buttons: so much later, so much faster.
    fn nudge_lyrics(&mut self, delay: f32, speed: f32, window: &mut Window, cx: &mut Context<Self>) {
        let now = self.lyric_timing;
        self.time_lyrics(LyricsTiming { delay: now.delay + delay, speed: now.speed + speed }, true, cx);
        self.show_lyric_timing(window, cx);
    }

    /// Put the dialog's sliders where the timing is.
    fn show_lyric_timing(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let timing = self.lyric_timing;
        self.lyric_delay_slider.update(cx, |slider, cx| slider.set_value(timing.delay, window, cx));
        self.lyric_speed_slider.update(cx, |slider, cx| slider.set_value(timing.speed, window, cx));
    }

    /// The button in the Lyrics panel's header: open the dialog, or close it.
    fn toggle_lyric_timing(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.timing_open {
            self.close_lyric_timing(cx);
        } else {
            self.audio_info_open = false;
            self.timing_open = true;
            self.show_lyric_timing(window, cx);
        }
        cx.notify();
    }

    /// Close the dialog, whatever closes it. A slider still held is let go,
    /// or its next press would be taken for the end of this drag; and what
    /// was set is written, since a slider only saves when it is let go.
    fn close_lyric_timing(&mut self, cx: &mut Context<Self>) {
        if !std::mem::take(&mut self.timing_open) {
            return;
        }
        for slider in [&self.lyric_delay_slider, &self.lyric_speed_slider] {
            slider.update(cx, |slider, cx| slider.handle_release(cx));
        }
        self.save_collections();
    }

    /// Whether the lyrics on screen are timed, and so can be moved.
    fn lyrics_timed(&self) -> bool {
        matches!(&self.lyrics, Lyrics::Ready(lines) if lines.iter().any(|line| line.at.is_some()))
    }

    /// The dialog for the lyrics' delay and speed. It dims nothing: the lines
    /// go on moving beside or behind it, so each change shows on the song as
    /// it plays. With the cover on top it lies over the top right corner of
    /// the lines, under the button that opens it; with the cover on the left,
    /// where the Lyrics panel is a short strip under the controls, it lies
    /// over the cover. It stays until closed: by Done, its cross, the button,
    /// Escape, another song or another panel. Never taller than the room it
    /// is given: in less, it scrolls.
    fn lyric_timing_dialog(&self, p: Palette, cx: &mut Context<Self>) -> Stateful<Div> {
        let timing = self.lyric_timing;
        let step = |id: &'static str, label: &'static str, delay: f32, speed: f32| {
            div()
                .id(id)
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .h(px(30.))
                .min_w(px(30.))
                .px(px(9.))
                .rounded(px(15.))
                .bg(p.surface_container_low)
                .text_xs()
                .font_weight(FontWeight::MEDIUM)
                .cursor_pointer()
                .hover(|s| s.bg(p.surface))
                .child(label)
                .on_click(cx.listener(move |this, _, window, cx| this.nudge_lyrics(delay, speed, window, cx)))
        };
        // A name and its value, what the value does, then the controls.
        let part = |name: &'static str, value: String, hint: String, controls: Div| {
            v_flex()
                .pt_3()
                .child(
                    h_flex()
                        .justify_between()
                        .items_end()
                        .child(div().font_weight(FontWeight::MEDIUM).child(name))
                        .child(
                            div()
                                .font_family(DISPLAY_FONT)
                                .font_weight(FontWeight::MEDIUM)
                                .text_size(px(20.))
                                .line_height(px(24.))
                                .text_color(p.primary)
                                .child(value),
                        ),
                )
                .child(div().text_xs().text_color(p.on_surface_variant).child(hint))
                .child(controls.pt(px(10.)).gap(px(10.)).items_center())
        };
        let slider = |state: &Entity<SliderState>, label: &'static str| {
            div().flex_1().min_w_0().child(Slider::new(state).accessibility_label(label))
        };
        let pill = |id: &'static str| Button::new(id).rounded(ButtonRounded::Size(px(20.)));
        v_flex()
                .id("lyric-timing-dialog")
                .w(px(372.))
                .max_w_full()
                .max_h_full()
                .overflow_y_scroll()
                .px_5()
                .pt_4()
                .pb_4()
                .rounded(px(24.))
                .bg(p.surface_container_high)
                .border_1()
                .border_color(p.outline_variant)
                .shadow_lg()
                // The lines under it are not hovered or clicked through it.
                // A click elsewhere leaves it open: fitting lyrics to a song
                // means pausing, seeking and clicking lines meanwhile.
                .occlude()
                .child(
                    h_flex()
                        .justify_between()
                        .items_center()
                        .child(
                            div().font_family(DISPLAY_FONT).text_lg().font_weight(FontWeight::MEDIUM).child("Lyrics timing"),
                        )
                        .child(icon_button("lyric-timing-close", IconName::Close, "Close (Esc)").on_click(cx.listener(
                            |this, _, _, cx| {
                                this.close_lyric_timing(cx);
                                cx.notify();
                            },
                        ))),
                )
                .child(part(
                    "Delay",
                    timing.delay_label(),
                    timing.delay_hint(),
                    h_flex()
                        .child(step("lyric-earlier-more", "−0.5", -0.5, 0.))
                        .child(step("lyric-earlier", "−0.1", -0.1, 0.))
                        .child(slider(&self.lyric_delay_slider, "Lyrics delay"))
                        .child(step("lyric-later", "+0.1", 0.1, 0.))
                        .child(step("lyric-later-more", "+0.5", 0.5, 0.)),
                ))
                .child(part(
                    "Speed",
                    timing.speed_label(),
                    timing.speed_hint().into(),
                    h_flex()
                        .child(step("lyric-slower", "−1%", 0., -0.01))
                        .child(slider(&self.lyric_speed_slider, "Lyrics speed"))
                        .child(step("lyric-faster", "+1%", 0., 0.01)),
                ))
                .child(
                    h_flex()
                        .mt_4()
                        .pt_3()
                        .gap_3()
                        .justify_between()
                        .items_center()
                        .border_t_1()
                        .border_color(p.outline_variant)
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .text_xs()
                                .text_color(p.on_surface_variant)
                                .child("Remembered for these lyrics of this song."),
                        )
                        .child(
                            h_flex()
                                .flex_none()
                                .gap_1()
                                .child(
                                    pill("lyric-timing-reset")
                                        .ghost()
                                        .icon(Icon::new(Lucide::RotateCcw))
                                        .label("Reset")
                                        .disabled(!timing.is_set())
                                        .on_click(cx.listener(|this, _, window, cx| {
                                            this.time_lyrics(LyricsTiming::default(), true, cx);
                                            this.show_lyric_timing(window, cx);
                                        })),
                                )
                                .child(pill("lyric-timing-done").primary().label("Done").on_click(cx.listener(
                                    |this, _, _, cx| {
                                        this.close_lyric_timing(cx);
                                        cx.notify();
                                    },
                                ))),
                        ),
                )
    }

    /// The song's quality in the now-playing page's header: open the Audio
    /// info panel, or close it.
    fn toggle_audio_info(&mut self, cx: &mut Context<Self>) {
        self.audio_info_open = !self.audio_info_open;
        if self.audio_info_open {
            self.close_lyric_timing(cx);
        }
        cx.notify();
    }

    /// What happens to the playing song's sound on its way out, stage by
    /// stage, as it plays. It stays until closed: by its cross, the button,
    /// Escape, or leaving the page. Never taller than the room it is given:
    /// in less, it scrolls.
    fn audio_info_dialog(&self, p: Palette, cx: &mut Context<Self>) -> Stateful<Div> {
        /// How strongly what is not changing the sound is drawn.
        const DIM: f32 = 0.45;
        const ICONS: [Lucide; 5] =
            [Lucide::FileMusic, Lucide::SlidersHorizontal, Lucide::AudioWaveform, Lucide::Volume2, Lucide::Speaker];
        let panel = v_flex()
            .id("audio-info-dialog")
            .w(px(364.))
            .max_w_full()
            .max_h_full()
            .overflow_y_scroll()
            .px_5()
            .pt_4()
            .pb_4()
            .rounded(px(24.))
            .bg(p.surface_container_high)
            .border_1()
            .border_color(p.outline_variant)
            .shadow_lg()
            // The page under it is not hovered or clicked through it.
            .occlude()
            .child(
                h_flex()
                    .flex_none()
                    .mb(px(10.))
                    .justify_between()
                    .items_center()
                    .child(div().font_family(DISPLAY_FONT).text_lg().font_weight(FontWeight::MEDIUM).child("Audio info"))
                    .child(icon_button("audio-info-close", IconName::Close, "Close (Esc)").on_click(cx.listener(
                        |this, _, _, cx| {
                            this.audio_info_open = false;
                            cx.notify();
                        },
                    ))),
            );
        let (Some(track), Some(player)) = (self.current(), &self.player) else { return panel };
        let report = audio_info::report(&audio_info::Facts {
            track,
            playback: &self.settings.playback,
            levelled: self.settings.playback.levelling_in(track, self.in_order),
            volume: if self.muted.is_some() { 0. } else { single(self.volume.read(cx).value()) },
            snapshot: &player.snapshot(),
            converted: self.playing_converted(),
        });
        let last = report.stages.len() - 1;
        let stages = report.stages.into_iter().zip(ICONS).enumerate().map(|(n, (stage, icon))| {
            let dim = stage.dim;
            // The stage's badge, and the line that joins it to the next one's.
            let badge = v_flex()
                .flex_none()
                .w(px(28.))
                .items_center()
                .child(
                    h_flex()
                        .flex_none()
                        .size(px(28.))
                        .justify_center()
                        .rounded_full()
                        .bg(p.secondary_container)
                        .text_color(p.on_secondary_container)
                        .child(Icon::new(icon).with_size(px(15.))),
                )
                .when(n < last, |d| d.child(div().flex_1().w(px(2.)).my(px(4.)).bg(p.outline_variant)));
            let head = h_flex()
                .h(px(28.))
                .gap_3()
                .justify_between()
                .items_center()
                .child(div().flex_none().text_sm().font_weight(FontWeight::MEDIUM).child(stage.name))
                .child(
                    div()
                        .min_w_0()
                        .truncate()
                        .font_family(DISPLAY_FONT)
                        .font_weight(FontWeight::MEDIUM)
                        .text_size(px(20.))
                        .line_height(px(24.))
                        .text_color(p.primary)
                        .when(dim, |d| d.opacity(DIM))
                        .child(stage.value),
                );
            let hint = stage.hint.map(|hint| {
                div()
                    .text_xs()
                    .line_height(px(16.))
                    .text_color(p.on_surface_variant)
                    .when(dim, |d| d.opacity(DIM))
                    .child(hint)
            });
            let has_lines = !stage.lines.is_empty();
            let lines = stage.lines.into_iter().map(|line| {
                h_flex()
                    .h(px(20.))
                    .gap_3()
                    .justify_between()
                    .items_center()
                    .text_xs()
                    .when(line.dim, |d| d.opacity(DIM))
                    .child(div().flex_none().text_color(p.on_surface_variant).child(line.name))
                    .child(div().min_w_0().truncate().text_color(p.on_surface).child(line.value))
            });
            div()
                .flex()
                .flex_none()
                .gap_3()
                .child(badge)
                .child(
                    v_flex()
                        .flex_1()
                        .min_w_0()
                        .pb(px(15.))
                        .child(head)
                        .children(hint)
                        .when(has_lines, |d| d.child(v_flex().pt(px(2.)).children(lines))),
                )
        });
        let line = audio_info::last_line(&report.changed);
        // Its first words stand out from the list after them.
        let lead = line.find(':').map_or(line.len(), |colon| colon + 1);
        let strong =
            HighlightStyle { color: Some(p.on_surface.into()), font_weight: Some(FontWeight::MEDIUM), ..Default::default() };
        panel.children(stages).child(
            div()
                .flex()
                .flex_none()
                .pt_3()
                .gap(px(10.))
                .border_t_1()
                .border_color(p.outline_variant)
                .child(div().flex_none().mt(px(4.)).size(px(8.)).rounded_full().bg(p.primary))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_xs()
                        .line_height(px(16.))
                        .text_color(p.on_surface_variant)
                        .child(StyledText::new(line).with_highlights([(0..lead, strong)])),
                ),
        )
    }

    /// Where the song is in the lyrics' own time: its position, by the delay
    /// and speed set for the lyrics on screen. What finds the sung line asks this.
    fn lyric_position(&self) -> f32 {
        self.lyric_timing.in_lyrics(self.heard_position())
    }

    /// The position in the song that is heard now, by the delay that is set
    /// for the lyrics of every song: Bluetooth plays late.
    fn heard_position(&self) -> f32 {
        self.exact_position() - self.own.lyrics_delay
    }

    /// How long until the Lyrics panel has something new to show by itself:
    /// the next line, or following again after a scroll by hand.
    fn lyrics_wait(&self) -> Option<Duration> {
        let Lyrics::Ready(lines) = &self.lyrics else { return None };
        if self.settings.player_panel != PlayerPanel::Lyrics || !self.playing || self.loading {
            return None;
        }
        let line = until_next_lyric(lines, self.heard_position(), self.lyric_timing, self.speed())
            .map(Duration::from_secs_f32);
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
        match lyric_move(lines, self.lyric_position(), self.lyric_line) {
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
        if self.watches() {
            self.lyrics = Lyrics::Missing;
            return;
        }
        let Some(source) = self.source(&track.source_id).cloned() else {
            self.lyrics = Lyrics::Missing;
            return;
        };
        self.lyrics = Lyrics::Loading;
        // The dialog was for the lyrics that were on screen.
        self.close_lyric_timing(cx);
        let (generation, online) = (self.generation, self.settings.auto_fetch);
        let choice = self.lyrics_choice(&track.key());
        // The same as for the song itself: none are looked for in passing.
        let settles = self.settles();
        let executor = cx.background_executor().clone();
        // Lines and their readings are worked out off the UI thread: the first
        // Japanese line loads a dictionary.
        let find = async move {
            let found = sources::lyrics(&source, &track, online, choice)?;
            let origin = found.as_ref().map(|found| (found.origin, found.other));
            let longer = found.as_ref().is_some_and(|found| crate::library::runs_past(&found.text, track.secs));
            let lines = found.map(|found| parse_lyrics(&found.text)).unwrap_or_default();
            let japanese = crate::romanize::looks_japanese(lines.iter().map(|l| l.text.as_str()));
            // Which dictionary these are read with, to notice a change meanwhile.
            let read_with = crate::romanize::generation();
            let (readings, ruby) = readings_of(&lines);
            let texts: Vec<String> = lines.iter().map(|l| l.text.clone()).collect();
            let language = sources::translate::source_language(&texts, japanese);
            anyhow::Ok((lines, readings, ruby, language, origin, longer, read_with))
        };
        cx.spawn(async move |this, cx| {
            if !settles.is_zero() {
                executor.timer(settles).await;
                if !this.update(cx, |this, _| this.generation == generation).unwrap_or(false) {
                    return;
                }
            }
            let result = executor.spawn(find).await;
            this.update(cx, |this, cx| {
                // Another track started meanwhile.
                if this.generation != generation {
                    return;
                }
                let failed = result.is_err();
                let (lines, readings, ruby, language, origin, longer, read_with) = result.unwrap_or_else(|err| {
                    log::warn!("lyrics: {err:#}");
                    (Vec::new(), Vec::new(), Vec::new(), None, None, false, crate::romanize::generation())
                });
                this.lyric_origin = origin;
                this.lyric_longer = longer;
                // These lyrics as the user moved them, if they did.
                this.lyric_timing = match (origin, this.current().map(Track::key)) {
                    (Some((origin, _)), Some(key)) => {
                        this.collections.lyric_timing(&key, origin == sources::LyricsOrigin::Online)
                    }
                    _ => LyricsTiming::default(),
                };
                this.lyric_readings = readings;
                this.lyric_ruby = ruby;
                this.lyric_language = language;
                this.lyrics = match lines.is_empty() {
                    _ if failed => Lyrics::Failed,
                    true => Lyrics::Missing,
                    false => Lyrics::Ready(lines),
                };
                // The dictionary was changed while these were read.
                if crate::romanize::generation() != read_with {
                    this.reread_lyrics(cx);
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Work out the readings and furigana of the lyrics on screen again, with
    /// the dictionary in use now.
    fn reread_lyrics(&mut self, cx: &mut Context<Self>) {
        let Lyrics::Ready(lines) = &self.lyrics else { return };
        let (lines, generation) = (lines.clone(), self.generation);
        let task = cx.background_executor().spawn(async move {
            let read_with = crate::romanize::generation();
            (readings_of(&lines), read_with)
        });
        cx.spawn(async move |this, cx| {
            let ((readings, ruby), read_with) = task.await;
            this.update(cx, |this, cx| {
                // Another track started meanwhile: its lyrics are read as they load.
                if this.generation != generation {
                    return;
                }
                // Changed again while these were read: once more.
                if crate::romanize::generation() != read_with {
                    this.reread_lyrics(cx);
                    return;
                }
                this.lyric_readings = readings;
                this.lyric_ruby = ruby;
                this.lyric_line = None;
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Open the dictionary in use, if it is on this computer, and read
    /// Japanese with it from now on; with none otherwise. Of several changes
    /// close together only the last takes effect, whichever is opened first.
    fn read_with_dictionary(&mut self, cx: &mut Context<Self>) {
        let asked = self.reader_asked.again();
        let in_use = self.settings.japanese_dictionary;
        let task = cx.background_executor().spawn(async move {
            let root = dictionary::root()?;
            let kind = dictionary::readable(&root, in_use);
            let opened = kind.map(|kind| crate::romanize::open(kind, &dictionary::folder(&root, kind))).transpose();
            anyhow::Ok((kind, opened))
        });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            this.update(cx, |this, cx| {
                // Overtaken by a later change, which reads with what is chosen now.
                if !this.reader_asked.is_latest(asked) {
                    return;
                }
                let reader = match result {
                    Ok((_, Ok(reader))) => reader,
                    Ok((kind, Err(err))) => {
                        log::warn!("dictionary: {err:#}");
                        let name = kind.map_or("The dictionary", Dictionary::name);
                        this.notice = Some(format!("{name} could not be opened. Remove it in Settings and get it again."));
                        None
                    }
                    Err(err) => {
                        this.notice = Some(format!("Dictionaries: {err:#}"));
                        None
                    }
                };
                crate::romanize::set_reader(reader);
                // Search reads names with the dictionary too, and keeps what it read.
                this.library.forget_readings();
                this.refresh_results(cx);
                this.reread_lyrics(cx);
                this.delete_removed_dictionaries(cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Delete the dictionaries that were removed, now that reading has moved
    /// on from them.
    fn delete_removed_dictionaries(&mut self, cx: &mut Context<Self>) {
        let removed = std::mem::take(&mut self.dictionary_removals);
        if removed.is_empty() {
            return;
        }
        let task = cx.background_executor().spawn(async move {
            let root = dictionary::root()?;
            removed.into_iter().try_for_each(|dictionary| dictionary::remove(&root, dictionary))
        });
        cx.spawn(async move |this, cx| {
            if let Err(err) = task.await {
                this.update(cx, |this, cx| {
                    this.notice = Some(format!("Could not remove the dictionary: {err:#}"));
                    cx.notify();
                })
                .ok();
            }
        })
        .detach();
    }

    /// Choose the dictionary Japanese is read with, or none.
    fn use_dictionary(&mut self, dictionary: Option<Dictionary>, cx: &mut Context<Self>) {
        let settings = &mut self.settings;
        dictionary::use_one(&mut settings.japanese_dictionary, &mut settings.dictionaries_wanted, dictionary);
        self.save_settings();
        self.read_with_dictionary(cx);
        cx.notify();
    }

    /// Get a dictionary: it is wanted from now on, the one in use if none
    /// was, and downloaded unless it is here or on its way already.
    fn get_dictionary(&mut self, dictionary: Dictionary, cx: &mut Context<Self>) {
        let settings = &mut self.settings;
        dictionary::want(&mut settings.japanese_dictionary, &mut settings.dictionaries_wanted, dictionary);
        self.save_settings();
        // Here already, perhaps, and in use only since a moment ago.
        self.read_with_dictionary(cx);
        self.fetch_dictionary(dictionary, cx);
    }

    /// Download a dictionary unless it is here or on its way already. What
    /// is wanted and what is in use stay as they are.
    fn fetch_dictionary(&mut self, dictionary: Dictionary, cx: &mut Context<Self>) {
        cx.notify();
        let installed = dictionary::root().is_ok_and(|root| dictionary::is_installed(&root, dictionary));
        if !should_fetch(&self.dictionary_downloads, dictionary, installed) {
            return;
        }
        let (got, cancel) = (Arc::new(AtomicU64::new(0)), Arc::new(AtomicBool::new(false)));
        let download = DictionaryDownload { got: got.clone(), cancel: cancel.clone(), running: true, failed: None };
        self.dictionary_downloads.insert(dictionary, download);
        self.watch_downloads(cx);
        let task = cx.background_executor().spawn({
            let cancel = cancel.clone();
            async move { dictionary::fetch(dictionary, &got, &cancel) }
        });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            this.update(cx, |this, cx| {
                // A download cancelled and asked for again is another one's business.
                let ours = this.dictionary_downloads.get(&dictionary).is_some_and(|d| Arc::ptr_eq(&d.cancel, &cancel));
                match result {
                    Ok(()) => {
                        if ours {
                            this.dictionary_downloads.remove(&dictionary);
                        }
                        if this.settings.japanese_dictionary == Some(dictionary) {
                            this.read_with_dictionary(cx);
                        }
                    }
                    Err(err) if err.is::<dictionary::Cancelled>() => {}
                    Err(err) => {
                        let reason = format!("{err:#}");
                        this.notice = Some(format!(
                            "Could not get {}: {reason}. sympHH will try again the next time it starts.",
                            dictionary.name()
                        ));
                        if let Some(download) = this.dictionary_downloads.get_mut(&dictionary).filter(|_| ours) {
                            download.running = false;
                            download.failed = Some(reason);
                        }
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Stop a dictionary's download; it is no longer wanted.
    fn cancel_dictionary(&mut self, dictionary: Dictionary, cx: &mut Context<Self>) {
        if let Some(download) = self.dictionary_downloads.remove(&dictionary) {
            download.cancel.store(true, std::sync::atomic::Ordering::Relaxed);
        }
        let settings = &mut self.settings;
        dictionary::forget(&mut settings.japanese_dictionary, &mut settings.dictionaries_wanted, dictionary);
        self.save_settings();
        self.read_with_dictionary(cx);
        cx.notify();
    }

    /// Delete a dictionary from this computer; it is no longer wanted.
    fn remove_dictionary(&mut self, dictionary: Dictionary, cx: &mut Context<Self>) {
        if let Some(download) = self.dictionary_downloads.remove(&dictionary) {
            download.cancel.store(true, std::sync::atomic::Ordering::Relaxed);
        }
        let settings = &mut self.settings;
        dictionary::forget(&mut settings.japanese_dictionary, &mut settings.dictionaries_wanted, dictionary);
        self.save_settings();
        // Its files go once reading has moved to the one in use now.
        self.dictionary_removals.push(dictionary);
        self.read_with_dictionary(cx);
        cx.notify();
    }

    /// The card that asks, the first time, which Japanese dictionary to get.
    /// It stays until one of its two buttons is pressed.
    fn dictionary_card(&self, choice: &DictionaryChoice, p: Palette, cx: &mut Context<Self>) -> impl IntoElement {
        let rows = Dictionary::ALL.map(|dictionary| {
            let (tick, mark) = match dictionary {
                Dictionary::Ipadic => ("choose-ipadic", "use-ipadic"),
                Dictionary::Sudachi => ("choose-sudachi", "use-sudachi"),
            };
            let change = |act: fn(&mut DictionaryChoice, Dictionary)| {
                cx.listener(move |this, _: &bool, _, cx| {
                    if let Some(choice) = &mut this.dictionary_choice {
                        act(choice, dictionary);
                    }
                    cx.notify();
                })
            };
            h_flex()
                .gap_4()
                .items_center()
                .child(
                    Checkbox::new(tick)
                        .checked(choice.ticked.contains(&dictionary))
                        .on_click(change(DictionaryChoice::toggle)),
                )
                .child(
                    v_flex()
                        .flex_1()
                        .min_w_0()
                        .child(
                            h_flex()
                                .gap_3()
                                .items_baseline()
                                .child(div().font_weight(FontWeight::MEDIUM).child(dictionary.name()))
                                .child(div().text_xs().text_color(p.on_surface_variant).child(dictionary.sizes())),
                        )
                        .child(div().text_xs().text_color(p.on_surface_variant).child(dictionary.blurb())),
                )
                .child(
                    Radio::new(mark)
                        .label("use")
                        .checked(choice.in_use == Some(dictionary))
                        .on_click(change(DictionaryChoice::mark)),
                )
        });
        let button = |id: &'static str, label: &'static str| {
            Button::new(id).rounded(ButtonRounded::Size(px(20.))).label(label)
        };
        div()
            .id("dictionary-scrim")
            .absolute()
            .inset_0()
            .occlude()
            .flex()
            .items_center()
            .justify_center()
            .bg(gpui_kit::black().opacity(0.5))
            .child(
                v_flex()
                    .id("dictionary-card")
                    .w(px(560.))
                    .p_6()
                    .gap_5()
                    .rounded(px(28.))
                    .bg(p.surface_container_high)
                    .child(div().font_family(DISPLAY_FONT).text_size(px(24.)).child("Japanese lyrics"))
                    .child(div().text_sm().text_color(p.on_surface_variant).child(
                        "sympHH can show furigana and a romanised line for Japanese lyrics, and find Japanese \
                         names by how they are read. For kanji it needs a dictionary. Choose which to get. You \
                         can change this later in Settings.",
                    ))
                    .children(rows)
                    .child(
                        h_flex()
                            .pt_2()
                            .gap_2()
                            .justify_end()
                            .child(button("dictionary-none-at-all", "No dictionary").ghost().on_click(cx.listener(
                                |this, _, _, cx| this.answer_dictionary_card(DictionaryChoice { ticked: Vec::new(), in_use: None }, cx),
                            )))
                            .child(button("dictionary-continue", choice.button()).primary().on_click(cx.listener(
                                |this, _, _, cx| {
                                    if let Some(choice) = this.dictionary_choice.clone() {
                                        this.answer_dictionary_card(choice, cx);
                                    }
                                },
                            ))),
                    ),
            )
    }

    /// The first-start question is answered: get what was ticked and read
    /// with what was marked. The card does not come again.
    fn answer_dictionary_card(&mut self, choice: DictionaryChoice, cx: &mut Context<Self>) {
        self.dictionary_choice = None;
        self.settings.dictionary_asked = true;
        self.save_settings();
        for dictionary in &choice.ticked {
            self.get_dictionary(*dictionary, cx);
        }
        self.use_dictionary(choice.in_use, cx);
    }

    /// Settings: the dictionaries Japanese lyrics can be read with, one row
    /// each, and a row for reading with none.
    fn dictionary_settings(&self, p: Palette, cx: &mut Context<Self>) -> SettingsCard {
        let in_use = self.settings.japanese_dictionary;
        let root = dictionary::root().ok();
        let button = |id: &'static str, label: &'static str| {
            Button::new(id).ghost().rounded(ButtonRounded::Size(px(20.))).label(label)
        };
        let said = |text: String| div().flex_none().text_sm().text_color(p.on_surface_variant).child(text);
        let none = match in_use {
            None => said("In use".into()).into_any_element(),
            Some(_) => button("dictionary-none", "Use")
                .on_click(cx.listener(|this, _, _, cx| this.use_dictionary(None, cx)))
                .into_any_element(),
        };
        let mut rows = SettingsCard::new("Lyrics", "Japanese dictionary").child(setting_row(
            "No dictionary",
            "Kana are still read. Kanji stay as they are, without furigana, and search does not find them by \
             how they are read.",
            none,
            p,
        ));
        for dictionary in Dictionary::ALL {
            let installed = root.as_ref().is_some_and(|root| dictionary::is_installed(root, dictionary));
            let state = dictionary_row(dictionary, in_use, installed, self.dictionary_downloads.get(&dictionary));
            let (first, second) = match dictionary {
                Dictionary::Ipadic => ("dictionary-ipadic", "dictionary-ipadic-remove"),
                Dictionary::Sudachi => ("dictionary-sudachi", "dictionary-sudachi-remove"),
            };
            let mut detail = format!("{}. {}", dictionary.sizes(), dictionary.blurb());
            let mut controls = h_flex().flex_none().gap_2().items_center();
            match &state {
                DictionaryRow::Downloading(percent) => controls = controls.child(said(format!("{percent}%"))),
                DictionaryRow::InUse => controls = controls.child(said("In use".into())),
                DictionaryRow::Failed(reason) => detail = format!("Could not get it: {reason}"),
                DictionaryRow::Missing | DictionaryRow::Installed => {}
            }
            for action in dictionary_actions(&state) {
                controls = controls.child(match action {
                    "Get" => button(first, "Get")
                        .on_click(cx.listener(move |this, _, _, cx| this.get_dictionary(dictionary, cx))),
                    "Use" => button(first, "Use")
                        .on_click(cx.listener(move |this, _, _, cx| this.use_dictionary(Some(dictionary), cx))),
                    "Cancel" => button(second, "Cancel")
                        .on_click(cx.listener(move |this, _, _, cx| this.cancel_dictionary(dictionary, cx))),
                    _ => button(second, "Remove")
                        .on_click(cx.listener(move |this, _, _, cx| this.remove_dictionary(dictionary, cx))),
                });
            }
            rows = rows.child(setting_row(dictionary.name(), detail, controls, p));
        }
        rows
    }

    /// Redraw the window a few times a second while a dictionary downloads,
    /// so that its progress moves.
    fn watch_downloads(&mut self, cx: &mut Context<Self>) {
        if std::mem::replace(&mut self.watching_downloads, true) {
            return;
        }
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_millis(250)).await;
                let running = this.update(cx, |this, cx| {
                    let running = this.dictionary_downloads.values().any(|download| download.running);
                    this.watching_downloads = running;
                    cx.notify();
                    running
                });
                if !matches!(running, Ok(true)) {
                    break;
                }
            }
        })
        .detach();
    }

    /// Match the colour scheme to the playing track's cover, if that is on,
    /// and take the cover's main colours for the visualiser either way.
    fn update_scheme(&mut self, cx: &mut Context<Self>) {
        let cover = self.current().and_then(|t| t.cover.clone());
        if cover.is_none() || !self.settings.cover_color {
            material::set_source(material::Source::Palette(self.settings.palette), self.settings.color_style, self.settings.theme, None, cx);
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
                    let (source, colours) = match found {
                        Some((colour, colours)) => (material::Source::Cover(colour), colours),
                        None => (material::Source::Palette(settings.palette), Vec::new()),
                    };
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

    fn add_folder(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let paths = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some("Add folder".into()),
        });
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(paths))) = paths.await else { return };
            let Some(path) = paths.into_iter().next() else { return };
            this.update_in(cx, |this, window, cx| {
                let exists = this
                    .sources
                    .iter()
                    .any(|s| matches!(&s.kind, SourceKind::Local { path: p } if *p == path));
                if exists {
                    this.notice = Some(format!("{} is already a source.", path.display()));
                } else {
                    this.add_source(SourceConfig::new(config::new_id(), SourceKind::Local { path }), window, cx);
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Save a new source and start syncing it. Where one is shown at a time, it
    /// is this one from now on. Returns false if saving failed.
    fn add_source(&mut self, source: SourceConfig, window: &mut Window, cx: &mut Context<Self>) -> bool {
        self.sources.push(source.clone());
        if let Err(err) = config::save_sources(&self.sources) {
            self.sources.pop();
            self.notice = Some(format!("Could not save the source: {err:#}"));
            return false;
        }
        match self.settings.several_sources {
            true => self.sync(source, cx),
            false => self.turn_to(&source.id, window, cx),
        }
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
                        } else if this.add_source(SourceConfig::new(id.clone(), kind), window, cx) {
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

    /// Open or close a source's options. Its server is asked for its
    /// libraries each time they open, as those can change.
    fn toggle_source_options(&mut self, id: &str, cx: &mut Context<Self>) {
        cx.notify();
        if self.source_options.as_deref() == Some(id) {
            self.source_options = None;
            return;
        }
        self.source_options = Some(id.to_string());
        self.fetch_libraries(id, cx);
    }

    /// Ask a server in the background which libraries it has.
    fn fetch_libraries(&mut self, id: &str, cx: &mut Context<Self>) {
        let Some(source) = self.source(id).filter(|s| s.has_libraries()).cloned() else { return };
        let fetching = libraries_request(id);
        if !self.fetching.insert(fetching.clone()) {
            return;
        }
        cx.notify();
        let task = cx.background_executor().spawn({
            let source = source.clone();
            async move { sources::libraries(&source) }
        });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            this.update(cx, |this, cx| {
                this.fetching.remove(&fetching);
                cx.notify();
                if this.source(&source.id).is_some() {
                    this.server_libraries.insert(source.id, result.map_err(|err| format!("{err:#}")));
                }
            })
            .ok();
        })
        .detach();
    }

    /// Show or leave out the songs of one of a server's libraries.
    fn show_library(&mut self, id: &str, library: &str, on: bool, cx: &mut Context<Self>) {
        let Some(index) = self.sources.iter().position(|s| s.id == id) else { return };
        let was = self.sources[index].hidden_libraries.clone();
        let hidden = &mut self.sources[index].hidden_libraries;
        hidden.retain(|kept| kept != library);
        if !on {
            hidden.push(library.to_string());
        }
        cx.notify();
        if let Err(err) = config::save_sources(&self.sources) {
            self.sources[index].hidden_libraries = was;
            self.notice = Some(format!("Could not save the source: {err:#}"));
            return;
        }
        // What is kept is of the libraries chosen before.
        self.shelves.outdated(id);
        shelves::forget(id);
        let source = self.sources[index].clone();
        self.sync(source, cx);
    }

    fn remove_source(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(index) = self.sources.iter().position(|s| s.id == id) else { return };
        let was_picked = !self.settings.several_sources && self.shows(id);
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
        self.shelves.forget(id);
        shelves::forget(id);
        self.aside.remove(id);
        self.server_libraries.remove(id);
        self.artist_pictures.remove(id);
        self.server_playlists.remove(id);
        self.confirm_remove = None;
        self.drop_hidden_songs(window, cx);
        // Another one is shown in its place.
        match was_picked {
            true => self.show_anew(window, cx),
            false => self.rebuild(cx),
        }
    }

    // ---- Playback ------------------------------------------------------

    fn current(&self) -> Option<&Track> {
        self.queue.get(self.position).map(|entry| &entry.track)
    }

    fn is_current(&self, track: &Track) -> bool {
        self.current().is_some_and(|c| c.source_id == track.source_id && c.locator == track.locator)
    }

    fn apply_volume(&self, slider: f32) {
        if let Some(player) = &self.player {
            // Squared so the slider feels even to the ear.
            player.set_volume(slider * slider * self.dusk_level());
        }
    }

    fn stop(&mut self) {
        if let Some(player) = &self.player {
            player.stop();
        }
        self.put_away();
    }

    /// The song that was on is no more, but for its sound, which is stopped or
    /// fades out.
    fn put_away(&mut self) {
        self.track_over();
        self.generation += 1;
        self.playing = false;
        self.loading = false;
        self.set_going(false);
        // Where it was left off means nothing to the next song.
        self.put_at(0);
        self.next_up = None;
        self.gapless_queued = false;
        self.lined_up = None;
        self.keep_hold(None);
        self.blend_next = None;
    }

    /// Replace the queue with these library tracks and play the one at `start`.
    fn play(&mut self, tracks: Vec<usize>, start: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.stir();
        // In a group it is for everybody, and the rest of its queue stays.
        if self.give_group(tracks.get(start..).unwrap_or_default(), true, true, cx) {
            return;
        }
        // Whoever was listened along with no longer is, and this is the queue now.
        self.end_along();
        self.queue = tracks
            .into_iter()
            .map(|i| {
                let mut track = self.library.tracks[i].clone();
                track.cover = self.library.cover_of(i).cloned();
                track.into()
            })
            .collect();
        self.heard = Heard::default();
        self.undo = None;
        self.position = start.min(self.queue.len().saturating_sub(1));
        self.asked = 0;
        self.queue_rev += 1;
        self.start_current(window, cx);
    }

    /// How long the track that is on has yet to stay on before a server is asked
    /// for anything of it. Nothing unless it is one of several in a row.
    fn settles(&self) -> Duration {
        let on_for = self.put_on.map_or(SETTLES, |put_on| put_on.elapsed());
        if self.hurried { SETTLES.saturating_sub(on_for) } else { Duration::ZERO }
    }

    /// Forget everything that belonged to the previous track. Leaves the sound alone.
    fn begin_track(&mut self, cx: &mut Context<Self>) {
        self.track_over();
        self.sleep_through();
        self.generation += 1;
        self.loading = false;
        self.waiting = None;
        self.in_order = order::in_order(&self.queue, self.position, self.shuffle);
        self.note_heard();
        self.hurried = self.put_on.replace(std::time::Instant::now()).is_some_and(|before| before.elapsed() < HURRY);
        self.taken_up = None;
        self.elapsed = 0;
        self.gapless_queued = false;
        self.lined_up = None;
        self.scrub = None;
        self.lyrics = Lyrics::Unloaded;
        // The next song's lyrics have a timing of their own. Until they are
        // here there are none to move: a slider still held as the song
        // changed must not file its value under this one.
        self.close_lyric_timing(cx);
        self.lyric_timing = LyricsTiming::default();
        self.lyric_longer = false;
        self.lyric_origin = None;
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

    /// Tell the server of the track that sounds something about it. A file
    /// on this computer has no server, and no server is told anything while
    /// scrobbling is switched off.
    fn tell(&mut self, what: sources::PlayReport) {
        // It first has to know that the track is on.
        if self.sounds_at.take().is_some()
            && !matches!(what, sources::PlayReport::Started { .. })
            && let Some(started) = self.listening.as_ref().map(Listening::started)
        {
            self.tell(started);
        }
        if !self.settings.scrobble {
            return;
        }
        let Some(listening) = self.listening.as_ref().filter(|listening| listening.for_server()) else { return };
        let Some(source) = self.source(&listening.track.source_id) else { return };
        // A server that converts the song for streaming is told that it does.
        let converted = self.arrived.get(&listening.track).is_some_and(|arrived| arrived.converted);
        self.reporter.set_speed(self.speed());
        self.reporter.tell(source, &listening.track.locator, what, converted);
        self.told = std::time::Instant::now();
        // What the server now takes to be so.
        let sounding = match what {
            sources::PlayReport::Started { .. } => true,
            sources::PlayReport::Paused { paused, .. } | sources::PlayReport::Still { paused, .. } => !paused,
            sources::PlayReport::Played { .. } | sources::PlayReport::Stopped { .. } => return,
        };
        let (speed, now) = (self.speed(), self.told);
        if let Some(listening) = &mut self.listening {
            listening.said(sounding, speed, now);
        }
    }

    /// Tell a Navidrome or Subsonic server where the track stands, once that
    /// is not where it takes it to be: whoever listens along goes by it.
    fn put_right(&mut self) {
        let speed = self.speed();
        let Some(listening) = &mut self.listening else { return };
        if self.loading || !matches!(listening.track.locator, Locator::Subsonic(_)) {
            return;
        }
        let (sounding, place) = match &self.player {
            // It is to go on from here once there is an output.
            _ if self.gone.is_some() => (false, Duration::from_secs(self.resume_at.unwrap_or(0) as u64)),
            Some(player) if !player.finished() => (self.playing && !player.waiting(), player.position()),
            _ => return,
        };
        if listening.astray(place, sounding, speed, std::time::Instant::now()) {
            listening.moved_to(place);
            let still = listening.still(!sounding);
            self.tell(still);
        }
    }

    /// The current track has started, this far in: its server is told that it
    /// is on, once it has been `silent` for as long as the one before fades out.
    fn track_started(&mut self, at: Duration, silent: Duration) {
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default();
        self.listening = self.current().map(|track| Listening::begin(track, at, now.as_millis() as u64));
        if !silent.is_zero() {
            self.sounds_at = Some(std::time::Instant::now() + silent);
        } else if let Some(what) = self.listening.as_ref().map(Listening::started) {
            self.tell(what);
        }
    }

    /// The track that sounded ran to its end, or faded into the next.
    fn track_ended(&mut self) {
        if let Some(what) = self.listening.as_mut().and_then(Listening::ended) {
            self.note_play();
            self.tell(what);
        }
    }

    /// The track that sounds has been heard for long enough to count as
    /// played: it goes into the record kept on this computer.
    fn note_play(&mut self) {
        let Some(listening) = &self.listening else { return };
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default();
        self.history.record(&listening.track, now.as_secs() as i64);
        if self.files.leaves(kept::PLAYS) {
            return;
        }
        if let Err(err) = config::save_history(&self.history) {
            log::warn!("the record of what was played was not saved: {err:#}");
        }
    }

    /// The track that sounded is over: its server is told where it stopped.
    fn track_over(&mut self) {
        // One that was never heard, its server knows nothing of.
        let unheard = self.sounds_at.take().is_some();
        if let Some(what) = self.listening.as_ref().filter(|_| !unheard).map(Listening::over) {
            self.tell(what);
        }
        self.listening = None;
    }

    /// Switch telling servers what plays on or off. Off: the server of the
    /// track that sounds is first told that it is over, so that it does not
    /// go on showing it. On: it is told where the track in the player
    /// stands. The track is followed all the while, for the record kept
    /// here, so one that is switched on before it has been heard for long
    /// enough still counts as played on its server.
    fn set_scrobbling(&mut self, on: bool) {
        if !on {
            if let Some(what) = self.listening.as_ref().map(Listening::over) {
                self.tell(what);
            }
        }
        self.settings.scrobble = on;
        self.save_settings();
        if on {
            if let Some(what) = self.listening.as_ref().map(Listening::started) {
                self.tell(what);
            }
            if let Some(what) = self.listening.as_ref().filter(|_| !self.playing).map(|listening| listening.paused(true)) {
                self.tell(what);
            }
        }
    }

    /// Volume-levelling gain of the track that is on under the current
    /// setting, in decibels.
    fn gain_here(&self) -> f32 {
        self.current().map_or(0., |track| self.settings.playback.levelling_in(track, self.in_order).db)
    }

    /// The same of one that is to follow, where it is in the queue.
    fn gain_at(&self, next: usize) -> f32 {
        let in_order = order::in_order(&self.queue, next, self.shuffle);
        self.queue.get(next).map_or(0., |track| self.settings.playback.levelling_in(track, in_order).db)
    }

    /// Have the songs in the player as loud as the settings want them.
    fn set_gains(&self) {
        let Some(player) = &self.player else { return };
        let next = self.next_up.map(|next| self.gain_at(next));
        let (playing, lined_up) = gains_to_set(self.gain_here(), next, self.gapless_queued, player.loaded());
        player.set_gains(playing, lined_up);
    }

    /// Song-cache files that must not be removed: the one playing, the one
    /// lined up and the one that is ready to be.
    fn songs_in_use(&self) -> Vec<PathBuf> {
        let next = self.preloaded.iter().map(|(_, _, fetched)| &fetched.song);
        self.playing_song.iter().chain(&self.lined_up).chain(next).filter_map(Song::file).collect()
    }

    /// This is what holds the audio of the track that is on. What held the
    /// one before is let go of, and if that was still on its way it stops
    /// coming. The engine has it for some minutes more, for when it is gone
    /// back to.
    fn keep_hold(&mut self, song: Option<Song>) {
        self.coming = matches!(&song, Some(Song::Arriving(song)) if !song.is_over());
        self.playing_song = song;
    }

    /// How much of the track that is on is here, from its beginning on, as a
    /// part of the whole. 1 where none of it has to come, or nobody can tell.
    fn loaded(&self) -> f32 {
        match &self.playing_song {
            Some(song) => song.loaded().unwrap_or(1.),
            None if self.loading => 0.,
            None => 1.,
        }
    }

    /// The song cache's size limit, or `None` when songs are kept in memory.
    fn song_cache_limit(&self) -> Option<u32> {
        self.settings.song_cache.then_some(self.settings.song_cache_mb)
    }

    /// The copy to ask a track's server for in place of the song's own file,
    /// under the streaming settings as they stand. `None`: fetch it as it is.
    fn conversion_for(&self, track: &Track) -> Option<Conversion> {
        // A server is asked; a folder on this computer has no one to ask.
        let server = self
            .source(&track.source_id)
            .is_some_and(|source| matches!(source.kind, SourceKind::Subsonic { .. } | SourceKind::Jellyfin { .. }));
        copy_to_ask(self.settings.conversion(), track, server, self.unconvertible.contains(&track.key()))
    }

    /// What the playing song turned out to be when it was fetched. `None`
    /// for a file on this computer, and while nothing plays.
    fn playing_arrived(&self) -> Option<&sources::Arrived> {
        self.arrived.get(&self.current()?.key())
    }

    /// The copy that is playing in place of the song's own file, when the
    /// playing song's server converted it.
    fn playing_converted(&self) -> Option<audio_info::Converted> {
        audio_info::Converted::of(self.playing_arrived()?, self.current()?.secs)
    }

    /// The streaming format or bitrate was changed. The playing song carries
    /// on; the one lined up to follow was fetched under the old choice, and
    /// is fetched again.
    fn streaming_changed(&mut self, cx: &mut Context<Self>) {
        self.save_settings();
        self.preloaded = None;
        self.preloading = None;
        self.waiting_next = None;
        self.plan_next(cx);
        cx.notify();
    }

    /// Note what an opened song turned out to be.
    ///
    /// A converted copy that was no use is remembered for the rest of the
    /// run: one the server did not send (the song's own file came instead),
    /// and one that came and cannot be played, which is the error returned.
    /// The caller then fetches the song again, and gets it as it is. One
    /// that stops short of the song's length shows only once all of it is
    /// here: `take_up_again` sees to that.
    fn take_in(&mut self, track: &Track, opened: Opened) -> (anyhow::Result<Audio>, Song) {
        let Opened { audio, song, arrived } = opened;
        let key = track.key();
        if arrived.fell_back || (arrived.converted && audio.is_err()) {
            self.unconvertible.insert(key.clone());
        }
        self.arrived.insert(key, arrived);
        (audio, song)
    }

    /// Whether a queued track can start instantly: a local file, or a remote
    /// track whose audio has already been downloaded as the settings now ask.
    fn is_ready(&self, position: usize) -> bool {
        match self.queue.get(position) {
            Some(track) => match &track.locator {
                Locator::File(_) => true,
                _ => self.preloaded.as_ref().is_some_and(|(key, asked, fetched)| {
                    *key == track.key()
                        && still_wanted(*asked, self.conversion_for(track))
                        && fetched.song.is_here()
                }),
            },
            None => false,
        }
    }

    /// Decoded audio for a queued track if it can be had without waiting, and
    /// what holds it when it is a server's.
    fn ready_audio(&mut self, position: usize) -> Option<(anyhow::Result<Audio>, Option<Song>)> {
        if !self.is_ready(position) {
            return None;
        }
        let track = self.queue.get(position)?.track.clone();
        match &track.locator {
            Locator::File(path) => Some((Audio::from_file(path), None)),
            _ => {
                let (_, _, fetched) = self.preloaded.take()?;
                let copy = fetched.arrived.converted;
                match self.take_in(&track, open_song(fetched, &AtomicBool::new(false))) {
                    // A copy that will not play: the song itself is fetched in its turn.
                    (Err(err), _) if copy => {
                        log::warn!("a converted copy would not play ({err:#}); the song itself is fetched");
                        None
                    }
                    (audio, song) => Some((audio, Some(song))),
                }
            }
        }
    }

    /// Start the current queue position. Cuts straight in, unless a crossfade
    /// was asked for (an automatic transition, or "crossfade when skipping"),
    /// or the old track is to fade out first ("fade on skip").
    fn start_current(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        let wanted = self.blend_next.take().or_else(|| {
            let playback = &self.settings.playback;
            (playback.crossfade_on_skip && self.playing).then_some(playback.crossfade)
        });
        // A crossfade needs the new audio at once; otherwise the old track is cut.
        let blend = wanted.filter(|secs| *secs > 0. && self.is_ready(self.position)).unwrap_or(0.);
        if blend == 0. {
            self.make_way(self.is_ready(self.position));
            self.playing = false;
        }
        self.next_up = None;
        self.begin_track(cx);
        // Only Play with nothing loaded resumes mid-track; picking any track
        // starts it from the beginning.
        let resume = self.resume_at.take();
        self.pending_seek = if std::mem::take(&mut self.resuming) { resume } else { None };
        // Show the new track right away, even while it is still loading.
        self.publish_media();
        let Some(track) = self.current().cloned() else { return };
        if self.gone.is_some() {
            let at = self.pending_seek.take();
            self.wait_for_output(true, at, cx);
            self.set_going(true);
            return;
        }

        if let Some((audio, song)) = self.ready_audio(self.position) {
            self.keep_hold(song);
            self.launch(audio, blend, cx);
            return;
        }
        self.fetch_current(track, cx);
    }

    /// Fetch the current track's audio and start it as soon as there is
    /// enough of it. A converted copy that comes and cannot be played is given
    /// up for the song's own file, which is fetched in the same way, once.
    fn fetch_current(&mut self, track: Track, cx: &mut Context<Self>) {
        let Some(source) = self.source(&track.source_id).cloned() else {
            self.notice = Some("This track's source was removed.".into());
            return;
        };
        self.loading = true;
        let generation = self.generation;
        let copy = self.conversion_for(&track);
        // Nothing else is to take up the line. This very track may be on its
        // way already, as the one that was to follow.
        self.keep_hold(None);
        self.preloading = None;
        self.waiting_next = None;
        let waiting = Waiting::default();
        let stop = waiting.stop();
        self.waiting = Some(waiting);
        let begun = self
            .preloaded
            .take_if(|(_, _, fetched)| !fetched.song.is_here())
            .filter(|(key, asked, fetched)| {
                *key == track.key() && still_wanted(*asked, copy) && fetched.song.broken().is_none()
            })
            .map(|(_, _, fetched)| fetched);
        let (limit, keep) = (self.song_cache_limit(), self.songs_in_use());
        let wanted_track = track.clone();
        let settles = if begun.is_none() { self.settles() } else { Duration::ZERO };
        let executor = cx.background_executor().clone();
        cx.spawn(async move |this, cx| {
            // A server is not asked for songs that are only passed by.
            if !settles.is_zero() {
                executor.timer(settles).await;
            }
            let given_up = stop.clone();
            let task = executor.spawn(async move {
                let fetched = match begun {
                    Some(fetched) => fetched,
                    None => sources::song(&source, &wanted_track, copy, limit, &keep, &stop)?,
                };
                anyhow::Ok(open_song(fetched, &stop))
            });
            let result = task.await;
            this.update(cx, |this, cx| {
                // Something else was started while this downloaded.
                if this.generation != generation || given_up.load(Ordering::Relaxed) {
                    return;
                }
                let converted = result.as_ref().is_ok_and(|opened| opened.arrived.converted);
                let audio = result.and_then(|opened| {
                    let (audio, song) = this.take_in(&track, opened);
                    this.keep_hold(Some(song));
                    audio
                });
                if let (Err(err), true) = (&audio, converted) {
                    // `take_in` has marked the song: this time it is fetched as it is.
                    log::warn!("a converted copy would not play ({err:#}); fetching the song itself");
                    this.fetch_current(track, cx);
                    return;
                }
                this.loading = false;
                this.launch(audio, 0., cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Hand decoded audio to the player and settle the bookkeeping around it.
    fn launch(&mut self, audio: anyhow::Result<Audio>, blend: f32, cx: &mut Context<Self>) {
        // The output went while the song was fetched: it is still to start.
        self.loading = true;
        if blend == 0. {
            self.look_if_read();
        }
        let silenced = self.is_silenced(cx);
        self.loading = false;
        if silenced {
            return;
        }
        if self.shares() {
            self.launch_shared(audio, cx);
            return;
        }
        let gain = self.gain_here();
        match (audio, &self.player) {
            (Ok(audio), Some(player)) => {
                let resume = self.pending_seek.take().map(|at| Duration::from_secs(at as u64));
                // They have gone on while it was fetched, and go on while the
                // song before it fades out.
                let (at, fades) = match self.company.place() {
                    Some(place) if blend == 0. => (Some(place), self.steps.still_fades().mul_f32(self.speed())),
                    Some(place) => (Some(place), Duration::ZERO),
                    None => (resume, Duration::ZERO),
                };
                if at.is_some() {
                    // It begins there. A jump that fades would let some of its
                    // beginning be heard.
                    player.set_cuts(self.own.cuts().0, 0.);
                }
                player.play(audio, gain, blend);
                self.playing = true;
                let from = at.filter(|at| self.seek_to(*at + fades).is_ok());
                if let (Some(at), Some(player)) = (from, &self.player) {
                    self.elapsed = at.as_secs() as u32;
                    self.steps.begin_at(player.position());
                }
                if at.is_some() {
                    self.set_cuts();
                    // The output went just now, and no server is told of a song
                    // that did not begin.
                    if from.is_none() && self.is_silenced(cx) {
                        return;
                    }
                }
                // Still listened to: it goes on after its output was gone.
                let from = from.unwrap_or(Duration::from_secs(self.elapsed as u64));
                let taken_up = self.listening.as_mut().map(|listening| {
                    listening.moved_to(from);
                    listening.paused(false)
                });
                match taken_up {
                    Some(what) => self.tell(what),
                    None => self.track_started(from, if blend == 0. { self.steps.still_fades() } else { Duration::ZERO }),
                }
            }
            (Err(err), _) => {
                self.playing = false;
                self.notice = Some(format!("{err:#}"));
                // Play tries again from the same place.
                if let Some(at) = self.pending_seek.take() {
                    self.put_at(at);
                }
            }
            (Ok(_), None) => {}
        }
        self.plan_next(cx);
        self.publish_media();
    }

    /// Which queue position follows once this track ends on its own. Where
    /// that is none, and it is to go on, the library's other songs do.
    fn what_follows(&mut self) -> Option<usize> {
        let next = self.pick_next(true);
        let stops = self.stops_here() || self.queue.is_empty();
        if next.is_some() || stops || !self.own.goes_on || !self.add_others() {
            return next;
        }
        self.pick_next(true)
    }

    /// Put songs of the library, or of the source that plays where that is not
    /// shown, behind the last of the queue, by chance, and ones that are not in
    /// it if there are any. False where there are none.
    fn add_others(&mut self) -> bool {
        const MANY: usize = 25;
        let playing = self.current().map(|track| &track.source_id);
        let is_shown = playing.is_none_or(|source| self.shows(source));
        let spare = spare_library(is_shown, playing.and_then(|source| self.synced.get(source)));
        let queued: HashSet<TrackKey> = self.queue.iter().map(|track| track.key()).collect();
        let library = spare.as_ref().unwrap_or(&self.library);
        let (known, new): (Vec<usize>, Vec<usize>) =
            (0..library.shown_tracks).partition(|&i| queued.contains(&library.tracks[i].key()));
        let from = if new.is_empty() { known } else { new };
        let picked = mixed(from, |below| self.random(below));
        let library = spare.as_ref().unwrap_or(&self.library);
        let added = picked.into_iter().take(MANY).map(|i| {
            let mut track = library.tracks[i].clone();
            track.cover = library.cover_of(i).cloned();
            Entry::from(track)
        });
        let before = self.queue.len();
        self.queue.extend(added);
        self.queue_rev += 1;
        self.filled_up(before);
        self.queue.len() > before
    }

    /// Decide what plays after the current track and get it ready. Called
    /// when a track starts and whenever something that affects the answer changes.
    fn plan_next(&mut self, cx: &mut Context<Self>) {
        if !self.plan_is_open(cx) {
            return;
        }
        // Nobody here knows what they will play next.
        if self.company.leads() {
            self.next_up = None;
            return;
        }
        // In a group it is fetched ahead, and the server says when it is on.
        self.next_up = if self.shares() { self.next_shared() } else { self.what_follows() };
        let Some(track) = self.next_up.and_then(|n| self.queue.get(n)).map(|entry| entry.track.clone()) else { return };
        if matches!(track.locator, Locator::File(_)) {
            return;
        }
        let key = track.key();
        let copy = self.conversion_for(&track);
        let have = self.preloaded.as_ref().is_some_and(|(k, asked, _)| *k == key && still_wanted(*asked, copy));
        let wanted = (key, copy);
        // The playing track has the line to itself until all of it is here.
        if have || self.coming || self.preloading.as_ref() == Some(&wanted) {
            return;
        }
        let Some(source) = self.source(&track.source_id).cloned() else { return };
        let (limit, keep) = (self.song_cache_limit(), self.songs_in_use());
        let held = self.playing_song.as_ref().map_or(0, Song::in_memory);
        // Held in memory, the next track waits beside the playing one. When
        // the two would not fit the budget, it is fetched when its turn comes.
        if limit.is_none() {
            // A converted copy is as large as its bitrate makes it, not the song's own.
            let kbps = copy.map_or(track.bitrate.unwrap_or(0), |copy| copy.kbps);
            let expected = kbps as usize * 125 * track.secs as usize;
            if held + expected > sources::SONG_MEMORY_BUDGET {
                return;
            }
        }
        self.preloading = Some(wanted.clone());
        let waiting = Waiting::default();
        let (stop, given_up) = (waiting.stop(), waiting.stop());
        self.waiting_next = Some(waiting);
        let next = track.clone();
        let task = cx.background_executor().spawn(async move { sources::song(&source, &next, copy, limit, &keep, &stop) });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            this.update(cx, |this, _| {
                // Still the song that is to follow, and still as the settings
                // ask: they may have been changed while it was on its way.
                if this.preloading.as_ref() == Some(&wanted) && !given_up.load(Ordering::Relaxed) {
                    this.preloading = None;
                    let (key, copy) = wanted;
                    match result {
                        _ if !still_wanted(copy, this.conversion_for(&track)) => {}
                        // The size was a guess from the bitrate; check the real one.
                        Ok(fetched)
                            if limit.is_none() && held + fetched.song.in_memory() > sources::SONG_MEMORY_BUDGET => {}
                        Ok(fetched) => this.preloaded = Some((key, copy, fetched)),
                        Err(err) => log::warn!("preloading the next track: {err:#}"),
                    }
                }
            })
            .ok();
        })
        .detach();
    }

    /// Tracks come in while others play. Once all of the playing one is here,
    /// or no more of it will come, it is the next one's turn.
    fn follow_arrival(&mut self, cx: &mut Context<Self>) {
        if let Some((key, _, fetched)) = self.preloaded.take_if(|(_, _, fetched)| fetched.song.broken().is_some())
            && fetched.song.broken().is_some_and(|broken| broken.cut_short)
        {
            // The copy ends early: the song itself is fetched. One that was
            // lost on its way is fetched when its turn comes.
            self.unconvertible.insert(key);
            self.plan_next(cx);
        }
        let Some(Song::Arriving(song)) = self.playing_song.as_ref().filter(|_| self.coming) else { return };
        if !song.is_over() {
            return;
        }
        let size = song.size();
        self.coming = false;
        // Its size, and with it its bitrate, may not have been known before.
        if let Some(key) = self.current().map(Track::key)
            && let (Some(arrived), Some(size)) = (self.arrived.get_mut(&key), size)
        {
            arrived.bytes = size;
        }
        self.plan_next(cx);
        cx.notify();
    }

    /// Say that a track is waited for, once that has taken a moment.
    fn follow_wait(&mut self, cx: &mut Context<Self>) {
        // Somebody in the group may not be there yet.
        let others = self.shares() && self.is_going() && !self.playing;
        let silent = self.loading || others || (self.playing && self.player.as_ref().is_some_and(Player::waiting));
        self.silent_since = if silent { self.silent_since.or_else(|| Some(std::time::Instant::now())) } else { None };
        let waits = self.silent_since.is_some_and(|since| since.elapsed() >= SAY_AFTER);
        if waits != self.waits {
            self.waits = waits;
            self.publish_media();
            cx.notify();
        }
    }

    /// No more of the track comes, and all that came has been played. Ask for
    /// it again, and go on from here.
    fn take_up_again(&mut self, cx: &mut Context<Self>) {
        let (Some(track), Some(player)) = (self.current().cloned(), &self.player) else { return };
        let at = player.position().as_secs_f32();
        player.stop();
        self.elapsed = at as u32;
        self.pending_seek = Some(self.elapsed);
        let broken = self.playing_song.as_ref().and_then(Song::broken);
        if broken.as_ref().is_some_and(|broken| broken.cut_short) {
            // The same copy would end here again: the song's own file it is.
            self.unconvertible.insert(track.key());
        } else if self.taken_up.is_some_and(|before| (at - before).abs() < NO_FURTHER) {
            let why = broken.map_or("The connection to the server was lost.".into(), |broken| broken.why);
            self.launch(Err(anyhow::anyhow!(why)), 0., cx);
            cx.notify();
            return;
        }
        log::warn!("the song broke off at {at} seconds; it is asked for again");
        self.track_over();
        self.taken_up = Some(at);
        self.generation += 1;
        self.playing = false;
        self.gapless_queued = false;
        self.lined_up = None;
        self.fetch_current(track, cx);
        cx.notify();
    }

    /// Housekeeping run ten times a second: the sleep timer, and moving from
    /// one track to the next (gapless, crossfade, or a plain start).
    fn transitions(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.ask_who_listens(window, cx);
        self.keep_along(window, cx);
        self.ask_for_groups(window, cx);
        self.keep_together(window, cx);
        self.follow_arrival(cx);
        self.follow_wait(cx);
        if self.starts_itself {
            self.start_by_itself(window, cx);
        }
        self.fade_to_sleep(cx);
        // The sleep timer runs on with no output too. A song that is on its way
        // starts first: it could not be paused, and would play on. One of
        // somebody who is listened along with can be called off.
        let ready = !self.loading || self.company.leads();
        if ready && self.sleep_at.is_some_and(|at| std::time::Instant::now() >= at) {
            if self.playing && self.own.sleep_finishes {
                // From here on as if the end of this track had been chosen.
                self.set_sleep(SLEEP_CHOICES.len() - 1, cx);
                return;
            }
            self.set_sleep(0, cx);
            if self.company.leads() || self.shares() || self.is_going() {
                self.fall_asleep(window, cx);
            }
            cx.notify();
            return;
        }
        if !self.tend_output(cx) {
            self.put_right();
            return;
        }
        let Some(player) = &self.player else { return };
        player.poll();
        if !self.playing || self.loading {
            self.put_right();
            return;
        }
        let Some(player) = &self.player else { return };

        // A gapless join happened: the lined-up track is now the one playing.
        if self.gapless_queued && player.loaded() <= 1 {
            self.gapless_queued = false;
            let song = self.lined_up.take();
            if self.stops_here() {
                // Asked for when it was too late to take that one out again.
                self.next_up = None;
                self.track_ended();
                self.next(true, window, cx);
                return;
            }
            if let Some(next) = self.next_up.take() {
                self.track_ended();
                self.go_on_to(next);
                self.begin_track(cx);
                // The queue may have changed around it since it was lined up.
                if let Some(player) = &self.player {
                    let gain = self.gain_here();
                    player.set_gains(gain, gain);
                }
                self.keep_hold(song);
                self.playing = true;
                self.track_started(Duration::ZERO, Duration::ZERO);
                self.plan_next(cx);
                self.publish_media();
                // Its source may have been switched off once it was lined up.
                self.drop_hidden_songs(window, cx);
            }
            return;
        }
        // How much of the track has been heard, and so whether it counts as played.
        let position = player.position();
        if let Some(what) = self.listening.as_mut().and_then(|listening| listening.reached(position)) {
            self.note_play();
            self.tell(what);
        }
        if self.sounds_at.is_some_and(|at| std::time::Instant::now() >= at)
            && let Some(what) = self.listening.as_ref().map(Listening::started)
        {
            self.tell(what);
        }
        self.put_right();
        let Some(player) = &self.player else { return };
        if player.broken_off() {
            self.take_up_again(cx);
            return;
        }
        if player.finished() {
            self.track_ended();
            self.next(true, window, cx);
            return;
        }

        // The next song of a group begins once everybody has it.
        if self.shares() {
            return;
        }
        let secs = self.current().map(|t| t.secs).unwrap_or(0) as f32;
        let Some(next) = self.next_up.filter(|_| secs > 0.) else { return };
        let playback = &self.settings.playback;
        // Time left on the clock, which runs faster or slower with the speed.
        let left = (secs - player.position().as_secs_f32()) / self.speed().max(0.25);
        let crossfade = playback.crossfade;
        let next_song = self.queue.get(next);
        let whole = self.own.albums_whole && self.current().zip(next_song).is_some_and(|(song, next)| order::follows_on(song, next));
        if crossfade > 0. && !whole {
            // Not on tracks too short to carry two fades.
            if left <= crossfade && secs > crossfade * 2.5 && self.is_ready(next) {
                self.track_ended();
                self.go_on_to(next);
                self.blend_next = Some(crossfade);
                self.start_current(window, cx);
            }
        } else if (playback.gapless || crossfade > 0.) && !self.gapless_queued && left <= 4. && self.is_ready(next) {
            let gain = self.gain_at(next);
            match self.ready_audio(next) {
                Some((Ok(audio), song)) => {
                    if let Some(player) = &self.player {
                        player.queue(audio, gain);
                        self.gapless_queued = true;
                        self.lined_up = song;
                    }
                }
                Some((Err(err), _)) => log::warn!("lining up the next track: {err:#}"),
                None => {}
            }
        }
    }

    /// Bring back the queue and position from the last run, paused.
    fn restore_session(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let session = config::load_session();
        // Tracks from sources that were removed or switched off since can't be played.
        self.restore_asked(&session.queue, session.position);
        let found = start::place_left(&session.queue, session.position, |track| self.may_play(&track.source_id));
        self.queue = session.queue.into_iter().filter(|t| self.may_play(&t.source_id)).map(Entry::from).collect();
        for track in &mut self.queue {
            track.cover = track.cover.take().filter(|path| path.exists());
        }
        self.position = found.unwrap_or(0);
        if found.is_none() {
            self.asked = 0;
        }
        let same_track = found.is_some() && session.elapsed > 0;
        self.elapsed = if same_track { session.elapsed } else { 0 };
        self.resume_at = same_track.then_some(session.elapsed);
        self.shuffle = session.shuffle;
        self.in_order = order::in_order(&self.queue, self.position, self.shuffle);
        self.note_heard();
        if let Some(volume) = session.volume {
            self.set_volume(volume, window, cx);
        }
        self.saved = self.session_mark(cx);
        self.update_scheme(cx);
        self.publish_media();
    }

    /// A cheap fingerprint of everything the session file records.
    fn session_mark(&self, cx: &App) -> (u64, usize, u32, bool, bool, u32) {
        let volume = (self.volume_to_remember(cx) * 100.).round() as u32;
        let (position, elapsed) = self.kept().map_or((self.position, self.elapsed), |own| (own.position, own.elapsed));
        // Position within the track is saved every five seconds.
        (self.queue_rev, position, elapsed / 5, self.shuffle, self.settings.playback.repeat != Repeat::Off, volume)
    }

    /// Write the session file if anything in it changed.
    fn save_session_if_changed(&mut self, cx: &App) {
        let mark = self.session_mark(cx);
        // With the sources unread the queue has lost its songs, for this time.
        let unread = self.files.leaves(kept::SOURCES) || self.files.leaves(kept::QUEUE);
        if mark == self.saved || unread {
            return;
        }
        self.saved = mark;
        // While somebody else chooses the songs, one's own are what comes back.
        let (position, elapsed) = self.kept().map_or((self.position, self.elapsed), |own| (own.position, own.elapsed));
        let session = config::Session {
            queue: self.own_queue().iter().map(|entry| entry.track.clone()).collect(),
            position,
            elapsed,
            shuffle: self.shuffle,
            repeat: self.settings.playback.repeat != Repeat::Off,
            volume: Some(self.volume_to_remember(cx)),
        };
        if let Err(err) = config::save_session(&session) {
            log::warn!("saving the session: {err:#}");
        }
        self.save_asked();
    }

    /// Tell the system which track is current and whether it is playing.
    fn publish_media(&mut self) {
        let position = match (&self.player, self.playing) {
            (Some(player), true) => player.position(),
            _ => Duration::from_secs(self.elapsed as u64),
        };
        let state = if self.queue.get(self.position).is_none() { None } else { Some(self.is_going()) };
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
            use media::Event;
            match event {
                Event::Play if !self.is_going() => self.toggle_play(window, cx),
                Event::Pause if self.company.leads() => {
                    self.pause_along(self.settings.playback.fade_on_pause, window, cx);
                }
                Event::Pause if self.is_going() => self.toggle_play(window, cx),
                Event::Toggle => self.toggle_play(window, cx),
                Event::Next => self.next(false, window, cx),
                Event::Previous => self.previous(window, cx),
                Event::Stop if self.company.leads() => self.leave_along(window, cx),
                Event::Stop if self.shares() => self.leave_group(window, cx),
                Event::Stop => {
                    self.stop();
                    self.publish_media();
                    cx.notify();
                }
                Event::SetPosition(position) => {
                    self.seek_by(position.0.as_secs_f32() - self.exact_position(), cx);
                }
                Event::SetVolume(volume) => {
                    self.muted = None;
                    self.set_volume(volume as f32, window, cx);
                }
                event => {
                    if let Some(by) = media::moves_by(&event, self.settings.playback.seek_step) {
                        self.seek_by(by, cx);
                    }
                }
            }
        }
    }

    fn toggle_play(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.toggle_play_with(self.settings.playback.fade_on_pause, window, cx);
    }

    /// Pause with no fade, which would be heard from the speakers when
    /// headphones come out. A song that is about to start does not.
    fn pause_at_once(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.company.leads() {
            self.pause_along(false, window, cx);
        } else if self.rest_together(window, cx) {
            // The others play on.
        } else if self.loading {
            self.stop();
            self.publish_media();
            cx.notify();
        } else if self.is_going() {
            self.toggle_play_with(false, window, cx);
        }
    }

    fn toggle_play_with(&mut self, fade: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.toggle_along(window, cx) {
            return;
        }
        if !self.playing && !self.loading && self.gone.is_none() {
            self.stir();
        }
        if !self.toggle_group(window, cx) {
            self.switch_sound(fade, window, cx);
        }
    }

    /// Pause what sounds, or play what does not.
    fn switch_sound(&mut self, fade: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.loading || self.current().is_none() {
            return;
        }
        let goes_on = !self.is_going();
        if self.playing {
            self.is_cut_off(cx);
        }
        if self.set_going(goes_on) {
            cx.notify();
            return;
        }
        let Some(player) = &self.player else { return };
        // Whether this pauses the track (true) or takes it up again (false).
        let mut paused = None;
        // Where the song is then, or comes to stand: that is what is told.
        let mut place = player.position();
        if self.playing {
            self.playing = false;
            paused = Some(true);
            if fade && self.sounds_at.is_none() && !player.waiting() {
                let secs = self.queue.get(self.position).map_or(0, |track| track.secs);
                place = fades::stands_at(place, fades::until_down(self.own.fade_secs), self.speed(), secs);
            }
            if fade {
                // Dip the level, then pause once it is down.
                player.fade_to(0., self.own.fade_secs);
                self.pauses += 1;
                let (pause, down) = (self.pauses, fades::until_down(self.own.fade_secs));
                cx.spawn(async move |this, cx| {
                    cx.background_executor().timer(down).await;
                    this.update(cx, |this, cx| {
                        // Played and paused again since, it has yet to get down.
                        if let (Some(player), false) = (&this.player, this.playing || this.pauses != pause) {
                            player.pause();
                            // Only now does the limiter rest, and no tick tells of it.
                            if this.audio_info_open {
                                cx.notify();
                            }
                        }
                    })
                    .ok();
                })
                .detach();
            } else {
                player.pause();
            }
        } else if self.is_left_off() {
            self.take_up(cx);
        } else if player.finished() {
            // Nothing loaded: fresh from a launch (resume where it was), or
            // stopped at the end of the queue (start over), unless the seek
            // bar was put somewhere since.
            self.resuming = true;
            self.start_current(window, cx);
        } else {
            player.resume();
            player.fade_to(1., if fade { self.own.fade_secs } else { 0.01 });
            self.playing = true;
            paused = Some(false);
        }
        let what = paused.zip(self.listening.as_mut()).map(|(paused, listening)| {
            listening.moved_to(place);
            listening.paused(paused)
        });
        if let Some(what) = what {
            self.tell(what);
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
        if self.company.leads() {
            if auto {
                self.song_over_along(cx);
            }
            return;
        }
        if !auto {
            self.stir();
        }
        if self.shares() {
            if auto {
                self.song_over_together(cx);
            } else {
                self.ask_group(cx, |group, now| group.next(now));
            }
            return;
        }
        // An automatic move uses the plan made when the track started.
        let target = if auto { self.next_up.take().or_else(|| self.what_follows()) } else { self.pick_next(false) };
        let Some(target) = target else {
            if !self.queue.is_empty() {
                // End of the queue, or asked to stop here: stay on this track.
                self.stop();
                self.stop_after = false;
                if std::mem::take(&mut self.sleep_after_track) {
                    self.sleep_choice = 0;
                }
                self.publish_media();
                cx.notify();
            }
            return;
        };
        self.go_on_to(target);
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
                let effects = &mut this.settings.playback.effects;
                // Whoever moves a band wants to hear it.
                effects.eq_on |= effects.eq[band] != gain;
                effects.eq[band] = gain;
                this.playback_changed(released, cx);
            }));
        }
        watching.push(cx.subscribe(&self.preamp_slider, |this, _, event: &SliderEvent, cx| {
            let (gain, released) = value(event);
            this.settings.playback.effects.preamp = gain;
            this.playback_changed(released, cx);
        }));
        watching.push(cx.subscribe(&self.levelling_preamp_slider, |this, _, event: &SliderEvent, cx| {
            let (db, released) = value(event);
            this.settings.playback.levelling_preamp = db;
            this.playback_changed(released, cx);
        }));
        watching.push(cx.subscribe(&self.unlevelled_slider, |this, _, event: &SliderEvent, cx| {
            let (db, released) = value(event);
            this.settings.playback.unlevelled_gain = db;
            this.playback_changed(released, cx);
        }));
        watching.push(cx.subscribe(&self.cutoff_slider, |this, _, event: &SliderEvent, cx| {
            let (percent, released) = value(event);
            // Every new cutoff makes the player build a new filter, so only the
            // one it is let go at is set.
            if released {
                this.cutoff_dragged = None;
                this.settings.playback.effects.resampling.cutoff = Some(percent / 100.);
                this.playback_changed(true, cx);
            } else {
                this.cutoff_dragged = Some(percent);
                cx.notify();
            }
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
        watching.push(cx.subscribe(&self.streaming_slider, |this, _, event: &SliderEvent, cx| {
            let (place, released) = value(event);
            let last = STREAMING_BITRATES.len() - 1;
            this.settings.streaming_bitrate = STREAMING_BITRATES[(place.round().max(0.) as usize).min(last)];
            // The number follows the thumb; the songs follow once it is let go.
            if released {
                this.streaming_changed(cx);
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
        watching.push(cx.subscribe(&self.lyric_delay_slider, |this, _, event: &SliderEvent, cx| {
            let (delay, released) = value(event);
            this.time_lyrics(LyricsTiming { delay, ..this.lyric_timing }, released, cx);
        }));
        watching.push(cx.subscribe(&self.lyric_speed_slider, |this, _, event: &SliderEvent, cx| {
            let (speed, released) = value(event);
            this.time_lyrics(LyricsTiming { speed, ..this.lyric_timing }, released, cx);
        }));
        watching.push(cx.subscribe(&self.every_lyric_slider, |this, _, event: &SliderEvent, cx| {
            let (delay, released) = value(event);
            this.delay_all_lyrics(delay, released, cx);
        }));
        self._subscriptions.extend(watching);
    }

    /// Apply the Playback settings to the sound; `save` also writes them to disk.
    fn playback_changed(&mut self, save: bool, cx: &mut Context<Self>) {
        // A reset can be undone only until something else is set.
        self.playback_undo = None;
        if let Some(player) = &self.player {
            player.set_effects(&self.settings.playback.effects);
        }
        self.apply_speed();
        self.set_gains();
        self.set_cuts();
        if save {
            self.save_settings();
            self.note_output();
        }
        cx.notify();
    }

    /// Put every setting of the Playback tab back to how it came or, right
    /// after that, back to how it was. The equaliser has a tab of its own.
    fn reset_playback(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let before = (self.settings.playback.clone(), self.own.clone());
        let (now, undo) = match self.playback_undo.take() {
            Some(kept) => (kept, None),
            None => (Default::default(), Some(before.clone())),
        };
        self.settings.playback = equal::with_equaliser_of(now.0, &before.0);
        self.own = before.1.with_playback_of(&now.1);
        self.save_own();
        // The sliders keep their own place and say nothing when moved from here.
        let playback = &self.settings.playback;
        let cutoff = playback.effects.resampling.cutoff.map_or(CUTOFF_RESTING, |cutoff| cutoff * 100.);
        let singles = [
            (&self.levelling_preamp_slider, playback.levelling_preamp),
            (&self.unlevelled_slider, playback.unlevelled_gain),
            (&self.cutoff_slider, cutoff),
            (&self.balance_slider, playback.effects.balance),
            (&self.crossfade_slider, playback.crossfade),
            (&self.fade_slider, self.own.fade_secs),
            (&self.speed_slider, playback.speed),
            (&self.key_slider, playback.semitones),
        ];
        for (slider, value) in singles {
            slider.update(cx, |slider, cx| slider.set_value(value, window, cx));
        }
        self.cutoff_dragged = None;
        self.playback_changed(true, cx);
        self.playback_undo = undo;
        self.plan_next(cx);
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
    fn playback_settings(&self, p: Palette, cx: &mut Context<Self>) -> Vec<SettingsCard> {
        let playback = &self.settings.playback;
        let effects = &playback.effects;
        let card = |title: &'static str| SettingsCard::new("Playback", title);
        let signed = |db: f32| if db > 0.05 { format!("+{db:.1} dB") } else { format!("{db:.1} dB") };
        let toggle = |id: &'static str, on: bool, set: fn(&mut Self, bool), cx: &mut Context<Self>| {
            Switch::new(id).checked(on).on_click(cx.listener(move |this, on: &bool, _, cx| {
                set(this, *on);
                this.playback_changed(true, cx);
                this.plan_next(cx);
            }))
        };
        let own_toggle = |id: &'static str, on: bool, set: fn(&mut Own, bool), cx: &mut Context<Self>| {
            Switch::new(id).checked(on).on_click(cx.listener(move |this, on: &bool, _, cx| {
                set(&mut this.own, *on);
                this.playback_undo = None;
                this.save_own();
                this.plan_next(cx);
                cx.notify();
            }))
        };

        // ---- Volume levelling
        let level_row = |label: &'static str, detail: &'static str, db: f32, slider: &Entity<SliderState>| {
            let off = playback.levelling == Levelling::Off;
            setting_row(
                label,
                detail,
                h_flex()
                    .gap_3()
                    .items_center()
                    // A disabled slider keeps its look, so the control is dimmed here.
                    .when(off, |row| row.opacity(0.5))
                    .child(div().w(px(72.)).text_sm().text_right().child(signed(db)))
                    .child(div().w(px(220.)).child(Slider::new(slider).accessibility_label(label).disabled(off))),
                p,
            )
        };
        let levelling = card("Volume levelling")
            .child(setting_row(
                "Levelling",
                "Evens out loudness using ReplayGain data. Track makes every song equally loud; \
                 Album keeps an album's own quiet and loud songs.",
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
            )
            .also("normalise"))
            .children((playback.levelling == Levelling::Album).then(|| {
                setting_row(
                    "Albums only when played in order",
                    "Shuffled songs, and single ones from an album, are levelled by themselves.",
                    toggle(
                        "album-in-order",
                        playback.album_in_order_only,
                        |this, on| this.settings.playback.album_in_order_only = on,
                        cx,
                    ),
                    p,
                )
                .also("shuffle mixed playlist levelling")
            }))
            .child(level_row(
                "Pre-amp",
                "Added to every song that has ReplayGain data. Raise it if levelled music is too quiet.",
                playback.levelling_preamp,
                &self.levelling_preamp_slider,
            ))
            .child(level_row(
                "Songs without ReplayGain",
                "The level for songs that carry no data, so they do not jump out as louder than the rest.",
                playback.unlevelled_gain,
                &self.unlevelled_slider,
            ));

        // ---- Resampling
        let cutoff = effects.resampling.cutoff;
        let cutoff_shown = self.cutoff_dragged.or(cutoff.map(|cutoff| cutoff * 100.));
        let resampling = card("Resampling")
            .child(setting_row(
                "Quality",
                "Used when a song's sample rate is not the output's. Best takes a little more of the processor.",
                segmented(
                    "resampler-quality",
                    &["Fast", "High", "Best"],
                    match effects.resampling.quality {
                        Quality::Fast => 0,
                        Quality::High => 1,
                        Quality::Best => 2,
                    },
                    cx.listener(|this, picked: &Vec<usize>, _, cx| {
                        this.settings.playback.effects.resampling.quality = match picked.first() {
                            Some(0) => Quality::Fast,
                            Some(2) => Quality::Best,
                            _ => Quality::High,
                        };
                        this.playback_changed(true, cx);
                    }),
                ),
                p,
            ))
            .child(setting_row(
                "Cutoff",
                "How much of the top of the range is kept before the filter closes. Automatic suits nearly everything.",
                h_flex()
                    .gap_3()
                    .items_center()
                    .child(div().w(px(72.)).text_sm().text_right().child(match cutoff_shown {
                        Some(percent) => format!("{percent:.0}%"),
                        None => "Automatic".to_string(),
                    }))
                    .child(div().w(px(220.)).child(Slider::new(&self.cutoff_slider).accessibility_label("Cutoff")))
                    .child(
                        Button::new("cutoff-reset")
                            .ghost()
                            .rounded(ButtonRounded::Size(px(20.)))
                            .label("Reset")
                            .disabled(cutoff.is_none())
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.settings.playback.effects.resampling.cutoff = None;
                                this.cutoff_slider
                                    .update(cx, |slider, cx| slider.set_value(CUTOFF_RESTING, window, cx));
                                this.playback_changed(true, cx);
                            })),
                    ),
                p,
            ));

        // ---- Surround songs
        let surround = card("Surround songs")
            .child(setting_row(
                "Mix level",
                "How far songs with more than two channels are turned down for stereo. Safe never goes over full \
                 volume; the others lean on the limiter.",
                segmented(
                    "mix-level",
                    &["Safe", "Louder", "Loudest"],
                    match effects.surround.level {
                        MixLevel::Safe => 0,
                        MixLevel::Louder => 1,
                        MixLevel::Loudest => 2,
                    },
                    cx.listener(|this, picked: &Vec<usize>, _, cx| {
                        this.settings.playback.effects.surround.level = match picked.first() {
                            Some(1) => MixLevel::Louder,
                            Some(2) => MixLevel::Loudest,
                            _ => MixLevel::Safe,
                        };
                        this.playback_changed(true, cx);
                    }),
                ),
                p,
            ))
            .child(setting_row(
                "Subwoofer channel",
                "Add the LFE channel (the .1 of 5.1) to the mix. Most music has its bass in the main channels as well.",
                toggle("surround-lfe", effects.surround.lfe, |this, on| this.settings.playback.effects.surround.lfe = on, cx),
                p,
            ));

        // ---- Sound
        let sound = card("Sound")
            .child(setting_row(
                "Speed",
                "Slower or faster playback.",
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
            .child(
                setting_row(
                    "Keep the pitch",
                    "Voices stay as high as they are at any speed. Off, they go up and down with it, as on a tape.",
                    toggle("keep-pitch", playback.keep_pitch, |this, on| this.settings.playback.keep_pitch = on, cx),
                    p,
                )
                .also("speed tempo key nightcore slowed"),
            )
            .child(self.key_row(p, cx))
            .child(self.tone_row(Tone::Bass, p))
            .child(self.tone_row(Tone::Treble, p))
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
            .child(self.tone_row(Tone::Width, p))
            .child(self.crossfeed_row(p, cx))
            .child(setting_row(
                "Mono",
                "Play both channels as one, for a single speaker or one earbud.",
                toggle("mono", effects.mono, |this, on| this.settings.playback.effects.mono = on, cx),
                p,
            ))
            // Only where it is known which output is used.
            .children(self.equaliser.place.as_ref().map(|_| {
                setting_row(
                    "Pause when headphones come out",
                    "So that music does not carry on through the speakers.",
                    own_toggle("unplug-pauses", self.own.unplug_pauses, |own, on| own.unplug_pauses = on, cx),
                    p,
                )
                .also("unplug bluetooth disconnect")
            }));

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
                "Keep albums whole",
                "With crossfade on, songs that follow each other on an album are joined and not blended.",
                own_toggle("albums-whole", self.own.albums_whole, |own, on| own.albums_whole = on, cx),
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
            ))
            .children(self.fade_rows(p, cx));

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
                "Go on when the queue ends",
                "Play other songs from your library instead of stopping.",
                own_toggle("goes-on", self.own.goes_on, |own, on| own.goes_on = on, cx),
                p,
            )
            .also("autoplay endless radio"))
            .child(setting_row(
                "Shuffle plays every song once",
                "No song comes again until all others in the queue have been on. Otherwise chance may pick it at any time.",
                own_toggle("shuffle-once", self.own.shuffle_once, |own, on| own.shuffle_once = on, cx),
                p,
            )
            .also("random repeat twice"))
            .child(setting_row(
                "Previous starts the song again",
                "Once it has played for a few seconds. A second press goes back.",
                own_toggle("previous-restarts", self.own.previous_restarts, |own, on| own.previous_restarts = on, cx),
                p,
            )
            .also("back restart"))
            .child(setting_row(
                "Clicking a song",
                "What becomes of the song, and of the list it is in.",
                choices(
                    "tap-plays",
                    &CLICK_PLAYS,
                    self.own.tap_plays,
                    true,
                    cx.listener(|this, plays: &TapPlays, _, cx| {
                        this.own.tap_plays = *plays;
                        this.playback_undo = None;
                        this.save_own();
                        cx.notify();
                    }),
                ),
                p,
            )
            .also(&format!("tapping {}", CLICK_PLAYS.map(|(_, name)| name).join(" "))))
            .child(setting_row(
                "Play when sympHH starts",
                "Go on with the song from last time.",
                own_toggle("plays-on-start", self.own.plays_on_start, |own, on| own.plays_on_start = on, cx),
                p,
            )
            .also("opens autoplay resume"))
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
                        &SLEEP_CHOICES,
                        self.sleep_choice,
                        cx.listener(|this, picked: &Vec<usize>, _, cx| {
                            this.dusk.begin_anew();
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
            )
            .also(&SLEEP_CHOICES.join(" ")))
            .child(setting_row(
                "Finish the song first",
                "When the sleep timer runs out, let the playing song end before pausing.",
                own_toggle("sleep-finishes", self.own.sleep_finishes, |own, on| own.sleep_finishes = on, cx),
                p,
            ))
            .child(setting_row(
                "Fade out to sleep",
                "The music gets quieter before the timer ends.",
                choices(
                    "sleep-fade",
                    &SLEEP_FADES,
                    self.own.sleep_fade,
                    true,
                    cx.listener(|this, secs: &u32, _, cx| {
                        this.own.sleep_fade = *secs;
                        this.playback_undo = None;
                        this.save_own();
                        cx.notify();
                    }),
                ),
                p,
            )
            .also("sleep timer seconds minutes"))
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

        // ---- Reset
        let undo = self.playback_undo.is_some();
        let untouched = *playback == equal::with_equaliser_of(Playback::default(), playback)
            && self.own == self.own.with_playback_of(&Own::default());
        let reset = SettingsCard::untitled("Playback").child(setting_row(
            "Reset playback settings",
            if undo {
                "Everything on this tab is back to how it came. Undo brings back what you had."
            } else {
                "Puts everything on this tab back to how it came. The equaliser stays as it is."
            },
            Button::new("playback-reset")
                .outline()
                .rounded(ButtonRounded::Size(px(20.)))
                .label(if undo { "Undo" } else { "Reset" })
                .disabled(!undo && untouched)
                .on_click(cx.listener(|this, _, window, cx| this.reset_playback(window, cx))),
            p,
        ));

        vec![levelling, resampling, surround, sound, transitions, queue, reset]
    }

    /// Off, then all, then one.
    fn cycle_repeat(&mut self, cx: &mut Context<Self>) {
        if self.company.leads() || self.ask_group(cx, |group, _| group.cycle_repeat()) {
            return;
        }
        self.settings.playback.repeat = match self.settings.playback.repeat {
            Repeat::Off => Repeat::All,
            Repeat::All => Repeat::One,
            Repeat::One => Repeat::Off,
        };
        self.playback_undo = None;
        self.save_settings();
        self.plan_next(cx);
        cx.notify();
    }

    fn toggle_shuffle(&mut self, cx: &mut Context<Self>) {
        if self.company.leads() || self.ask_group(cx, |group, _| group.toggle_shuffle()) {
            return;
        }
        self.shuffle = !self.shuffle;
        self.in_order = order::in_order(&self.queue, self.position, self.shuffle);
        // Shuffle begins anew each time, with the song that is on.
        self.heard = Heard::default();
        self.note_heard();
        self.plan_next(cx);
        self.set_gains();
        cx.notify();
    }

    fn previous(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.queue.is_empty() || self.company.leads() {
            return;
        }
        self.stir();
        let restart = order::starts_over(self.elapsed, self.own.previous_restarts);
        if self.ask_group(cx, |group, now| group.previous(restart, now)) {
            return;
        }
        let back = order::before(self.queue.len(), self.position, self.elapsed, self.own.previous_restarts);
        // Under shuffle the song above in the queue is not the one that was on.
        let back = match self.shuffle && !restart {
            true => self.heard.go_back(&order::ids(&self.queue)).unwrap_or(self.position),
            false => back,
        };
        self.jump_to(back);
        self.start_current(window, cx);
    }

    /// The songs that are about to be played are to come as they are listed. A
    /// group has a shuffle of its own, and one's own stays as it is.
    fn in_their_order(&mut self) {
        self.shuffle &= self.shares();
    }

    /// Mix a set of tracks once and play them in that order. The shuffle mode
    /// is left off: it would pick another track each time, whatever the queue
    /// shows as next.
    fn shuffle_all(&mut self, tracks: Vec<usize>, window: &mut Window, cx: &mut Context<Self>) {
        if tracks.is_empty() {
            return;
        }
        self.in_their_order();
        let tracks = mixed(tracks, |below| self.random(below));
        self.play(tracks, 0, window, cx);
    }

    /// Queue every track of a set that isn't in the queue yet, keeping what
    /// is playing: right after the current track, or at the end.
    fn enqueue_rest(&mut self, tracks: Vec<usize>, next: bool, window: &mut Window, cx: &mut Context<Self>) {
        let queued: std::collections::HashSet<TrackKey> = self.own_queue().iter().map(|track| track.key()).collect();
        let rest = tracks.into_iter().filter(|&i| !queued.contains(&self.library.tracks[i].key())).collect();
        self.enqueue(rest, next, window, cx);
    }

    /// Jump forwards or backwards in the playing track.
    fn seek_by(&mut self, delta: f32, cx: &mut Context<Self>) {
        let secs = self.current().map(|t| t.secs).unwrap_or(0);
        if secs == 0 || self.company.leads() {
            return;
        }
        let to = |from: f32| Duration::from_secs_f32((from + delta).clamp(0., secs as f32 - 1.).max(0.));
        if self.shares() {
            let on = self.player.as_ref().filter(|player| !self.loading && !player.finished());
            if let Some(target) = on.map(|player| to(player.position().as_secs_f32())) {
                self.ask_group(cx, |group, _| group.seek(target));
            }
            return;
        }
        if self.is_cut_off(cx) {
            self.put_at(to(self.elapsed as f32).as_secs() as u32);
            self.publish_media();
            cx.notify();
            return;
        }
        let Some(player) = &self.player else { return };
        if self.loading || player.finished() {
            return;
        }
        let target = to(player.position().as_secs_f32());
        match self.seek_to(target) {
            Ok(()) => {
                self.elapsed = target.as_secs() as u32;
                if let Some(listening) = &mut self.listening {
                    listening.moved_to(target);
                }
            }
            Err(_) if self.is_silenced(cx) => {}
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
        if self.company.leads() || self.shares() {
            return;
        }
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
        if self.view == View::Player {
            self.step_back(window, cx);
        } else {
            self.go(View::Player, window, cx);
        }
    }

    /// Put this beside the player on the now-playing page, or nothing.
    fn show_panel(&mut self, panel: PlayerPanel, window: &mut Window, cx: &mut Context<Self>) {
        // The field for the queue's name goes with the queue, and the
        // keyboard must not stay in it.
        self.stop_asking(window, cx);
        if matches!(panel, PlayerPanel::Queue | PlayerPanel::Lyrics) {
            self.last_panel = panel;
        }
        self.close_lyric_timing(cx);
        self.settings.player_panel = panel;
        self.save_settings();
        cx.notify();
    }

    /// Open the visualiser over the whole window, and go fullscreen unless
    /// that is not wanted.
    fn open_visualizer(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.current().is_none() {
            self.notice = Some("Play something to see the visualiser.".into());
            cx.notify();
            return;
        }
        self.close_lyric_timing(cx);
        self.stop_asking(window, cx);
        self.audio_info_open = false;
        self.visualizer_open = true;
        self.visual_lyric_at = None;
        self.visual_ring_at = across(self.settings.visual_layout.ring);
        // Where the drawing stands is settled as the first frames are drawn.
        self.visual_lyric_room = Default::default();
        self.visual_ring_alone = 0.;
        self.visual_opened = std::time::Instant::now();
        self.mode_animates = false;
        // What it covers isn't drawn, so the keyboard can't stay with it.
        self.focus.focus(window, cx);
        self.show_visual_controls(cx);
        if self.own.visual_fullscreen && !window.is_fullscreen() {
            window.toggle_fullscreen();
        }
        cx.notify();
    }

    /// For this long after the visualiser opens its drawing goes straight to
    /// where it belongs, while the window is still growing to the full screen.
    const VISUAL_SETTLES: Duration = Duration::from_millis(400);

    /// Show the visualiser's controls, and hide them again after a while.
    fn show_visual_controls(&mut self, cx: &mut Context<Self>) {
        let Some(stay) = visual::controls_stay(self.own.visual_hides_after, self.visual_locked) else {
            cx.notify();
            return;
        };
        let now = std::time::Instant::now();
        // Already freshly shown: nothing to do (pointer moves arrive in bursts).
        let left = self.visual_controls_until.saturating_duration_since(now);
        if left <= stay && left + Duration::from_millis(300) > stay {
            return;
        }
        self.visual_controls_until = now + stay;
        cx.notify();
        // Redraw once the time is up, in case nothing else is animating.
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(stay + Duration::from_millis(50)).await;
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

    /// Escape: close what lies over the page, or else go back a page.
    fn go_back(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.show_shortcuts {
            self.show_shortcuts = false;
            cx.notify();
            return;
        }
        if std::mem::take(&mut self.company.open) || std::mem::take(&mut self.picking_source) {
            cx.notify();
            return;
        }
        if self.adding.take().is_some() || self.company.doubt.take().is_some() {
            self.focus.focus(window, cx);
            cx.notify();
            return;
        }
        if self.stop_asking(window, cx) {
            return;
        }
        if self.close_finder(window, cx) || (self.on_settings(cx) && self.leave_equaliser_field(window, cx)) {
            return;
        }
        let on_player = self.view == View::Player && self.search.read(cx).value().trim().is_empty();
        if on_player && std::mem::take(&mut self.audio_info_open) {
            cx.notify();
            return;
        }
        if timing_on_screen(self.timing_open, on_player, self.visualizer_open, self.settings.player_panel) {
            self.close_lyric_timing(cx);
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
        if self.on_settings(cx) && self.end_settings_search(window, cx) {
            cx.notify();
            return;
        }
        if self.end_search(window, cx) {
            return;
        }
        self.step_back(window, cx);
    }

    /// Back to where the open page was reached from: that page, with what
    /// was searched for there, scrolled as it was.
    fn step_back(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(place) = self.trail.back(&self.view) {
            self.end_settings_search(window, cx);
            self.show(place, window, cx);
        }
    }

    /// Where the user is now, for the way back to it.
    fn place(&self, cx: &App) -> Place {
        Place {
            view: self.view.clone(),
            query: self.search.read(cx).value().to_string(),
            page: self.page_scroll.offset(),
            recent: self.recent_scroll.offset(),
            results: self.results.list.logical_scroll_top(),
            whole: self.results.whole,
        }
    }

    /// What the button that leads back says: where it leads.
    fn back_label(&self) -> SharedString {
        let Some(place) = self.trail.before(&self.view) else { return "Back".into() };
        if place.searching() {
            return "Search".into();
        }
        let name = match &place.view {
            View::Home => "Home".to_string(),
            View::Tracks => "Tracks".to_string(),
            View::Albums => "Albums".to_string(),
            View::Artists => "Artists".to_string(),
            View::Playlists => "Playlists".to_string(),
            View::Sources => "Sources".to_string(),
            View::Settings => "Settings".to_string(),
            View::Player => "Now playing".to_string(),
            View::Liked => "Liked songs".to_string(),
            View::Album { title, .. } => title.clone(),
            View::Artist(name) => name.clone(),
            View::Playlist(id) => {
                self.playlist(id).map_or_else(|| "Playlist".to_string(), |list| list.name.clone())
            }
            View::ServerPlaylist { source, id } => {
                let list = self.server_playlists.get(source).and_then(|kept| kept.lists.iter().find(|l| l.id == *id));
                list.map_or_else(|| "Playlist".to_string(), |list| list.name.clone())
            }
        };
        shortened(&name, 32).into()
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
        row.context_menu(move |menu, _, cx| {
            let playlists = playlists_to_offer(&shell, cx);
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
        row.context_menu(move |menu, _, cx| {
            let playlists = playlists_to_offer(&shell, cx);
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
        row.context_menu(move |menu, _, cx| {
            let playlists = playlists_to_offer(&shell, cx);
            menu.item(menu_item(&shell, "Play all", play_clicked(&clicked)))
                .item(menu_item(&shell, "Add to queue", {
                    let clicked = clicked.clone();
                    Rc::new(move |this, w, cx| this.enqueue(clicked(this), false, w, cx))
                }))
                .separator()
                .map(|menu| playlist_items(menu, &shell, &playlists, None, clicked.clone()))
        })
        .into_any_element()
    }

    /// The pages of a song's album and of its artist, where the library has
    /// them: it has neither for a song of a source that is not shown.
    fn pages_of(&self, track: &Track) -> (Option<View>, Option<View>) {
        let there = |view: View| in_library(&self.library, &view).then_some(view);
        let album = View::Album { artist: track.album_artist.clone(), title: track.album.clone() };
        (there(album), there(View::Artist(track.album_artist.clone())))
    }

    /// Right-click menu for a track in the queue.
    fn queue_menu(&self, row: Stateful<Div>, n: usize, cx: &mut Context<Self>) -> AnyElement {
        let shell = cx.weak_entity();
        let track = &self.queue[n];
        let (current, id) = (n == self.position, track.id);
        let (album, artist) = self.pages_of(track);
        row.context_menu(move |menu, _, _| {
            let (album, artist) = (album.clone(), artist.clone());
            let menu = if current {
                menu
            } else {
                menu.item(menu_item(&shell, "Play next", Rc::new(move |this, _, cx| this.queue_next(id, cx))))
                    .item(menu_item(
                        &shell,
                        "Move to the end",
                        Rc::new(move |this, _, cx| this.move_queued(id, this.queue.len().saturating_sub(1), cx)),
                    ))
                    .item(menu_item(
                        &shell,
                        "Remove from queue",
                        Rc::new(move |this, _, cx| this.remove_queued(id, cx)),
                    ))
                    .when(album.is_some() || artist.is_some(), |menu| menu.separator())
            };
            let go_to = |label: &'static str, view: View| {
                menu_item(&shell, label, Rc::new(move |this, w, cx| this.go(view.clone(), w, cx)))
            };
            menu.when_some(album, |menu, album| menu.item(go_to("Go to album", album)))
                .when_some(artist, |menu, artist| menu.item(go_to("Go to artist", artist)))
        })
        .into_any_element()
    }

    /// Where on a seek bar (0..1) the pointer is.
    fn seek_fraction(bounds: Bounds<Pixels>, x: Pixels) -> Option<f32> {
        (bounds.size.width > px(0.)).then(|| ((x - bounds.origin.x) / bounds.size.width).clamp(0., 1.))
    }

    /// Start or continue dragging a seek bar. Nothing is sought until release.
    fn scrub_to(&mut self, bounds: Bounds<Pixels>, x: Pixels, cx: &mut Context<Self>) {
        let secs = self.current().map(|t| t.secs).unwrap_or(0);
        if secs == 0 || self.loading || self.company.leads() {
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
        let target = Duration::from_secs_f32(fraction * secs as f32);
        if self.shares() {
            if secs > 0 && !self.loading {
                // Not the very end, from which the group would go on at once.
                let target = target.min(Duration::from_secs(u64::from(secs).saturating_sub(1)));
                self.elapsed = target.as_secs() as u32;
                self.ask_group(cx, |group, _| group.seek(target));
            }
            cx.notify();
            return;
        }
        if self.is_cut_off(cx) {
            self.put_at(target.as_secs() as u32);
        } else if let (Some(player), true) = (&self.player, secs > 0 && !self.loading) {
            if player.finished() {
                // Nothing is loaded to seek in: Play takes the song up from
                // here. Not a song that has only just run out, which the next
                // tick moves on from.
                if !self.playing {
                    self.put_at(target.as_secs() as u32);
                }
            } else {
                match self.seek_to(target) {
                    Ok(()) => {
                        self.elapsed = target.as_secs() as u32;
                        if let Some(listening) = &mut self.listening {
                            listening.moved_to(target);
                        }
                    }
                    Err(_) if self.is_silenced(cx) => {}
                    Err(err) => self.notice = Some(format!("{err:#}")),
                }
            }
        }
        self.publish_media();
        cx.notify();
    }

    fn tick(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.remember_window(window);
        self.save_session_if_changed(cx);
        self.forget_taken(cx);
        self.try_sources_again(cx);
        if self.told.elapsed() >= STILL_PLAYING_EVERY {
            let jellyfin = self.listening.as_ref().filter(|l| matches!(l.track.locator, Locator::Jellyfin(_)));
            if let Some(what) = jellyfin.map(|listening| listening.still(!self.playing)) {
                self.tell(what);
            }
        }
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
        // And what the Audio info panel tells of the sound.
        if self.audio_info_open {
            cx.notify();
        }
    }

    // ---- Chrome --------------------------------------------------------

    /// Ask the artist's server what it knows about them, unless that was done.
    /// The first shown source that lists them under this name is asked; an
    /// artist that none lists, as one from a folder, is never asked about.
    fn ask_biography(&mut self, name: &str, cx: &mut Context<Self>) {
        if !self.biographies.wanted(name) {
            return;
        }
        let lists_them = self.shown_sources().find_map(|source| {
            let listed = self.artist_pictures.get(&source.id)?;
            Some((source.clone(), sources::biography::listed_id(listed, name)?.to_string()))
        });
        let Some((source, id)) = lists_them else { return };
        self.biographies.asked(name, &source.id);
        let name = name.to_string();
        let from = source.id.clone();
        let asking = cx.background_executor().spawn(async move { sources::biography(&source, &id) });
        cx.spawn(async move |this, cx| {
            let answer = asking.await;
            this.update(cx, |this, cx| {
                if let Err(err) = &answer {
                    log::warn!("biography of {name}: {err:#}");
                }
                this.biographies.answered(&name, &from, answer.map_err(|err| format!("{err:#}")));
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// See to it that the banner of the page that is open is made from its
    /// picture as it is now, in the theme as it is now: an artist's own
    /// picture on their page, the featured album's cover on Home.
    fn tend_banners(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (of_artist, picture) = match &self.view {
            View::Artist(name) => {
                (true, self.library.artists.iter().find(|artist| artist.name == *name).and_then(|a| a.picture.clone()))
            }
            View::Home => (false, self.featured().and_then(|album| self.library.albums[album].cover.clone())),
            _ => return,
        };
        let mood = Mood { dark: Theme::global(cx).is_dark(), grey: self.settings.color_style == ColorStyle::Mono };
        let wanted = picture.filter(|_| crate::artist::banner_in_colour(self.settings.theme)).map(|path| (path, mood));
        let slot: fn(&mut Self) -> &mut PageBackdrop =
            if of_artist { |shell| &mut shell.artist_banner } else { |shell| &mut shell.home_banner };
        if slot(self).key == wanted {
            return;
        }
        slot(self).key = wanted.clone();
        self.set_backdrop(slot, None, window, cx);
        let Some((path, mood)) = wanted.clone() else { return };
        let made = cx
            .background_executor()
            .spawn(async move { backdrop::make_lit(&path, mood, backdrop::BANNER_BRIGHTEST) });
        cx.spawn_in(window, async move |this, cx| {
            let made = made.await;
            this.update_in(cx, |this, window, cx| {
                // Skip if the page has gone on to another picture meanwhile.
                if slot(this).key == wanted {
                    this.set_backdrop(slot, made, window, cx);
                }
            })
            .ok();
        })
        .detach();
    }

    fn set_backdrop(
        &mut self,
        slot: fn(&mut Self) -> &mut PageBackdrop,
        picture: Option<Arc<RenderImage>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let backdrop = slot(self);
        if backdrop.picture.is_none() && picture.is_none() {
            return;
        }
        let before = std::mem::replace(&mut backdrop.picture, picture);
        backdrop.made += 1;
        backdrop.since = std::time::Instant::now();
        if let Some(before) = before {
            cx.drop_image(before, Some(window));
        }
        cx.notify();
    }

    /// The album Home's banner shows, if the banner is on and there is one.
    fn featured(&self) -> Option<usize> {
        use crate::home::{Section, arranged};
        let on = arranged(&self.settings.home).iter().any(|(section, on)| *section == Section::Featured && *on);
        let album = *self.home_featured.get(self.home_at % self.home_featured.len().max(1))?;
        (on && album < self.library.shown_albums).then_some(album)
    }

    /// Pick anew what Home's banner or one of its random rows shows. The
    /// row starts again from its left end.
    fn deal(&mut self, section: crate::home::Section) {
        use crate::home::{Section, picks};
        match section {
            Section::Featured => {
                // The banner wants albums that have a cover, if there are any.
                let albums = self.library.shown_albums;
                let covered: Vec<usize> =
                    (0..albums).filter(|&album| self.library.albums[album].cover.is_some()).collect();
                let wanted = if covered.is_empty() { (0..albums).collect() } else { covered };
                let picked = picks(wanted.len(), 3, |below| self.random(below));
                self.home_featured = picked.into_iter().map(|pick| wanted[pick]).collect();
                self.home_at = 0;
            }
            Section::Explore => {
                let albums = self.library.shown_albums;
                self.home_explore = picks(albums, 12, |below| self.random(below));
            }
            Section::Artists => {
                let artists = self.library.artists.len();
                self.home_artists = picks(artists, 12, |below| self.random(below));
            }
            _ => {}
        }
        if let Some(row) = self.home_rows.get(&section) {
            row.set_offset(point(px(0.), px(0.)));
        }
    }

    /// Change the order of Home's sections, or which are shown, and keep it.
    fn arrange_home(
        &mut self,
        change: impl FnOnce(&[(crate::home::Section, bool)]) -> Vec<(crate::home::Section, bool)>,
        cx: &mut Context<Self>,
    ) {
        let sections = crate::home::arranged(&self.settings.home);
        self.settings.home = crate::home::saved(&change(&sections));
        self.save_settings();
        cx.notify();
    }

    /// Open a page. Where the user was is kept, so Back leads there again.
    fn go(&mut self, view: View, window: &mut Window, cx: &mut Context<Self>) {
        // First, so that the way back to Settings leads to the page as it is.
        self.end_settings_search(window, cx);
        let place = self.trail.leave(self.place(cx), view);
        self.show(place, window, cx);
    }

    fn show(&mut self, place: Place, window: &mut Window, cx: &mut Context<Self>) {
        // These belong to the page being left.
        self.close_lyric_timing(cx);
        self.audio_info_open = false;
        self.playback_undo = None;
        // One position serves every list of this kind, so one that is opened
        // anew starts at its top. Back from the now-playing page it stays.
        if self.view == View::Playlists
            && matches!(place.view, View::Liked | View::Playlist(_) | View::ServerPlaylist { .. })
        {
            self.playlist_scroll.scroll_to_item(0, ScrollStrategy::Top);
        }
        self.view = place.view;
        self.momentum.stop();
        self.page_scroll.set_offset(place.page);
        self.recent_scroll.set_offset(place.recent);
        self.confirm_remove = None;
        self.stop_asking(window, cx);
        self.queue_mark = None;
        self.about_open = false;
        self.biographies.visit();
        // The banner of the artist's page seen last is kept, so that coming
        // back to it from one of their albums finds it as it was.
        if let View::Artist(name) = self.view.clone() {
            self.ask_biography(&name, cx);
        }
        // A page that is opened shows itself, not what was searched for over
        // the one before. A place gone back to has its search again.
        self.search.update(cx, |input, cx| input.set_value(place.query, window, cx));
        self.refresh_results(cx);
        self.results.go_back_to(place.whole, place.results);
        // A server's playlists can change at any time, so look again.
        match self.view.clone() {
            View::Playlists => {
                for source in self.shown_sources().cloned().collect::<Vec<_>>() {
                    self.fetch_playlists(source, cx);
                }
            }
            View::ServerPlaylist { source, id } => self.fetch_playlist(&source, &id, cx),
            // What was played since counts now, and not while looking, where
            // the tracks would move under the pointer.
            View::Tracks if self.own.track_sort == TrackSort::Plays => self.refresh_track_view(),
            _ => {}
        }
        cx.notify();
    }

    /// The whole bar moves the window. On Windows the system takes every press
    /// on such an area for itself and the click never arrives, so whatever can
    /// be clicked here must `occlude` the bar behind it.
    ///
    /// The window's own buttons come after all this, and what does not fit
    /// pushes them out of the window. So the two sides have no width they
    /// insist on: they share what the search box leaves, which is enough
    /// for both down to the narrowest the window can be made.
    fn title_bar(&self, p: Palette, cx: &mut Context<Self>) -> impl IntoElement {
        TitleBar::new().h(px(52.)).child(
            h_flex()
                .w_full()
                .min_w_0()
                .items_center()
                .gap_2()
                .child(
                    // No narrower than the logo and the name: what gives way is
                    // the name of the source.
                    h_flex()
                        .flex_1()
                        .min_w(px(100.))
                        .gap_2()
                        .items_center()
                        .child(logo(px(26.), p).flex_none())
                        .child(
                            div().flex_none().font_family(DISPLAY_FONT).font_weight(FontWeight::SEMIBOLD).child("sympHH"),
                        )
                        .children(self.source_pill(p, cx)),
                )
                .child(self.library_search(p, cx))
                .child(
                    // The padding is on what is inside: on the side itself it
                    // would make it wider than the other, and the search box
                    // would no longer be in the middle.
                    h_flex().flex_1().justify_end().child(h_flex().gap_2().pr_2().items_center().children(match &self.update {
                        UpdateState::Downloading { version, got, size } => {
                            Some(update_progress(version, *got, *size, p).into_any_element())
                        }
                        UpdateState::Ready(version) => Some(
                            Button::new("restart-to-update")
                                .occlude()
                                .primary()
                                .small()
                                .rounded(ButtonRounded::Size(px(16.)))
                                .label("Restart to update")
                                .tooltip(format!("sympHH {version} is downloaded and will be installed when sympHH next starts"))
                                .on_click(cx.listener(|this, _, _, cx| this.restart_to_update(cx)))
                                .into_any_element(),
                        ),
                        UpdateState::Available(version) => Some(
                            Button::new("update-available")
                                .occlude()
                                .outline()
                                .small()
                                .rounded(ButtonRounded::Size(px(16.)))
                                .label(format!("Get {version}"))
                                .tooltip("Opens the download page")
                                .on_click(|_, _, cx| cx.open_url(crate::update::RELEASES_PAGE))
                                .into_any_element(),
                        ),
                        _ => None,
                    }).children(self.company_button(p, cx)).child(
                        icon_button("settings", IconName::Settings, "Settings")
                            .occlude()
                            .selected(self.view == View::Settings)
                            .on_click(cx.listener(|this, _, window, cx| this.go(View::Settings, window, cx))),
                    )),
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

    /// Something to tell the person. It floats over the foot of the page, so
    /// that nothing moves as it comes and goes.
    fn notice_card(&self, p: Palette, cx: &mut Context<Self>) -> Option<impl IntoElement> {
        // The page of what is on says of a video what it is all the time.
        let told = |text: &String| self.view == View::Player && *text == symphh_engine::together::Notice::Video.text();
        let text = self.notice.clone().filter(|text| !told(text)).or_else(|| self.output_notice().map(String::from))?;
        let card = h_flex()
            .id("notice")
            .occlude()
            .max_w(px(560.))
            .min_w_0()
            .pl_4()
            .pr_2()
            .py_2()
            .gap_3()
            .items_center()
            .rounded(px(20.))
            .bg(p.surface_container_high)
            .border_1()
            .border_color(p.outline_variant)
            .shadow_lg()
            .text_sm()
            .text_color(p.on_surface)
            .child(div().flex_1().min_w_0().child(text))
            .children(self.notice_undoes().then(|| {
                Button::new("undo-delete")
                    .ghost()
                    .small()
                    .label("Undo")
                    .on_click(cx.listener(|this, _, _, cx| this.undo_delete(cx)))
            }))
            .child(
                Button::new("dismiss-notice")
                    .ghost()
                    .small()
                    .icon(Icon::new(IconName::Close))
                    .tooltip("Dismiss")
                    .on_click(cx.listener(|this, _, _, cx| {
                        if this.notice.take().is_none() {
                            this.dismiss_output_notice();
                        }
                        cx.notify();
                    })),
            );
        Some(div().absolute().left_0().right_0().bottom(px(16.)).px_4().flex().justify_center().child(card))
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
            View::Playlists | View::Playlist(_) => self.asking.is_none(),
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
            // Playlists can play songs from the libraries that are switched
            // off, also when that leaves the library itself empty.
            View::Playlists if self.hides_libraries() => self.playlists_page(p, cx),
            View::ServerPlaylist { source, id } if self.hides_libraries() => {
                self.server_playlist_page(source, id, p, cx)
            }
            _ if self.library.tracks.is_empty()
                || (self.library.shown_tracks == 0
                    && matches!(self.view, View::Home | View::Tracks | View::Albums | View::Artists)) =>
            {
                let syncing = self.shown_sources().any(|s| matches!(self.status.get(&s.id), Some(Status::Syncing)));
                if self.shown_sources().next().is_none() {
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
                    reading_library(p)
                } else {
                    let why = if self.picks_source() {
                        "This source has no tracks, could not be read, or has its libraries switched off. \
                         Check it on the Sources page."
                    } else {
                        "Your sources have no tracks, could not be read, or have their libraries switched off. \
                         Check them on the Sources page."
                    };
                    empty_state(Lucide::Disc3, "No music found", why, p).into_any_element()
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
        self.stir();
        if self.ask_group(cx, |group, _| group.go_to(position)) {
            return;
        }
        if position < self.queue.len() {
            if position != self.position {
                self.heard.leave_way();
            }
            self.jump_to(position);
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
    /// setting is on), and the rest is fainter where the track has yet to
    /// arrive; click anywhere on it to seek.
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
        let loaded = self.loaded();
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
                        let mut line = |to: Pixels, colour: Hsla| {
                            if rest_left < to {
                                let line = Bounds::new(point(rest_left, mid - px(2.)), size(to - rest_left, px(4.)));
                                window.paint_quad(fill(line, colour).corner_radii(px(2.)));
                            }
                        };
                        if loaded < 1. {
                            line(left + width, p.secondary_container.opacity(YET_TO_COME));
                        }
                        line(left + width * loaded.min(1.), p.secondary_container);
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
        let (album, artist) = self.pages_of(track);
        let secs = track.secs;
        // The cover on top or on the left, as the user chose; how large each
        // part is for this pane is worked out in `now_playing`.
        let layout = self.settings.player_layout;
        let stacked = crate::now_playing::stacked(self.pane, panel == PlayerPanel::None);
        let beside = crate::now_playing::beside(self.pane);
        let (art, tight) = match layout {
            PlayerLayout::Stacked => (stacked.art, stacked.tight),
            PlayerLayout::Beside => (beside.art, false),
        };
        // Artist and album on one line, and a smaller play button: where
        // height is short, and beside the cover, where it would be wasted.
        let compact = tight || layout == PlayerLayout::Beside;
        // Who is listened along with is shown in the source's place.
        let along = self.along_pill("page-leave-along", p, cx);
        let source =
            self.source(&track.source_id).filter(|_| along.is_none()).map(|s| (s.label(), matches!(s.kind, SourceKind::Local { .. })));
        let epoch = self.mode_epoch;
        // A button of the panel switcher: an icon, with its name beside it
        // when names are on, and as a tooltip when they are not.
        let names = self.settings.player_names;
        let switch = |id: &'static str, icon: Lucide, name: &'static str, chosen: bool| {
            let button = Button::new(id).rounded(ButtonRounded::Size(px(18.))).h(px(36.)).icon(Icon::new(icon));
            let button = if chosen { button.primary() } else { button.ghost() };
            if names { button.px_3().label(name) } else { button.w(px(44.)).tooltip(name) }
        };
        let tonal = |id: &'static str, icon: Lucide, tip: &'static str| {
            Button::new(id)
                .rounded(ButtonRounded::Size(px(22.)))
                .w(px(44.))
                .h(px(44.))
                .icon(Icon::new(icon))
                .tooltip(tip)
        };
        let seek = self.page_seek.clone();
        // The song's quality, which opens the Audio info panel: in words
        // where the header has room for them, else the icon alone.
        let quality = self.player.as_ref().filter(|_| self.gone.is_none()).map(|player| {
            let label = audio_info::quality_label(track, player.song_rate(), self.playing_converted().as_ref())
                .filter(|_| crate::now_playing::quality_fits(self.pane.0 - if along.is_some() { ALONG_WIDER } else { 0. }, names));
            let surface = p.surface_container_high.into();
            let look = ButtonCustomVariant::new(cx)
                .foreground(p.on_surface_variant.into())
                .hover(surface)
                .active(surface);
            let name = label.as_ref().map_or("Audio info".into(), |label| format!("Audio info: {label}"));
            Button::new("audio-info")
                .custom(look)
                .rounded(ButtonRounded::Size(px(16.)))
                .h(px(32.))
                .map(|button| if label.is_some() { button.pl_3().pr(px(10.)) } else { button.w(px(32.)).px_0() })
                .selected(self.audio_info_open)
                .aria_expanded(self.audio_info_open)
                .cursor_pointer()
                .tooltip("Audio info")
                // Above it is the title bar's search field.
                .tooltip_placement(Placement::Bottom)
                .accessibility_label(name)
                .on_click(cx.listener(|this, _, _, cx| this.toggle_audio_info(cx)))
                .children(label.map(|label| div().text_xs().child(label)))
                .child(Icon::new(Lucide::Info).with_size(px(15.)))
        });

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
                    .on_click(cx.listener(|this, _, window, cx| this.step_back(window, cx))),
            )
            .child(
                h_flex()
                    .gap_3()
                    .items_center()
                    .child(h_flex().gap_2().items_center().children(quality).when_some(source, |d, (label, local)| {
                        d.child(
                            h_flex()
                                .gap_1p5()
                                .items_center()
                                .text_xs()
                                .text_color(p.on_surface_variant)
                                .child(Icon::new(if local { Lucide::HardDrive } else { Lucide::Server }).small())
                                .child(label),
                        )
                    }).children(along))
                    // One track for what can sit beside the player. The one
                    // that does is filled; the visualiser is a view of its
                    // own, so it never is.
                    .child(
                        h_flex()
                            .p_1()
                            .gap_0p5()
                            .rounded(px(22.))
                            .bg(p.surface_container_high)
                            .child(switch("panel-queue", Lucide::ListMusic, "Queue", panel == PlayerPanel::Queue).on_click(
                                cx.listener(|this, _, window, cx| this.show_panel(PlayerPanel::Queue, window, cx)),
                            ))
                            .child(
                                switch("panel-lyrics", Lucide::TextQuote, "Lyrics", panel == PlayerPanel::Lyrics).on_click(
                                    cx.listener(|this, _, window, cx| this.show_panel(PlayerPanel::Lyrics, window, cx)),
                                ),
                            )
                            .child(switch("panel-visualiser", Lucide::AudioLines, "Visualiser", false).on_click(
                                cx.listener(|this, _, window, cx| this.open_visualizer(window, cx)),
                            )),
                    )
                    // Focus is no fourth panel: it hides the one there is,
                    // and pressing it again brings that one back.
                    .child(
                        tonal(
                            "panel-focus",
                            if panel == PlayerPanel::None { Lucide::Minimize2 } else { Lucide::Maximize2 },
                            if panel == PlayerPanel::None { "Leave Focus" } else { "Focus" },
                        )
                        .selected(panel == PlayerPanel::None)
                        .on_click(cx.listener(|this, _, window, cx| {
                            let to = if this.settings.player_panel == PlayerPanel::None {
                                this.last_panel
                            } else {
                                PlayerPanel::None
                            };
                            this.show_panel(to, window, cx);
                        })),
                    ),
            );

        // Volume and speed sit under the transport as two small pills. Each
        // shows its value; hovering one slides its slider out, and pressing
        // its button mutes, or steps to the next speed. The slider lies over
        // what is beside the pill, so that no button moves away from under
        // the pointer on its way there.
        let volume = single(self.volume.read(cx).value());
        let speed = self.speed();
        // Somebody else chooses the songs, and how fast they go. In a group
        // everybody is at the same place, so nobody goes faster.
        let led = self.company.leads() || self.watches();
        let fixed = led || self.shares();
        let open = self.open_pill;
        let pill = |id: &'static str, to: Side| {
            let out = open == Some(id);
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
                            if out {
                                bounds.set(area);
                            }
                        },
                        |_, _, _, _| (),
                    )
                    .absolute()
                    .inset_0()
                    // The slider belongs to it.
                    .when(out, |area| match to {
                        Side::Left => area.left(-SLIDER_OUT),
                        Side::Right => area.right(-SLIDER_OUT),
                    })
                })
                .h(px(40.))
                .px_1()
                .gap_1()
                .items_center()
                .rounded(px(20.))
                .hover(|s| s.bg(p.surface_container_high))
                .when(out, |pill| match to {
                    Side::Left => pill.bg(p.surface_container_high).rounded_l(px(0.)),
                    Side::Right => pill.bg(p.surface_container_high).rounded_r(px(0.)),
                })
        };
        let value = |text: String| div().w(px(48.)).text_sm().text_center().text_color(p.on_surface_variant).child(text);
        let reveal = |group: &'static str, to: Side, slider: Slider| {
            (open == Some(group)).then(|| {
                let out = h_flex()
                    .absolute()
                    .top_0()
                    .h_full()
                    .w(SLIDER_OUT)
                    .occlude()
                    .bg(p.surface_container_high)
                    .child(div().flex_1().child(slider));
                deferred(match to {
                    Side::Left => out.right(relative(1.)).pl(px(14.)).pr(px(6.)).rounded_l(px(20.)),
                    Side::Right => out.left(relative(1.)).pl(px(6.)).pr(px(14.)).rounded_r(px(20.)),
                })
            })
        };
        let volume_pill = pill("page-volume", Side::Right)
            .child(self.mute_button("page-mute", cx))
            .child(value(if self.muted.is_some() { "Muted".to_string() } else { format!("{:.0}%", volume * 100.) }))
            .children(reveal("page-volume", Side::Right, Slider::new(&self.volume).accessibility_label("Volume")));
        // Mirrored, so this one opens towards the middle too. Whether the pitch
        // is kept can be heard only at another speed, so its button stays in
        // sight there and otherwise comes out with the slider.
        let (changed, keeps) = ((speed - 1.).abs() > 0.001, self.settings.playback.keep_pitch);
        let speed_pill = pill("page-speed", Side::Left)
            .children(
                reveal("page-speed", Side::Left, Slider::new(&self.speed_slider).accessibility_label("Speed"))
                    .filter(|_| !fixed),
            )
            .children((changed || (open == Some("page-speed") && !self.shares())).then(|| {
                Button::new("page-keep-pitch")
                    .ghost()
                    .small()
                    .rounded(ButtonRounded::Size(px(20.)))
                    .label("Keep pitch")
                    .tooltip(if keeps { "Voices stay as high as they are" } else { "Voices go up and down with the speed" })
                    .selected(keeps)
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.settings.playback.keep_pitch = !this.settings.playback.keep_pitch;
                        this.playback_changed(true, cx);
                    }))
            }))
            .child(value(format!("{speed:.2}×")).when(self.shares(), |value| value.opacity(0.45)))
            .child(
                icon_button("page-speed-step", Lucide::Gauge, "Next speed preset")
                    .selected(changed)
                    .disabled(fixed)
                    .on_click(cx.listener(|this, _, window, cx| this.step_speed(window, cx))),
            );

        let title = h_flex()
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
            });
        let by = div()
            .id("player-artist")
            .min_w_0()
            .text_color(p.primary)
            .truncate()
            .when_some(artist, |by, artist| {
                by.cursor_pointer()
                    .hover(|s| s.underline())
                    .on_click(cx.listener(move |this, _, window, cx| this.go(artist.clone(), window, cx)))
            })
            .child(track.artist.clone());
        let on = div()
            .id("player-album")
            .min_w_0()
            .text_sm()
            .text_color(p.on_surface_variant)
            .truncate()
            .when_some(album, |on, album| {
                on.cursor_pointer()
                    .hover(|s| s.underline())
                    .on_click(cx.listener(move |this, _, window, cx| this.go(album.clone(), window, cx)))
            })
            .child(track.album.clone());
        let names = if compact {
            // One line: each is cut where it must be, the album first.
            h_flex()
                .w_full()
                .min_w_0()
                .gap_2()
                .items_center()
                .child(by.flex_shrink_0().max_w(relative(0.6)))
                .child(div().flex_none().text_sm().text_color(p.on_surface_variant).child("·"))
                .child(on.flex_1())
        } else {
            v_flex().gap_1().child(by).child(on)
        };
        let time = |text: String| div().flex_none().text_xs().text_color(p.on_surface_variant).child(text);
        let elapsed = time(if self.waits && self.scrub.is_none() { "Loading…".to_string() } else { format_time(self.elapsed) });
        let total = time(if secs == 0 { "–".to_string() } else { format_time(secs) });
        // The play button: a fixed slot, a rounded square when paused, a wide
        // pill while playing. Smaller where the page is compact.
        let going = self.is_going();
        let (slot, tall, paused) = if compact { (72., 48., 52.) } else { (88., 56., 60.) };
        let transport = h_flex()
            .flex_none()
            .justify_center()
            .items_center()
            .gap_2()
            .child(
                icon_button("page-shuffle", Lucide::Shuffle, "Shuffle")
                    .selected(self.is_shuffled() && !led)
                    .disabled(led)
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.toggle_shuffle(cx);
                    })),
            )
            .child(
                tonal("page-previous", Lucide::SkipBack, "Previous")
                    .disabled(led)
                    .on_click(cx.listener(|this, _, window, cx| this.previous(window, cx))),
            )
            .child(
                h_flex().w(px(slot)).flex_none().justify_center().child(
                    Button::new("page-play")
                        .primary()
                        .large()
                        .rounded(ButtonRounded::Size(if going { px(tall / 2.) } else { px(18.) }))
                        .w(if going { px(slot) } else { px(paused) })
                        .h(px(tall))
                        .icon(Icon::new(if going { IconName::Pause } else { IconName::Play }))
                        .tooltip(if going { "Pause" } else { "Play" })
                        .disabled((self.loading && !self.shares()) || self.company.has_paused() || self.watches())
                        .on_click(cx.listener(|this, _, window, cx| this.toggle_play(window, cx))),
                ),
            )
            .child(
                tonal("page-next", Lucide::SkipForward, "Next")
                    .disabled(led)
                    .on_click(cx.listener(|this, _, window, cx| this.next(false, window, cx))),
            )
            .child(
                icon_button(
                    "page-repeat",
                    if self.repeats() == Repeat::One { Lucide::Repeat1 } else { Lucide::Repeat },
                    match self.repeats() {
                        Repeat::Off => "Repeat is off",
                        Repeat::All => "Repeating the queue",
                        Repeat::One => "Repeating this track",
                    },
                )
                .selected(self.repeats() != Repeat::Off && !led)
                .disabled(led)
                .on_click(cx.listener(|this, _, _, cx| {
                    this.cycle_repeat(cx);
                })),
            );
        // The queue or the lyrics, which fade in as the page opens.
        let panel_pane = matches!(panel, PlayerPanel::Queue | PlayerPanel::Lyrics).then(|| {
            // A text field changes without the shell, so the panel with one is
            // built with every frame.
            let pane = self.side_pane.clone();
            let side = div().flex_1().map(|side| match self.asking {
                None => side.child(pane.cached(StyleRefinement::default().size_full())),
                Some(_) => side.child(pane),
            });
            // Beside the player it has the height, under the controls the width.
            let side = match layout {
                PlayerLayout::Stacked => side.min_w_0().h_full(),
                // Its own padding is taken back, so that its heading and rows
                // line up with the name and the controls above them.
                PlayerLayout::Beside => side.min_h_0().ml(px(-32.)).mr(px(-20.)),
            };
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
        // Entering the page, the player rises from where the bottom bar was.
        let rising = |player: Div| {
            if self.mode_animates {
                player
                    .with_animation(
                        ("player-rise", epoch),
                        Animation::new(Duration::from_millis(320)).with_easing(ease_out_quint()),
                        |player, t| player.opacity(t).pt(px((1. - t) * 120.)),
                    )
                    .into_any_element()
            } else {
                player.into_any_element()
            }
        };

        let tip = self.video_tip(tight && layout == PlayerLayout::Stacked, p);
        let body = match layout {
            PlayerLayout::Stacked => {
                // Roomy: the times under the seek bar, and volume and speed
                // in a row of their own at the bottom. Tight: volume and
                // speed between the times, and no such row. The rows may be
                // wider than a small cover; they stay centred under it.
                let (under_seek, last_row) = if tight {
                    let row = h_flex()
                        .min_w(px(art))
                        .items_center()
                        .gap_1()
                        .child(elapsed)
                        .child(volume_pill)
                        .child(div().flex_1())
                        .child(speed_pill)
                        .child(total);
                    (row, None)
                } else {
                    let pills =
                        h_flex().w(px(art)).justify_between().items_center().child(volume_pill).child(speed_pill);
                    (h_flex().w(px(art)).justify_between().child(elapsed).child(total), Some(pills))
                };
                let player = v_flex()
                    .w(px(stacked.side))
                    .flex_none()
                    .h_full()
                    .px_8()
                    .pb_6()
                    .gap(if tight { px(12.) } else { px(16.) })
                    .items_center()
                    .justify_center()
                    .child(cover(track.cover.as_ref(), &track.album, px(art), px(28.)))
                    .child(v_flex().w(px(art)).gap_1().child(title).child(names))
                    .child(match tip {
                        Some(tip) => div().w(px(art)).child(tip),
                        None => v_flex().items_center().child(div().w(px(art)).child(seek)).child(under_seek),
                    })
                    .child(transport.w(px(art)))
                    .children(last_row);
                h_flex().flex_1().min_h_0().w_full().min_w_0().child(rising(player)).children(panel_pane)
            }
            PlayerLayout::Beside => {
                // With no panel under them, the name and the controls stand
                // in the middle of the cover's height.
                let alone = panel_pane.is_none();
                let rest = v_flex()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .gap_3()
                    .when(alone, |rest| rest.justify_center())
                    .child(v_flex().gap_1().child(title).child(names))
                    .child(tip.unwrap_or_else(|| {
                        v_flex().child(seek).child(h_flex().justify_between().child(elapsed).child(total))
                    }))
                    .child(if beside.pills_beside {
                        h_flex()
                            .justify_between()
                            .items_center()
                            .gap_2()
                            .child(transport)
                            .child(h_flex().gap_1().child(volume_pill).child(speed_pill))
                    } else {
                        // No room for them beside the transport, least of
                        // all with a slider out: a row of their own, as
                        // under the cover in the other layout.
                        v_flex().gap_2().child(h_flex().child(transport)).child(
                            h_flex().justify_between().items_center().child(volume_pill).child(speed_pill),
                        )
                    })
                    .children(panel_pane);
                // The Lyrics panel is a short strip under the controls here, so
                // the dialog for the lyrics' timing lies over the cover: the
                // one part of the page that is not used while fitting lyrics.
                let timing = (self.timing_open && panel == PlayerPanel::Lyrics && self.lyrics_timed()).then(|| {
                    div()
                        .absolute()
                        .inset(px(12.))
                        .flex()
                        .justify_center()
                        .items_end()
                        .child(self.lyric_timing_dialog(p, cx))
                });
                let player = h_flex()
                    .size_full()
                    .px_6()
                    .pb_6()
                    .gap(px(28.))
                    .items_center()
                    .child(
                        div()
                            .relative()
                            .flex_none()
                            .size(px(art))
                            .child(cover(track.cover.as_ref(), &track.album, px(art), px(28.)))
                            .children(timing),
                    )
                    .child(rest);
                h_flex().flex_1().min_h_0().w_full().min_w_0().child(rising(player))
            }
        };

        // Over the right of the page with the cover on top. With the cover on
        // the left the controls are there, so it lies over the cover: from the
        // cover's top where the page is high enough for that, else further up.
        let info = self.audio_info_open.then(|| {
            let layer = div().absolute().top_0().bottom(px(12.)).left(px(18.)).right(px(18.)).flex();
            let dialog = self.audio_info_dialog(p, cx);
            match layout {
                PlayerLayout::Stacked => layer.justify_end().items_start().child(dialog),
                PlayerLayout::Beside => {
                    // The header is 72 high, and 24 are kept free under the cover.
                    let cover_top = ((self.pane.1 - 72. - 24. - art) / 2.).max(0.);
                    layer
                        .flex_col()
                        .items_start()
                        .pl(px(18.))
                        .child(div().h(px(cover_top + 12.)).min_h_0())
                        .child(dialog.flex_shrink_0())
                }
            }
        });
        v_flex()
            .flex_1()
            .min_h_0()
            .w_full()
            .min_w_0()
            .child(header)
            .child(body.relative().children(info))
            .into_any_element()
    }

    /// The queue or the lyrics, beside the player on the now-playing page.
    fn side_panel(&self, p: Palette, cx: &mut Context<Self>) -> Option<Div> {
        match self.settings.player_panel {
            PlayerPanel::None => None,
            // Older settings may still say Visual; the visualiser is now its own view.
            PlayerPanel::Visual => None,
            PlayerPanel::Queue if self.company.leads() => self.along_queue(p, cx),
            PlayerPanel::Queue => {
                let queue = uniform_list(
                    "queue",
                    self.queue.len(),
                    cx.processor(move |this, range: Range<usize>, _, cx| {
                        let p = cx.m3();
                        range.map(|n| this.queue_row(n, p, cx)).collect::<Vec<_>>()
                    }),
                );
                let frame = match self.group_head(cx) {
                    Some((name, detail, leave)) => panel_frame(name, detail, Some(leave), p),
                    None => self.queue_frame(p, cx),
                };
                Some(
                    frame.child(scrolling_list(queue, &self.queue_scroll, p)),
                )
            }
            PlayerPanel::Lyrics => {
                let (detail, body) = match &self.lyrics {
                    Lyrics::Ready(lines) => {
                        // The exact position, the same one auto-scroll uses, so the
                        // highlight and the scroll move together.
                        let now = current_lyric(lines, self.lyric_position());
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
                                    .when_some(at.filter(|_| !self.company.leads()), |d, at| {
                                        d.cursor_pointer().hover(|s| s.bg(p.hover())).on_click(cx.listener(
                                            move |this, _, _, cx| {
                                                // A hair past where the line is sung, so it is the current one.
                                                let now = this.heard_position();
                                                this.lyric_hold = None;
                                                this.seek_by(this.lyric_timing.in_song(at) + 0.05 - now, cx);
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
                            .child(if self.watches() {
                                "The group is watching a video."
                            } else if self.settings.auto_fetch {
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
                // A delay and a speed for timed lyrics that do not quite fit
                // the song. A dot on the button says these ones are moved.
                let timed = self.lyrics_timed();
                let moved = timed && self.lyric_timing.is_set();
                let timing = timed.then(|| {
                    div()
                        .relative()
                        .flex_none()
                        .child(
                            icon_button("lyric-timing", Lucide::SlidersHorizontal, "Lyrics timing")
                                .selected(self.timing_open)
                                .on_click(cx.listener(|this, _, window, cx| this.toggle_lyric_timing(window, cx))),
                        )
                        .children(
                            moved.then(|| div().absolute().top(px(4.)).right(px(4.)).size(px(7.)).rounded_full().bg(p.primary)),
                        )
                });
                let actions = (swap.is_some() || translate.is_some() || again.is_some() || timing.is_some()).then(|| {
                    h_flex()
                        .flex_wrap()
                        .gap_2()
                        .items_center()
                        .children(swap)
                        .children(translate)
                        .children(again)
                        .children(timing)
                        .into_any_element()
                });
                let detail = lyrics_detail(detail, timed, self.lyric_longer, moved);
                // The dialog hangs from the top of the lines, under the header
                // however tall that is: in a narrow panel its buttons wrap.
                Some(
                    panel_frame("Lyrics", detail, actions, p).child(
                        v_flex()
                            .relative()
                            .flex_1()
                            .min_h_0()
                            .w_full()
                            .child(body)
                            .children((timed && self.timing_open && self.settings.player_layout == PlayerLayout::Stacked).then(
                                || {
                                    div()
                                        .absolute()
                                        .top(px(2.))
                                        .bottom(px(6.))
                                        .right(px(28.))
                                        .left(px(28.))
                                        .flex()
                                        .justify_end()
                                        .items_start()
                                        .child(self.lyric_timing_dialog(p, cx))
                                },
                            )),
                    ),
                )
            }
        }
    }

    fn queue_row(&self, n: usize, p: Palette, cx: &mut Context<Self>) -> AnyElement {
        let row = self.queue_row_plain(n, p, cx);
        let row = self.draggable(row, n, p, cx);
        self.queue_menu(row, n, cx)
    }

    fn queue_row_plain(&self, n: usize, p: Palette, cx: &mut Context<Self>) -> Stateful<Div> {
        let track = &self.queue[n];
        let (current, id) = (n == self.position, track.id);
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
            .when(self.queue_mark == Some(id), |d| d.border_1().border_color(p.primary))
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
                            this.queue_next(id, cx);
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
                            this.remove_queued(id, cx);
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
        let rate = self.player.as_ref().and_then(Player::song_rate);
        // What is playing, where the song's server converted it.
        let playing = self.current().is_some_and(|current| current.key() == track.key());
        let converted = self.playing_converted().filter(|_| playing);
        let quality = audio_info::playing_parts(track, rate, converted.as_ref());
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
            // Fetched as it is, the song reads here as `Track::quality` has it.
            let quality = match converted {
                Some(_) => (!quality.is_empty()).then(|| quality.join(" / ")),
                None => track.quality(rate),
            };
            let facts: Vec<String> = [quality, length, source].into_iter().flatten().collect();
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
        for (n, part) in quality.into_iter().enumerate() {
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

    /// What decides how high the visualiser's lyrics are: whether they have
    /// furigana, and what the sung line has under it, as a share of the text size.
    fn visual_lyric_kind(&self) -> (bool, f32) {
        let (reading, english) = self.visual_lyric_extras();
        (self.has_furigana(), if reading { READING_ROW } else { 0. } + if english { ENGLISH_ROW } else { 0. })
    }

    /// The sizes of the visualiser's lyrics in a room of `room`, or `None`
    /// when there are none to show. Only timed lyrics can be followed.
    fn visual_lyric_fit(&self, room: (f32, f32)) -> Option<LyricFit> {
        self.visual_lyric_at.filter(|_| self.settings.visual_lyrics)?;
        let layout = self.settings.visual_layout;
        let beside = matches!(layout.lyrics, LyricPlace::Left | LyricPlace::Right);
        let (furigana, under) = self.visual_lyric_kind();
        Some(LyricFit::new(layout.lines(), beside, room, furigana, under))
    }

    /// The lyrics beside, above or below the visualiser, the sung line in the
    /// middle of a box `height` high. Beside the drawing they may also use
    /// the `spare` room it leaves on their side.
    fn visual_lyrics(
        &self,
        fit: LyricFit,
        (width, height): (f32, f32),
        spare: f32,
        window: &Window,
        p: Palette,
    ) -> Option<AnyElement> {
        let Lyrics::Ready(lines) = &self.lyrics else { return None };
        let layout = self.settings.visual_layout;
        let beside = matches!(layout.lyrics, LyricPlace::Left | LyricPlace::Right);
        let furigana = self.has_furigana();
        let (reading, english) = self.visual_lyric_extras();
        let size = fit.size;
        let has = |of: &[Option<String>], line: usize| of.get(line).is_some_and(Option::is_some);
        let has_ruby = |line: usize| furigana && self.lyric_ruby.get(line).is_some_and(Option::is_some);
        // The room a line has under it while it is sung: for the reading and
        // the English that this very line has. A line in another language,
        // which has neither, opens no room at all.
        let under = |line: usize| {
            let reading = if reading && has(&self.lyric_readings, line) { READING_ROW } else { 0. };
            let english = if english && has(&self.lyric_translations, line) { ENGLISH_ROW } else { 0. };
            size * (reading + english)
        };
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
        // Beside the drawing the lines are set as wide as the longest of them
        // and stand in the middle of the room there is, the room the drawing
        // spares included. `from` is where they begin, counted from the edge
        // of their own room.
        let (from, width) = if beside {
            let on_one_row = |line: usize| {
                let text = shape(line, None).iter().map(|row| f32::from(row.width())).fold(0., f32::max);
                let ruby = self.lyric_ruby.get(line).and_then(Option::as_ref).filter(|_| furigana);
                text + ruby.map_or(0., |pieces| ruby_spread(pieces, size))
            };
            let longest = (0..lines.len()).map(on_one_row).fold(0., f32::max);
            let (from, block) = lyric_block(longest, width + spare, window.scale_factor());
            // On the right the spare room lies before their own.
            (if layout.lyrics == LyricPlace::Right { from - spare } else { from }, block)
        } else {
            (0., width)
        };
        let tall = |line: usize| {
            // Above or below the drawing every line is one row, and all stand level.
            if !beside {
                return fit.line(1, furigana);
            }
            if lines[line].text.is_empty() {
                return fit.line(1, false);
            }
            let rows: usize = shape(line, Some(px(width))).iter().map(|line| line.wrap_boundaries().len() + 1).sum();
            fit.line(rows.clamp(1, MOST), has_ruby(line))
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
        let rows = crate::visualizer::lyric_rows(self.visual_lyric_at?, layout.lines(), lines.len(), tall, under);
        let aligned = move |d: Div| if beside { d.items_start() } else { d.items_center().text_center() };
        Some(
            div()
                .relative()
                .left(px(from))
                .w(px(width))
                .h(px(height))
                .overflow_hidden()
                .children(rows.into_iter().map(|at| {
                    let ruby = self.lyric_ruby.get(at.line).cloned().flatten().filter(|_| furigana);
                    let line = div().max_w_full().font_family(DISPLAY_FONT).font_weight(FontWeight::MEDIUM);
                    let extra = under(at.line);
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
                                .line_height(px(size * if furigana && !beside { 1.2 } else { 1.24 }))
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
                                .children(under(reading, &self.lyric_readings, 0.5, READING_ROW))
                                .children(under(english, &self.lyric_translations, 0.6, ENGLISH_ROW).map(|d| d.italic()))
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
                // A little way round, as it would be caught while turning.
                turn: ring_turn(self.settings.visual_rotate, 0.4),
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
        let named = |label: &'static str, control: Choice| {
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
                "visual-rotate",
                "Rotation",
                settings.visual_rotate,
                is_ring(style),
                |settings, on| settings.visual_rotate = on,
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
        let drawing_group = group("Drawing").gap_4().children(self.visual_amounts(p));
        let controls_group = group("Controls").child(named("Hide them after", self.visual_hides(cx))).child(
            h_flex()
                .h(px(36.))
                .gap_4()
                .items_center()
                .justify_between()
                .child(div().text_sm().child("Open in full screen"))
                .child(self.visual_fullscreen(cx).accessibility_label("Open in full screen")),
        );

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
                    .child(drawing_group)
                    .child(show_group)
                    .child(controls_group),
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
            let (mut wave, feel) = (self.wave.clone(), visual::Feel::of(&self.own));
            for ((layer, shown), peak) in WAVE_LAYERS.iter().zip(wave.chunks_mut(WAVE_POINTS)).zip(self.wave_peaks) {
                let scale = feel.wave_scale(layer.height, peak);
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
        // They stay for as long as the options or the style menu are open, or
        // for good if they are never to hide.
        let left = self.visual_controls_until.saturating_duration_since(std::time::Instant::now());
        let options = self.visual_options && !self.visual_locked;
        let styles = self.visual_styles && !self.visual_locked;
        let stay = visual::controls_stay(self.own.visual_hides_after, self.visual_locked).is_none();
        let controls = if options || styles || stay { 1. } else { (left.as_secs_f32() / 0.4).min(1.) };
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
        // What the lyrics take of the stage when they have all of their room.
        // With none on screen it is what the last ones took: the room is kept
        // while the next song's are looked for.
        let lyric_height = if beside {
            lyric_room.1
        } else {
            let (furigana, under) = self.visual_lyrics_were;
            let kept = fit.unwrap_or_else(|| LyricFit::new(layout.lines(), false, lyric_room, furigana, under));
            kept.height(layout.lines()).max(72.)
        };
        // The lyrics are only made further down, once it is known what room the
        // drawing spares them.
        let fit = fit.filter(|_| matches!(self.lyrics, Lyrics::Ready(_)));
        let (taken_w, taken_h) = if beside { (lyric_room.0 + 48., 0.) } else { (0., lyric_height + 16.) };
        // The drawing has what the lyrics leave, and all of it when the song
        // has none: on its way from the one to the other as they come and go.
        let made = self.visual_lyric_room.share();
        use crate::visualizer::DrawingRoom;
        let with_lyrics =
            DrawingRoom::new((stage - taken_w - 96., middle - taken_h - 64.), self.visual_ring_at);
        let alone = DrawingRoom::new((stage - 96., middle - 64.), self.visual_ring_alone);
        let room = alone.towards(with_lyrics, made);
        let (w, h) = (room.width, room.height);
        let drawing = Drawing {
            style,
            levels,
            motion: self.visual_motion(style),
            ink: self.visual_ink(style, p),
            turn: ring_turn(self.settings.visual_rotate, self.visual_turn),
            p,
        };
        let ring = is_ring(style);
        // A ring fills a square, which can stand anywhere along the width, and
        // the others all of the room. Drawn smaller they stay in the middle of it.
        let size = self.own.visual_size as f32 / 100.;
        let (square, high) = (room.square * size, h * size);
        let ring_left = room.ring_left + (room.square - square) / 2.;
        let radius = square * drawing.cover_radius();
        // What is left of the width beside the ring, on the side the lyrics
        // are on, is theirs to use: long lines need not wrap next to a gap.
        // They are set for the drawing as it stands once it has made their
        // room, so that they do not move while it gets there.
        let spare = match layout.lyrics {
            LyricPlace::Right if ring => with_lyrics.width - with_lyrics.square - with_lyrics.ring_left,
            LyricPlace::Left if ring => with_lyrics.ring_left,
            _ => 0.,
        };
        let lyrics =
            fit.and_then(|fit| self.visual_lyrics(fit, (lyric_room.0, lyric_height), spare, window, p));
        let frame = if ring {
            div()
                .absolute()
                .size(px(square))
                .top(px((h - square) / 2.))
                .left(px(ring_left))
        } else {
            div().absolute().left_0().w_full().h(px(high)).top(px((h - high) / 2.))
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
        // The lyrics stand where they will once the drawing has made all of
        // their room, held to the stage's edge on their side, and come up over
        // the later part of its way there.
        let lyrics = lyrics.map(|lyrics| {
            let held = div().absolute().opacity(((made - 0.4) / 0.6).clamp(0., 1.));
            match layout.lyrics {
                LyricPlace::Left => held.top_0().left_0().w(px(taken_w)).pl_12().pt_12().pb_4(),
                LyricPlace::Right => held.top_0().right_0().w(px(taken_w)).pr_12().pt_12().pb_4(),
                LyricPlace::Above => held.top_0().left_0().right_0().px_12().pt_4(),
                LyricPlace::Below => held.bottom_0().left_0().right_0().px_12().pb_4(),
            }
            .child(lyrics)
        });
        // Their room on the stage: as much of it as the drawing has made.
        let lyrics = div()
            .relative()
            .flex_none()
            .map(|d| if beside { d.w(px(taken_w * made)) } else { d.w_full().h(px(taken_h * made)) })
            .children(lyrics);
        // The lyrics come first on every side, to be drawn first: on its way
        // the drawing then passes over them, not under.
        let body = div().flex().flex_1().min_h_0().overflow_hidden().child(lyrics).child(drawing).map(|d| {
            match layout.lyrics {
                LyricPlace::Left => d.flex_row(),
                LyricPlace::Right => d.flex_row_reverse().justify_start(),
                LyricPlace::Above => d.flex_col(),
                LyricPlace::Below => d.flex_col_reverse().justify_start(),
            }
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
                    if undo { "Undo the reset" } else { "Reset the layout, the drawing and the controls" },
                )
                .disabled(!undo && self.settings.visual_layout_is_default() && self.own.visual_is_default())
                .on_click(cx.listener(|this, _, window, cx| this.reset_visual(window, cx))),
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
    /// The About tab: sympHH and everyone it has to thank, drawn like the
    /// credits at the end of a film. What each is for stands on the left and
    /// who on the right; a name opens their site, and resting the pointer on
    /// it says the rest.
    fn about_tab(&self, p: Palette, _cx: &mut Context<Self>) -> AnyElement {
        /// How wide the column of credits is at most.
        const WIDE: Pixels = px(760.);
        /// How big a credit's mark is drawn.
        const MARK: Pixels = px(22.);
        // An act's name between two thin rules.
        let act = |name: &'static str| {
            let rule = || div().flex_1().h(px(1.)).bg(p.outline_variant);
            h_flex()
                .w_full()
                .max_w(WIDE)
                .pt(px(44.))
                .pb(px(18.))
                .gap_4()
                .items_center()
                .child(rule())
                .child(div().flex_none().text_xs().font_weight(FontWeight::MEDIUM).text_color(p.primary).child(name))
                .child(rule())
        };
        let line = |n: usize, group: &'static str, credit: &'static Credit| {
            let &Credit { role, name, what, url, icon, picture } = credit;
            // Their own mark on a white tile, which is what most are drawn
            // for; or, for those with none, the symbol on a tile of the
            // theme's, so every line starts with a tile of one size.
            let tile = div().flex().flex_none().items_center().justify_center().size(MARK).rounded(px(6.)).overflow_hidden();
            let mark = match picture {
                Some(picture) => tile.bg(gpui::white()).child(img(picture).size(MARK).rounded(px(6.))),
                None => tile.bg(p.surface_container_high).child(Icon::new(icon).xsmall().text_color(p.primary)),
            };
            h_flex()
                .w_full()
                .max_w(WIDE)
                .gap(px(28.))
                .items_center()
                .child(
                    div().flex_1().min_w_0().text_sm().text_right().text_color(p.on_surface_variant).truncate().child(role),
                )
                .child(
                    h_flex().flex_1().min_w_0().child(
                        h_flex()
                            .id((group, n))
                            .min_w_0()
                            .gap(px(10.))
                            .items_center()
                            .cursor_pointer()
                            .hover(|s| s.text_color(p.primary))
                            .on_click(move |_, _, cx| cx.open_url(url))
                            .tooltip(move |window, cx| {
                                gpui_kit::component::tooltip::Tooltip::new(what).build(window, cx)
                            })
                            .child(mark)
                            .child(
                                div()
                                    .min_w_0()
                                    .font_family(DISPLAY_FONT)
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_size(px(17.))
                                    .line_height(px(24.))
                                    .truncate()
                                    .child(name),
                            ),
                    ),
                )
        };
        let cast = |group: &'static str, credits: &'static [Credit]| {
            v_flex()
                .w_full()
                .items_center()
                .gap_3()
                .children(credits.iter().enumerate().map(|(n, credit)| line(n, group, credit)))
        };
        let pill = |id: &'static str| Button::new(id).rounded(ButtonRounded::Size(px(20.)));
        v_flex()
            .w_full()
            .items_center()
            .pb_6()
            // The app itself, under a glow in the theme's colour.
            .child(
                v_flex()
                    .w_full()
                    .items_center()
                    .pt(px(48.))
                    .pb_2()
                    .rounded(px(24.))
                    .bg(linear_gradient(
                        180.,
                        linear_color_stop(p.primary.opacity(0.16), 0.),
                        linear_color_stop(p.primary.opacity(0.), 1.),
                    ))
                    .child(logo(px(112.), p))
                    .child(
                        div()
                            .pt(px(22.))
                            .font_family(DISPLAY_FONT)
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_size(px(64.))
                            .line_height(px(64.))
                            .child("sympHH"),
                    )
                    .child(
                        div()
                            .pt_2()
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(p.primary)
                            .child(format!("Version {}", crate::update::CURRENT)),
                    )
                    .child(div().pt(px(10.)).pb_5().max_w(px(520.)).text_center().text_color(p.on_surface_variant).child(
                        "A music player for local folders, Navidrome and other Subsonic servers, and Jellyfin.",
                    ))
                    .child(
                        h_flex()
                            .gap_2()
                            .child(
                                pill("about-source")
                                    .primary()
                                    .icon(Icon::new(Lucide::Github))
                                    .label("Source code")
                                    .on_click(|_, _, cx| cx.open_url("https://github.com/symphh-rs/sympHH-desktop")),
                            )
                            .child(
                                pill("about-releases")
                                    .outline()
                                    .icon(Icon::new(Lucide::Download))
                                    .label("Releases")
                                    .on_click(|_, _, cx| cx.open_url(crate::update::RELEASES_PAGE)),
                            ),
                    ),
            )
            .child(act("MADE POSSIBLE BY"))
            .child(cast("thanks-service", &ABOUT_SERVICES))
            .child(act("BUILT WITH"))
            .child(cast("thanks-built", &ABOUT_BUILT_WITH))
            .child(act("INSPIRED BY"))
            .child(cast("thanks-inspired", &ABOUT_INSPIRED_BY))
            .child(
                v_flex()
                    .pt(px(46.))
                    .items_center()
                    .gap_1()
                    .child(
                        div()
                            .font_family(DISPLAY_FONT)
                            .font_weight(FontWeight::MEDIUM)
                            .text_size(px(22.))
                            .line_height(px(30.))
                            .child("Thank you for listening."),
                    )
                    .child(
                        div()
                            .text_sm()
                            .text_color(p.on_surface_variant)
                            .child("Free software under the GNU General Public License, version 3."),
                    ),
            )
            .into_any_element()
    }

    /// The Add to playlist dialog: pick a playlist, or name a new one.
    fn playlist_picker(&self, tracks: &[TrackKey], p: Palette, cx: &mut Context<Self>) -> impl IntoElement {
        let what = match tracks {
            [one] => self.library.by_key.get(one).map(|&i| self.library.tracks[i].title.clone()).unwrap_or_default(),
            many => plural(many.len(), "track"),
        };
        let rows: Vec<_> = self
            .own_playlists()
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
                        div().flex_none().text_sm().text_color(p.on_surface_variant).child(plural(self.counted(&list.tracks), "track")),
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
        let (half, step) = (SHORTCUTS.len().div_ceil(2), self.settings.playback.seek_step);
        let column = |rows: &[(&'static str, &'static str)]| {
            v_flex().flex_1().min_w_0().gap_3().children(rows.iter().map(|(keys, what)| {
                h_flex()
                    .gap_4()
                    .justify_between()
                    .items_center()
                    .child(div().min_w_0().text_sm().child(shortcut_does(what, step)))
                    .children(Keystroke::parse(keys).ok().map(|keys| div().flex_none().child(Kbd::new(keys))))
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
        let query = self.settings_search.read(cx).value().trim().to_string();
        let searching = !query.is_empty();
        let mut tabs = segmented(
            "settings-tab",
            &SETTINGS_TABS,
            self.settings_tab,
            cx.listener(|this, picked: &Vec<usize>, window, cx| {
                this.settings_tab = picked.first().copied().unwrap_or(0);
                this.playback_undo = None;
                this.end_settings_search(window, cx);
                cx.notify();
            }),
        );
        // What is found comes from every tab, so none is the open one.
        if searching {
            tabs.chosen = None;
        }
        let column = settings_column().child(
            v_flex()
                .gap_4()
                .child(
                    h_flex()
                        .gap_4()
                        .justify_between()
                        .child(headline("Settings"))
                        .child(search_box(&self.settings_search, px(300.), p)),
                )
                .child(h_flex().child(tabs)),
        );
        // The page is as wide as the window, so its scroll bar stays at the edge.
        let page = |column: Div| scroll_page("settings", &self.page_scroll).child(column).into_any_element();
        if searching {
            let mut found = Vec::new();
            for tab in SETTINGS_TABS {
                let cards = self.settings_cards(tab, p, cx).into_iter();
                found.extend(cards.filter_map(|card| card.found(&query)).map(|card| card.draw(true, p)));
            }
            if found.is_empty() {
                let hint = format!("No setting matches “{query}”. To find music, use the box at the top of the window.");
                return page(column.child(empty_state(Lucide::SlidersHorizontal, "Nothing found", &hint, p)));
            }
            return page(column.children(found));
        }
        let tab = SETTINGS_TABS[self.settings_tab];
        page(
            column
                .children(self.settings_cards(tab, p, cx).into_iter().map(|card| card.draw(false, p)))
                .children((tab == "About").then(|| self.about_tab(p, cx)))
                .children((tab == "Shortcuts").then(|| {
                    div()
                        .text_sm()
                        .text_color(p.on_surface_variant)
                        .child("Right-click a track, album, artist or queued track for more actions.")
                })),
        )
    }

    /// The settings of one of `SETTINGS_TABS`. About has none.
    fn settings_cards(&self, tab: &'static str, p: Palette, cx: &mut Context<Self>) -> Vec<SettingsCard> {
        match tab {
            "Appearance" => vec![self.appearance_settings(p, cx), self.window_settings(p, cx)],
            "Home" => vec![self.home_settings(p, cx)],
            "Playback" => self.playback_settings(p, cx),
            "Equaliser" => self.equaliser_settings(p, cx),
            "Lyrics" => vec![self.lyrics_settings(p, cx), self.dictionary_settings(p, cx)],
            "Library" => vec![self.library_settings(p, cx)],
            "Shortcuts" => vec![shortcut_settings(self.settings.playback.seek_step)],
            _ => Vec::new(),
        }
    }

    fn appearance_settings(&self, p: Palette, cx: &mut Context<Self>) -> SettingsCard {
        let theme = match self.settings.theme {
            ThemeChoice::System => 0,
            ThemeChoice::Light => 1,
            ThemeChoice::Dark => 2,
            ThemeChoice::Black => 3,
        };
        SettingsCard::new("Appearance", "Appearance")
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
            )
            .also("mode"))
            .children(interface_size_offered().then(|| {
                let sizes = config::INTERFACE_SIZES;
                setting_row(
                    "Interface size",
                    "How large everything is drawn. Takes effect the next time sympHH starts.",
                    segmented(
                        "interface-size",
                        &["80%", "90%", "100%", "110%", "125%"],
                        sizes.iter().position(|size| *size == self.settings.interface_size).unwrap_or(2),
                        cx.listener(move |this, picked: &Vec<usize>, _, cx| {
                            let chosen = picked.first().and_then(|&choice| sizes.get(choice));
                            this.settings.interface_size = chosen.copied().unwrap_or(100);
                            this.save_settings();
                            cx.notify();
                        }),
                    ),
                    p,
                )
                .also("scale zoom")
            }))
            .child(setting_row(
                "Now-playing layout",
                "Where the cover is on the page of the playing song.",
                segmented(
                    "player-layout",
                    &["Cover on top", "Cover on the left"],
                    if self.settings.player_layout == PlayerLayout::Beside { 1 } else { 0 },
                    cx.listener(|this, picked: &Vec<usize>, _, cx| {
                        this.settings.player_layout =
                            if picked.first() == Some(&1) { PlayerLayout::Beside } else { PlayerLayout::Stacked };
                        this.save_settings();
                        cx.notify();
                    }),
                ),
                p,
            ))
            .child(setting_row(
                "Names on the now-playing buttons",
                "Show Queue, Lyrics and Visualiser as words beside their icons.",
                Switch::new("player-names").checked(self.settings.player_names).on_click(cx.listener(
                    |this, on: &bool, _, cx| {
                        this.settings.player_names = *on;
                        this.save_settings();
                        cx.notify();
                    },
                )),
                p,
            ))
            .child(setting_row(
                "Colour from cover art",
                "Tint the app to match the playing album. Off uses the palette you choose.",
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
            )
            .also(&material::PALETTES.map(|(name, _)| name).join(" ")))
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
    }

    fn home_settings(&self, p: Palette, cx: &mut Context<Self>) -> SettingsCard {
        const WHAT: &str = "What the Home page shows, and in what order. A section with nothing to show yet \
                            is left out of the page until it has something.";
        let bars: Vec<Setting> = crate::home::arranged(&self.settings.home)
            .into_iter()
            .map(|(section, on)| self.home_bar(section, on, p, cx))
            .collect();
        let about = h_flex()
            .justify_between()
            .items_center()
            .gap_4()
            // Free to wrap: a line of words is otherwise as wide as
            // its words, and pushes Reset out of a narrow card.
            .child(div().flex_1().min_w_0().text_sm().text_color(p.on_surface_variant).child(WHAT))
            .child(
                Button::new("home-reset")
                    .outline()
                    .rounded(ButtonRounded::Size(px(20.)))
                    .label("Reset")
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.settings.home.clear();
                        this.save_settings();
                        cx.notify();
                    })),
            );
        SettingsCard::new("Home", "Home").child(Setting::new(&[WHAT, "Reset"], about)).children(bars)
    }

    fn lyrics_settings(&self, p: Palette, cx: &mut Context<Self>) -> SettingsCard {
        SettingsCard::new("Lyrics", "Lyrics")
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
                "Lyrics delay",
                "Moves the lines for every song. For Bluetooth headphones, which play late.",
                h_flex()
                    .gap_3()
                    .items_center()
                    .child(div().w(px(56.)).text_sm().text_right().child(
                        LyricsTiming { delay: self.own.lyrics_delay, ..Default::default() }.delay_label(),
                    ))
                    .child(
                        div().w(px(220.)).child(
                            Slider::new(&self.every_lyric_slider).accessibility_label("Lyrics delay for every song"),
                        ),
                    )
                    .child(
                        Button::new("every-lyric-reset")
                            .ghost()
                            .rounded(ButtonRounded::Size(px(20.)))
                            .label("Reset")
                            .disabled(self.own.lyrics_delay == 0.)
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.every_lyric_slider.update(cx, |slider, cx| slider.set_value(0., window, cx));
                                this.delay_all_lyrics(0., true, cx);
                            })),
                    ),
                p,
            )
            .also("offset timing sync latency"))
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
    }

    fn library_settings(&self, p: Palette, cx: &mut Context<Self>) -> SettingsCard {
        SettingsCard::new("Library", "Library")
            .child(self.several_sources_row(p, cx))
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
                "Scrobble to your server",
                "Tells a song's server that the song is on and, once half of it or four minutes \
                 have been heard, that it was played. The server counts plays by this and may \
                 pass them on to Last.fm or ListenBrainz. Others on a Navidrome server see \
                 what you play and can listen along. Off: servers are told nothing.",
                Switch::new("scrobble")
                    .checked(self.settings.scrobble)
                    .accessibility_label("Scrobble to your server")
                    .on_click(cx.listener(|this, on: &bool, _, cx| {
                        this.set_scrobbling(*on);
                        cx.notify();
                    })),
                p,
            ))
            .child(setting_row(
                "Streaming format",
                "Original fetches each song's own file. The others ask the server for a smaller copy, \
                 which starts sooner and uses less data. Opus sounds best for its size. Files on this \
                 computer are never converted.",
                choices(
                    "streaming-format",
                    &[
                        (StreamingFormat::Original, "Original"),
                        (StreamingFormat::Opus, "Opus"),
                        (StreamingFormat::Aac, "AAC"),
                        (StreamingFormat::Mp3, "MP3"),
                    ],
                    self.settings.streaming_format,
                    true,
                    cx.listener(|this, format: &StreamingFormat, _, cx| {
                        this.settings.streaming_format = *format;
                        this.streaming_changed(cx);
                    }),
                ),
                p,
            ))
            .child(setting_row(
                "Streaming bitrate",
                "A song that is already this small is fetched as it is.",
                self.streaming_bitrate_control(p),
                p,
            )
            .also("kbps"))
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
            .child(setting_row(
                format!("sympHH {}", crate::update::CURRENT),
                match &self.update {
                    UpdateState::Idle => "Not checked for updates yet.".to_string(),
                    UpdateState::Checking => "Looking for a newer version…".to_string(),
                    UpdateState::UpToDate => "This is the newest version.".to_string(),
                    UpdateState::Downloading { version, got, size } => {
                        format!("Downloading {version}: {}", crate::update::amount(*got, *size))
                    }
                    UpdateState::Ready(v) => {
                        format!("{v} is downloaded and will be installed when sympHH next starts.")
                    }
                    UpdateState::Available(v) => format!(
                        "{v} is available. This copy can't update itself; get it from the download page."
                    ),
                    UpdateState::Failed(why) => format!("Could not update: {why}"),
                },
                match &self.update {
                    UpdateState::Downloading { got, size, .. } => {
                        progress_line(crate::update::percent(*got, *size), px(160.), p).into_any_element()
                    }
                    state => Button::new("check-updates")
                        .outline()
                        .rounded(ButtonRounded::Size(px(20.)))
                        .label(if matches!(state, UpdateState::Ready(_)) { "Restart to update" } else { "Check now" })
                        .disabled(matches!(state, UpdateState::Checking))
                        .on_click(cx.listener(|this, _, _, cx| {
                            if matches!(this.update, UpdateState::Ready(_)) {
                                this.restart_to_update(cx);
                            } else {
                                this.check_for_update(cx);
                            }
                        }))
                        .into_any_element(),
                },
                p,
            ))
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
    }

    /// Whether the Settings page is what is seen: no songs found over it, and
    /// no visualiser.
    fn on_settings(&self, cx: &App) -> bool {
        self.view == View::Settings && !self.visualizer_open && self.search.read(cx).value().trim().is_empty()
    }

    /// Empty the search on the Settings page and take the keyboard out of it:
    /// left in a field that is no longer drawn, it would be lost to the
    /// shortcuts. Says whether anything was being searched for.
    fn end_settings_search(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let field = self.settings_search.read(cx);
        let searched = !field.value().trim().is_empty();
        if field.focus_handle(cx).is_focused(window) {
            self.focus.focus(window, cx);
        }
        self.settings_search.update(cx, |input, cx| input.set_value("", window, cx));
        self.leave_equaliser(window, cx);
        if searched {
            self.page_scroll.set_offset(point(px(0.), px(0.)));
        }
        searched
    }

    /// Home: its sections in the user's order. Which there are and where
    /// they stand is chosen in Settings.
    fn home_page(&self, p: Palette, cx: &mut Context<Self>) -> AnyElement {
        let lib = &self.library;
        // A section with nothing to show is left out.
        let parts: Vec<AnyElement> = crate::home::arranged(&self.settings.home)
            .into_iter()
            .filter(|(_, on)| *on)
            .filter_map(|(section, _)| self.home_section(section, p, cx))
            .collect();
        // A column no wider than `home::WIDEST`, in the middle of a page wider
        // than that: stretched over it, the hero and the tiles are mostly empty.
        scroll_page("home", &self.page_scroll)
            .child(
                v_flex()
                    .w_full()
                    .max_w(px(crate::home::WIDEST))
                    .mx_auto()
                    .gap_8()
                    .child(
                        v_flex().gap_1().child(headline("Home")).child(
                            div().text_sm().text_color(p.on_surface_variant).child(holdings(
                                (!self.picks_source()).then(|| self.shown_sources().count()),
                                lib.shown_albums,
                                lib.shown_tracks,
                            )),
                        ),
                    )
                    .children(parts),
            )
            .into_any_element()
    }

    /// One line of the list Home's sections are arranged in: its name, what
    /// it shows, arrows to move it, and a switch.
    fn home_bar(&self, section: crate::home::Section, on: bool, p: Palette, cx: &mut Context<Self>) -> Setting {
        use crate::home;
        let arrow = |id: &'static str, icon: IconName, tip: &'static str, up: bool| {
            Button::new((id, section as usize))
                .ghost()
                .rounded(ButtonRounded::Size(px(20.)))
                .icon(Icon::new(icon))
                .tooltip(tip)
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.arrange_home(|sections| home::moved(sections, section, up), cx)
                }))
        };
        // The banner stays at the top: it has a switch, and no arrows.
        let up = section.moves().then(|| arrow("home-up", IconName::ChevronUp, "Move up", true));
        let down = section.moves().then(|| arrow("home-down", IconName::ChevronDown, "Move down", false));
        let bar = h_flex()
            .h(px(56.))
            .pl_4()
            .pr_3()
            .gap_3()
            .items_center()
            .rounded(px(16.))
            .border_1()
            .border_color(if on { p.surface_container } else { p.outline_variant })
            .when(on, |bar| bar.bg(p.surface_container))
            .child(
                div()
                    .w(px(200.))
                    .flex_none()
                    .font_family(DISPLAY_FONT)
                    .font_weight(FontWeight::MEDIUM)
                    .when(!on, |name| name.text_color(p.on_surface_variant))
                    .child(section.name()),
            )
            .child(div().flex_1().min_w_0().text_sm().text_color(p.on_surface_variant).truncate().child(section.what()))
            .children(up)
            .children(down)
            .child(Switch::new(("home-on", section as usize)).checked(on).accessibility_label(section.name()).on_click(cx.listener(
                move |this, on: &bool, _, cx| {
                    let on = *on;
                    this.arrange_home(|sections| home::switched(sections, section, on), cx)
                },
            )));
        Setting::new(&[section.name(), section.what()], bar).apart(px(8.))
    }

    /// A row of cards under its section's name. It scrolls sideways; the
    /// arrows move it for those with a mouse. `dealt`: a button picks anew.
    fn home_row(
        &self,
        section: crate::home::Section,
        cards: Vec<AnyElement>,
        dealt: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        use crate::home::Section;
        // The row Home always had keeps its handle, which the way back restores.
        let handle =
            if section == Section::RecentlyAdded { self.recent_scroll.clone() } else { self.home_rows[&section].clone() };
        let at = section as usize;
        let step = |id: &'static str, icon: IconName, tip: &'static str, by: f32| {
            let handle = handle.clone();
            Button::new((id, at)).ghost().rounded(ButtonRounded::Size(px(20.))).icon(Icon::new(icon)).tooltip(tip).on_click(
                cx.listener(move |_, _, _, cx| {
                    // Three cards at a time, and not past either end.
                    let (now, far) = (handle.offset(), handle.max_offset().x);
                    handle.set_offset(point((now.x + px(by)).clamp(-far, px(0.)), now.y));
                    cx.notify();
                }),
            )
        };
        let back = step("home-back", IconName::ChevronLeft, "Back", 576.);
        let on = step("home-on-row", IconName::ChevronRight, "On", -576.);
        let again = dealt.then(|| {
            Button::new(("home-deal", at))
                .ghost()
                .rounded(ButtonRounded::Size(px(20.)))
                .icon(Icon::new(Lucide::Shuffle))
                .tooltip("Pick others")
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.deal(section);
                    cx.notify();
                }))
        });
        v_flex()
            .w_full()
            .min_w_0()
            .gap_3()
            .child(
                h_flex()
                    .justify_between()
                    .items_center()
                    .child(div().font_family(DISPLAY_FONT).text_lg().font_weight(FontWeight::MEDIUM).child(section.name()))
                    .child(h_flex().gap_1().children(again).child(back).child(on)),
            )
            .child(
                h_flex()
                    .id(("home-row", at))
                    .w_full()
                    .gap_2()
                    .track_scroll(&handle)
                    .overflow_x_scroll()
                    .children(cards),
            )
            .into_any_element()
    }

    /// One of Home's sections, or `None` when it has nothing to show.
    fn home_section(&self, section: crate::home::Section, p: Palette, cx: &mut Context<Self>) -> Option<AnyElement> {
        use crate::home::{self, Section};
        let lib = &self.library;
        Some(match section {
            Section::Featured => self.home_banner_part(self.featured()?, p, cx),
            Section::JumpBackIn => {
                // As many tiles to a row as fit, each as wide as fills it, in
                // whole rows: three stretched over a wide window were mostly
                // empty, and tiles of one fixed width left a gap or one alone.
                let (in_a_row, wide) = home::tiles_in_a_row(self.home_room);
                let mut albums = home::recent_albums(lib, &self.history, 2 * in_a_row);
                albums.truncate(home::whole_rows(albums.len(), in_a_row));
                if albums.is_empty() {
                    return None;
                }
                let rows: Vec<Div> = albums
                    .chunks(in_a_row)
                    .map(|row| h_flex().gap(px(home::TILE_GAP)).children(row.iter().map(|&album| self.album_tile(album, wide, p, cx))))
                    .collect();
                section_named(section.name(), v_flex().gap(px(home::TILE_GAP)).children(rows)).into_any_element()
            }
            Section::RecentlyAdded => {
                let cards = lib.recent_albums.iter().take(12).map(|&album| self.album_card(album, p, cx)).collect();
                self.home_row(section, cards, false, cx)
            }
            Section::RecentlyPlayed => {
                let albums = home::recent_albums(lib, &self.history, 12);
                if albums.is_empty() {
                    return None;
                }
                let cards = albums.into_iter().map(|album| self.album_card(album, p, cx)).collect();
                self.home_row(section, cards, false, cx)
            }
            Section::MostPlayed => {
                let most = home::most_played(lib, &self.history, 5);
                if most.is_empty() {
                    return None;
                }
                let queue: Vec<usize> = most.iter().map(|(track, _)| *track).collect();
                let rows: Vec<AnyElement> = most
                    .iter()
                    .enumerate()
                    .map(|(n, &(track, count))| {
                        let queue = queue.clone();
                        let row = self
                            .track_row_saying(("most-played", n), track, None, Some(plural(count as usize, "play")), p)
                            .on_click(cx.listener(move |this, event: &ClickEvent, window, cx| this.clicked(queue.clone(), n, event.click_count(), window, cx)));
                        h_flex()
                            .items_center()
                            .child(
                                div()
                                    .w(px(24.))
                                    .flex_none()
                                    .text_sm()
                                    .text_center()
                                    .text_color(p.on_surface_variant)
                                    .child((n + 1).to_string()),
                            )
                            .child(div().flex_1().min_w_0().child(self.track_menu(row, track, cx)))
                            .into_any_element()
                    })
                    .collect();
                section_named(section.name(), v_flex().children(rows)).into_any_element()
            }
            Section::RecentlyReleased => {
                let albums = home::released(lib, 12);
                if albums.is_empty() {
                    return None;
                }
                let cards = albums
                    .into_iter()
                    .map(|album| {
                        let said = match lib.albums[album].year {
                            Some(year) => format!("{year} · {}", lib.albums[album].artist),
                            None => lib.albums[album].artist.clone(),
                        };
                        let card = self.album_card_saying(album, said, p, cx);
                        self.album_menu(card, album, cx)
                    })
                    .collect();
                self.home_row(section, cards, false, cx)
            }
            Section::Explore => {
                let albums: Vec<usize> = self.home_explore.iter().copied().filter(|album| *album < lib.shown_albums).collect();
                if albums.is_empty() {
                    return None;
                }
                let cards = albums.into_iter().map(|album| self.album_card(album, p, cx)).collect();
                self.home_row(section, cards, true, cx)
            }
            Section::Artists => {
                let artists: Vec<usize> = self.home_artists.iter().copied().filter(|artist| *artist < lib.artists.len()).collect();
                if artists.is_empty() {
                    return None;
                }
                let cards = artists.into_iter().map(|artist| self.artist_card(artist, p, cx)).collect();
                self.home_row(section, cards, true, cx)
            }
            Section::Playlists => {
                let mut cards: Vec<AnyElement> = Vec::new();
                let liked = self.counted(&self.collections.liked);
                if liked > 0 {
                    let said = plural(liked, "song");
                    let card = self.playlist_card(cards.len(), "Liked songs", said, &self.liked_tracks(), View::Liked, p, cx);
                    cards.push(card.into_any_element());
                }
                for list in self.own_playlists() {
                    let tracks = self.playlist_tracks(&list.id);
                    let said = plural(self.counted(&list.tracks), "song");
                    let card = self.playlist_card(cards.len(), &list.name, said, &tracks, View::Playlist(list.id.clone()), p, cx);
                    cards.push(self.playlist_menu(card, &list.id, cx));
                }
                for source in self.shown_sources() {
                    for list in self.server_playlists.get(&source.id).into_iter().flat_map(|kept| &kept.lists) {
                        let tracks = self.server_playlist_tracks(&source.id, &list.id).unwrap_or_default();
                        let said = plural(list.songs, "song");
                        let said = if list.smart { format!("Smart · {said}") } else { said };
                        let view = View::ServerPlaylist { source: source.id.clone(), id: list.id.clone() };
                        let card = self.playlist_card(cards.len(), &list.name, said, &tracks, view, p, cx);
                        cards.push(card.into_any_element());
                    }
                }
                if cards.is_empty() {
                    return None;
                }
                self.home_row(section, cards, false, cx)
            }
            Section::LikedLately => {
                let liked = home::liked_lately(lib, &self.collections.liked, 4);
                if liked.is_empty() {
                    return None;
                }
                let rows: Vec<AnyElement> = liked
                    .iter()
                    .enumerate()
                    .map(|(n, &track)| {
                        // Played from here, it goes on through the liked songs,
                        // which may hold more than this row shows.
                        let row = self.track_row(("liked-lately", n), track, None, p).on_click(cx.listener(
                            move |this, event: &ClickEvent, window, cx| {
                                let (queue, at) = home::liked_from(&this.library, &this.collections.liked, track);
                                this.clicked(queue, at, event.click_count(), window, cx)
                            },
                        ));
                        self.track_menu(row, track, cx)
                    })
                    .collect();
                section_named(section.name(), v_flex().children(rows)).into_any_element()
            }
            Section::NewTracks => {
                let recent: Vec<usize> = lib.recent_tracks.iter().copied().take(30).collect();
                let rows: Vec<AnyElement> = recent
                    .iter()
                    .enumerate()
                    .map(|(n, &track)| {
                        let queue = recent.clone();
                        let row = self
                            .track_row(("new", n), track, None, p)
                            .on_click(cx.listener(move |this, event: &ClickEvent, window, cx| this.clicked(queue.clone(), n, event.click_count(), window, cx)));
                        self.track_menu(row, track, cx)
                    })
                    .collect();
                section_named(section.name(), v_flex().children(rows)).into_any_element()
            }
        })
    }

    /// Home's banner: one album on its own colours, with ways to play it and
    /// arrows to the others it was dealt.
    fn home_banner_part(&self, at: usize, p: Palette, cx: &mut Context<Self>) -> AnyElement {
        let album = &self.library.albums[at];
        let view = View::Album { artist: album.artist.clone(), title: album.title.clone() };
        let (play, queue) = (album.tracks.clone(), album.tracks.clone());
        let mut line = vec![album.artist.clone()];
        line.extend(album.year.map(|year| year.to_string()));
        line.push(plural(album.tracks.len(), "song"));
        let pill = |id: &'static str| Button::new(id).rounded(ButtonRounded::Size(px(20.)));
        let many = self.home_featured.len();
        let shown = self.home_at % many.max(1);
        let behind = self.home_banner.drawn("home-banner", px(24.), px(24.));
        let lit = behind.is_some();
        let turn = |id: &'static str, icon: IconName, tip: &'static str, by: usize| {
            Button::new(id)
                .rounded(ButtonRounded::Size(px(18.)))
                .w(px(36.))
                .h(px(36.))
                .icon(Icon::new(icon))
                .tooltip(tip)
                .on_click(cx.listener(move |this, _, _, cx| {
                    let many = this.home_featured.len().max(1);
                    this.home_at = (this.home_at + by) % many;
                    cx.notify();
                }))
        };
        let others = (many > 1).then(|| {
            let back = turn("featured-back", IconName::ChevronLeft, "The one before", many - 1);
            let on = turn("featured-on", IconName::ChevronRight, "The next one", 1);
            let dots = (0..many).map(|n| {
                div().size(px(6.)).rounded_full().bg(if n == shown { p.on_surface } else { p.on_surface.opacity(0.35) })
            });
            h_flex()
                .absolute()
                .right(px(20.))
                .bottom(px(18.))
                .gap_1()
                .items_center()
                .child(h_flex().gap_1p5().mr_2().children(dots))
                .child(back)
                .child(on)
        });
        let open = view.clone();
        div()
            .relative()
            .flex_none()
            .w_full()
            .h(px(252.))
            .rounded(px(24.))
            .bg(p.surface_container_low)
            .children(behind)
            // Darker (or lighter) where the words are, so that they stand out.
            .when(lit, |banner| {
                banner.child(div().absolute().inset_0().rounded(px(24.)).bg(linear_gradient(
                    90.,
                    linear_color_stop(p.surface.opacity(0.55), 0.),
                    linear_color_stop(p.surface.opacity(0.), 1.),
                )))
            })
            .child(
                h_flex()
                    .absolute()
                    .inset_0()
                    .p_8()
                    .gap(px(28.))
                    .items_center()
                    .child(
                        div()
                            .id("featured-cover")
                            .flex_none()
                            .cursor_pointer()
                            .on_click(cx.listener(move |this, _, window, cx| this.go(open.clone(), window, cx)))
                            .child(cover(album.cover.as_ref(), &album.title, px(188.), px(20.))),
                    )
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .gap_1()
                            .child(div().text_xs().font_weight(FontWeight::MEDIUM).child("FROM YOUR LIBRARY"))
                            .child(
                                div()
                                    .id("featured-title")
                                    .font_family(DISPLAY_FONT)
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_size(px(44.))
                                    .line_height(px(48.))
                                    .truncate()
                                    .cursor_pointer()
                                    .on_click(cx.listener(move |this, _, window, cx| this.go(view.clone(), window, cx)))
                                    .child(album.title.clone()),
                            )
                            .child(div().text_sm().truncate().child(line.join(" · ")))
                            .child(
                                h_flex()
                                    .pt_3()
                                    .gap_2()
                                    .child(pill("featured-play").primary().icon(Icon::new(IconName::Play)).label("Play").on_click(
                                        cx.listener(move |this, _, window, cx| {
                                            this.in_their_order();
                                            this.play(play.clone(), 0, window, cx)
                                        }),
                                    ))
                                    .child(
                                        pill("featured-queue")
                                            .outline()
                                            .icon(Icon::new(Lucide::ListPlus))
                                            .label("Add to queue")
                                            .on_click(cx.listener(move |this, _, window, cx| {
                                                this.enqueue(queue.clone(), false, window, cx)
                                            })),
                                    ),
                            ),
                    ),
            )
            .children(others)
            .into_any_element()
    }

    /// An album as a small tile: its cover and its name, to go on with.
    fn album_tile(&self, index: usize, wide: f32, p: Palette, cx: &mut Context<Self>) -> AnyElement {
        let album = &self.library.albums[index];
        let view = View::Album { artist: album.artist.clone(), title: album.title.clone() };
        let tile = h_flex()
            .id(("album-tile", index))
            .flex_none()
            .w(px(wide))
            .h(px(56.))
            .pr_3()
            .gap_3()
            .items_center()
            .rounded(px(12.))
            .bg(p.surface_container_low)
            .cursor_pointer()
            .hover(|s| s.bg(p.surface_container_high))
            .on_click(cx.listener(move |this, _, window, cx| this.go(view.clone(), window, cx)))
            .child(cover(album.cover.as_ref(), &album.title, px(56.), px(12.)))
            .child(
                div().flex_1().min_w_0().text_sm().font_weight(FontWeight::MEDIUM).truncate().child(album.title.clone()),
            );
        self.album_menu(tile, index, cx)
    }

    /// An artist as a card: their picture, round, and their name.
    fn artist_card(&self, index: usize, p: Palette, cx: &mut Context<Self>) -> AnyElement {
        let artist = &self.library.artists[index];
        let view = View::Artist(artist.name.clone());
        let card = v_flex()
            .id(("artist-card", index))
            .flex_none()
            .w(px(152.))
            .p_2()
            .gap_2()
            .items_center()
            .rounded(px(20.))
            .cursor_pointer()
            .hover(|s| s.bg(p.hover()))
            .on_click(cx.listener(move |this, _, window, cx| this.go(view.clone(), window, cx)))
            .child(cover(artist.picture.as_ref(), &artist.name, px(136.), px(68.)))
            .child(
                div()
                    .w_full()
                    .text_sm()
                    .font_weight(FontWeight::MEDIUM)
                    .text_center()
                    .truncate()
                    .child(artist.name.clone()),
            );
        self.artist_menu(card, index, cx)
    }

    /// A playlist as a card: the covers of its first songs, its name, and
    /// `said` under it.
    #[allow(clippy::too_many_arguments)]
    fn playlist_card(
        &self,
        n: usize,
        name: &str,
        said: String,
        tracks: &[usize],
        view: View,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        // Four different covers make a square of four; fewer, the first alone.
        let mut covers: Vec<&PathBuf> = Vec::new();
        for path in tracks.iter().filter_map(|&track| self.library.cover_of(track)) {
            if !covers.contains(&path) {
                covers.push(path);
            }
            if covers.len() == 4 {
                break;
            }
        }
        let picture = if covers.len() == 4 {
            let quarter = |path: &PathBuf| img(path.clone()).flex_none().size(px(84.)).object_fit(ObjectFit::Cover);
            v_flex()
                .flex_none()
                .size(px(168.))
                .child(
                    h_flex()
                        .child(quarter(covers[0]).rounded_tl(px(16.)))
                        .child(quarter(covers[1]).rounded_tr(px(16.))),
                )
                .child(
                    h_flex()
                        .child(quarter(covers[2]).rounded_bl(px(16.)))
                        .child(quarter(covers[3]).rounded_br(px(16.))),
                )
                .into_any_element()
        } else {
            cover(covers.first().copied(), name, px(168.), px(16.))
        };
        v_flex()
            .id(("playlist-card", n))
            .flex_none()
            .w(px(184.))
            .p_2()
            .gap_2()
            .rounded(px(20.))
            .cursor_pointer()
            .hover(|s| s.bg(p.hover()))
            .on_click(cx.listener(move |this, _, window, cx| this.go(view.clone(), window, cx)))
            .child(picture)
            .child(
                v_flex()
                    .px_1()
                    .child(div().text_sm().font_weight(FontWeight::MEDIUM).truncate().child(name.to_string()))
                    .child(div().text_xs().text_color(p.on_surface_variant).truncate().child(said)),
            )
    }

    fn album_card(&self, index: usize, p: Palette, cx: &mut Context<Self>) -> AnyElement {
        let row = self.album_card_plain(index, p, cx);
        self.album_menu(row, index, cx)
    }

    fn album_card_plain(&self, index: usize, p: Palette, cx: &mut Context<Self>) -> Stateful<Div> {
        self.album_card_saying(index, self.library.albums[index].artist.clone(), p, cx)
    }

    /// An album's card with `detail` under its title.
    fn album_card_saying(&self, index: usize, detail: String, p: Palette, cx: &mut Context<Self>) -> Stateful<Div> {
        self.album_card_sized(index, detail, 184., p, cx)
    }

    /// An album's card of this width; its cover fills it but for the padding.
    fn album_card_sized(
        &self,
        index: usize,
        detail: String,
        width: f32,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let album = &self.library.albums[index];
        let view = View::Album { artist: album.artist.clone(), title: album.title.clone() };
        v_flex()
            .id(("album-card", index))
            .flex_none()
            .w(px(width))
            .p_2()
            .gap_2()
            .rounded(px(20.))
            .cursor_pointer()
            .hover(|s| s.bg(p.hover()))
            .on_click(cx.listener(move |this, _, window, cx| this.go(view.clone(), window, cx)))
            .child(cover(album.cover.as_ref(), &album.title, px(width - 16.), px(16.)))
            .child(
                v_flex()
                    .px_1()
                    .child(div().text_sm().font_weight(FontWeight::MEDIUM).truncate().child(album.title.clone()))
                    .child(div().text_xs().text_color(p.on_surface_variant).truncate().child(detail)),
            )
    }

    /// One track line. `number` replaces the cover with a track number.
    fn track_row(&self, id: impl Into<ElementId>, index: usize, number: Option<u32>, p: Palette) -> Stateful<Div> {
        self.track_row_saying(id, index, number, None, p)
    }

    /// A track line that ends in `saying` instead of the track's length.
    fn track_row_saying(
        &self,
        id: impl Into<ElementId>,
        index: usize,
        number: Option<u32>,
        saying: Option<String>,
        p: Palette,
    ) -> Stateful<Div> {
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
            // Where one is shown at a time, all are of that one.
            .when(self.settings.several_sources, |row| row.child(h_flex().w(px(88.)).flex_none().child(chip(source, p))))
            .child(
                div()
                    .w(if saying.is_some() { px(76.) } else { px(52.) })
                    .flex_none()
                    .text_sm()
                    .text_right()
                    .text_color(p.on_surface_variant)
                    .child(saying.unwrap_or_else(|| {
                        if track.secs == 0 { "–".to_string() } else { format_time(track.secs) }
                    })),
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
                        // What the order goes by is there to be seen.
                        let track = &this.library.tracks[index];
                        let saying = match this.own.track_sort {
                            TrackSort::Year => Some(track.year.map_or("–".to_string(), |year| year.to_string())),
                            TrackSort::Plays => {
                                Some(plural(this.track_plays.get(&index).map_or(0, |plays| *plays as usize), "play"))
                            }
                            _ => None,
                        };
                        let row = this.track_row_saying(("all-track", n), index, None, saying, p).on_click(cx.listener(
                            move |this, event: &ClickEvent, window, cx| this.clicked(this.track_view.clone(), n, event.click_count(), window, cx),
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
                        this.in_their_order();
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
                sorted_header("Tracks", plural(count, "track"), p).child(sort_control(
                    ("track-sort", "track-sort-back"),
                    &TRACK_SORTS,
                    (self.own.track_sort, self.own.track_sort_back),
                    self.own.track_sort.said(self.own.track_sort_back),
                    |this, sort, back| {
                        (this.own.track_sort, this.own.track_sort_back) = (sort, back);
                        this.refresh_track_view();
                    },
                    cx,
                )),
            )
            .child(actions)
            .child(scrolling_list(list, &self.tracks_scroll, p))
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
            self.counted(&self.collections.liked),
            View::Liked,
            cx,
        );
        let rows: Vec<_> = self
            .own_playlists()
            .enumerate()
            .map(|(n, list)| {
                if let Some(asked) = self.asked_about(list, p, cx) {
                    return asked.into_any_element();
                }
                let row = entry(
                    ("playlist", n).into(),
                    Icon::new(Lucide::ListMusic),
                    list.name.clone(),
                    None,
                    self.counted(&list.tracks),
                    View::Playlist(list.id.clone()),
                    cx,
                );
                self.playlist_menu(row, &list.id, cx)
            })
            .collect();
        let servers: Vec<_> = self
            .shown_sources()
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
        let naming = (self.asking == Some(Asking::NewName)).then(|| self.name_panel("Create playlist", p, cx));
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
                                .child("Your playlists are kept on this computer. Right-click a track, album or artist to add it to one."),
                        ),
                    )
                    .child(
                        Button::new("new-playlist")
                            .primary()
                            .rounded(ButtonRounded::Size(px(20.)))
                            .icon(Icon::new(IconName::Plus))
                            .label("New playlist")
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.ask(Asking::NewName, window, cx);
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
                            .on_click(cx.listener(move |this, event: &ClickEvent, window, cx| this.clicked(queue.to_vec(), n, event.click_count(), window, cx)));
                        Some(this.track_menu_in(row, index, inside.clone(), cx))
                    })
                    .collect::<Vec<_>>()
            }),
        )
    }

    /// Liked songs (`id` is `None`) or one playlist.
    fn track_list_page(&self, id: Option<String>, p: Palette, cx: &mut Context<Self>) -> AnyElement {
        let (name, tracks, songs) = match &id {
            None => ("Liked songs".to_string(), self.liked_tracks(), &self.collections.liked),
            Some(id) => match self.playlist(id) {
                Some(list) => (list.name.clone(), self.playlist_tracks(id), &list.tracks),
                None => {
                    return empty_state(Lucide::ListMusic, "Playlist not found", "It may have been deleted.", p)
                        .into_any_element();
                }
            },
        };
        let count = tracks.len();
        let saved = self.counted(songs);
        // Tracks whose source is still loading, or was removed, can't be shown.
        let hidden = saved - count;
        let elsewhere = songs.len() - saved;
        let detail = match &id {
            None => track_count(count, hidden),
            // It can be deleted here, and those go with it.
            Some(_) => own_playlist_detail(count, hidden, elsewhere),
        };
        let all = tracks.clone();
        let list = self.playlist_rows(tracks, id.clone(), cx);
        let asked = id.as_deref().and_then(|id| self.playlist(id)).and_then(|list| self.asked_about(list, p, cx));
        let change = id.clone().into_iter().flat_map(|id| {
            [
                ("rename-playlist", "Rename", Asking::Rename(id.clone())),
                ("delete-playlist", "Delete playlist", Asking::Delete(id)),
            ]
        });
        let change: Vec<_> = change
            .map(|(name, label, asking)| {
                let button = Button::new(name).ghost().rounded(ButtonRounded::Size(px(20.))).label(label);
                button.on_click(cx.listener(move |this, _, window, cx| this.ask(asking.clone(), window, cx)))
            })
            .collect();
        let head = self.song_list_head(name, detail, change, all, p, cx);
        list_page()
            .child(head.children(asked))
            .child(if count == 0 {
                div()
                    .flex_1()
                    .px_8()
                    .text_sm()
                    .text_color(p.on_surface_variant)
                    .child(empty_list_text(id.is_none(), elsewhere > 0))
            } else {
                scrolling_list(list, &self.playlist_scroll, p)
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
        let all = tracks.clone();
        let list = self.playlist_rows(tracks, None, cx);
        let (from, playlist) = (source.to_string(), id.to_string());
        let refresh = Button::new("refresh-playlist")
            .ghost()
            .rounded(ButtonRounded::Size(px(20.)))
            .icon(Icon::new(Lucide::RefreshCw))
            .label("Refresh")
            .disabled(loading)
            .on_click(cx.listener(move |this, _, _, cx| this.fetch_playlist(&from, &playlist, cx)));
        let detail = server_playlist_detail(smart, shown, hidden, &host);
        list_page()
            .child(self.song_list_head(name, detail, vec![refresh], all, p, cx))
            .child(if count == 0 {
                div().flex_1().px_8().text_sm().text_color(p.on_surface_variant).child(no_rows_text(
                    fetched,
                    loading,
                    self.is_syncing(source),
                    self.shelves.is_read(source),
                ))
            } else {
                scrolling_list(list, &self.playlist_scroll, p)
            })
            .into_any_element()
    }

    fn albums_page(&self, p: Palette, cx: &mut Context<Self>) -> AnyElement {
        let grid = self.settings.albums_grid;
        let chips: Vec<_> = std::iter::once((None, "All sources".to_string()))
            .chain(self.shown_sources().map(|s| (Some(s.id.clone()), s.label().to_string())))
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
        // With one source shown there is nothing to choose from.
        let chips = (self.shown_sources().count() > 1).then_some(chips);
        let count = self.album_view.len();
        let columns = self.columns.max(1);

        let list = if grid {
            uniform_list(
                "album-grid",
                count.div_ceil(columns),
                cx.processor(move |this, range: Range<usize>, _, cx| {
                    let p = cx.m3();
                    let (columns, card) = (this.columns.max(1), this.card);
                    range
                        .map(|row| {
                            let cards: Vec<_> = (row * columns..((row + 1) * columns).min(this.album_view.len()))
                                .map(|n| {
                                    let album = this.album_view[n];
                                    let said = this.library.albums[album].artist.clone();
                                    this.album_menu(this.album_card_sized(album, said, card, p, cx), album, cx)
                                })
                                .collect();
                            // A card is its cover, 16 narrower than itself, and 76 of words and padding.
                            h_flex().h(px(card + 60.)).w_full().gap_2().items_start().children(cards)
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
                sorted_header("Albums", plural(count, "album"), p).child(
                    h_flex()
                        .gap_3()
                        .items_center()
                        .child(sort_control(
                            ("album-sort", "album-sort-back"),
                            &ALBUM_SORTS,
                            (self.own.album_sort, self.own.album_sort_back),
                            self.own.album_sort.said(self.own.album_sort_back),
                            |this, sort, back| {
                                (this.own.album_sort, this.own.album_sort_back) = (sort, back);
                                this.refresh_album_view();
                            },
                            cx,
                        ))
                        .child(icon_choice(
                            "album-layout",
                            &[(Lucide::LayoutGrid, "Grid"), (Lucide::List, "List")],
                            if grid { 0 } else { 1 },
                            cx.listener(|this, picked: &Vec<usize>, _, cx| {
                                this.settings.albums_grid = picked.first() != Some(&1);
                                this.save_settings();
                                cx.notify();
                            }),
                        )),
                ),
            )
            .children(chips.map(|chips| h_flex().flex_none().px_8().pb_4().gap_2().flex_wrap().children(chips)))
            .child(if count == 0 {
                div()
                    .flex_1()
                    .px_8()
                    .text_sm()
                    .text_color(p.on_surface_variant)
                    .child("No albums from this source yet.")
            } else {
                scrolling_list(list, &self.albums_scroll, p)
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
            .child(
                sorted_header("Artists", plural(self.artist_view.len(), "artist"), p).pb_4().child(sort_control(
                    ("artist-sort", "artist-sort-back"),
                    &ARTIST_SORTS,
                    (self.own.artist_sort, self.own.artist_sort_back),
                    self.own.artist_sort.said(self.own.artist_sort_back),
                    |this, sort, back| {
                        (this.own.artist_sort, this.own.artist_sort_back) = (sort, back);
                        this.refresh_artist_view();
                    },
                    cx,
                )),
            )
            .child(
                scrolling_list(
                uniform_list(
                    "artists",
                    self.artist_view.len(),
                    cx.processor(move |this, range: Range<usize>, _, cx| {
                        let p = cx.m3();
                        range.map(|n| this.artist_row(this.artist_view[n], p, cx)).collect::<Vec<_>>()
                    }),
                ),
                &self.artists_scroll,
                p,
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
        // What the page is sorted by is there to be seen.
        let by_tracks = self.own.artist_sort == ArtistSort::Songs;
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
            .child(cover(artist.picture.as_ref(), &artist.name, px(40.), px(20.)))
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
                    .child(if by_tracks {
                        plural(artist.albums.iter().map(|&album| self.library.albums[album].tracks.len()).sum(), "track")
                    } else {
                        plural(artist.albums.len(), "album")
                    }),
            )
    }

    /// An artist's page: a banner in the colours of their picture with the
    /// ways to play them, what their server says about them, their albums
    /// with the newest first, and their songs.
    fn artist_page(&self, name: &str, p: Palette, cx: &mut Context<Self>) -> AnyElement {
        use crate::artist::{self, MOST_ALBUMS, MOST_SONGS};
        let Some(artist) = self.library.artists.iter().find(|a| a.name == name) else {
            return empty_state(Lucide::MicVocal, "Artist not found", "It may have been removed from its source.", p)
                .into_any_element();
        };
        let albums = artist::albums_newest_first(&self.library, artist);
        let songs = artist::songs(&self.library, &albums);
        let secs: u32 = songs.iter().map(|&song| self.library.tracks[song].secs).sum();
        let sizes = artist::banner(self.pane.1);
        let buttons = self.song_buttons("artist-songs", songs.clone(), cx);

        // Behind the banner: the artist's picture, blurred to its colours, or
        // until there is one the two colours of their placeholder.
        let dark = Theme::global(cx).is_dark();
        // Under the panel's rounded corners.
        let behind = match self.artist_banner.drawn("banner", PANEL_CORNER, px(0.)) {
            Some(picture) => picture,
            // One is being made, or the theme is the black one, which has
            // no colour here even where there is no picture.
            None if artist.picture.is_some() || !artist::banner_in_colour(self.settings.theme) => {
                div().into_any_element()
            }
            None => {
                let hue = hue_of(&artist.name);
                let (near, far) = if dark { (0.30, 0.16) } else { (0.84, 0.72) };
                div()
                    .absolute()
                    .inset_0()
                    .rounded_t(PANEL_CORNER)
                    .bg(linear_gradient(
                        120.,
                        linear_color_stop(hsla(hue, 0.45, near, 1.), 0.),
                        linear_color_stop(hsla((hue + 0.08) % 1., 0.50, far, 1.), 1.),
                    ))
                    .into_any_element()
            }
        };
        let banner = div()
            .relative()
            .flex_none()
            .w_full()
            .h(px(sizes.height))
            .child(behind)
            // The lower part goes over into the page.
            .child(div().absolute().left_0().right_0().bottom_0().h(px(sizes.height * 0.7)).bg(linear_gradient(
                180.,
                linear_color_stop(p.surface.opacity(0.), 0.),
                linear_color_stop(p.surface, 1.),
            )))
            .child(
                div().absolute().top(px(24.)).left(px(24.)).rounded(px(20.)).bg(p.surface.opacity(0.35)).child(
                    back_button(self.back_label(), cx.listener(|this, _, window, cx| this.step_back(window, cx))),
                ),
            )
            .child(
                h_flex()
                    .absolute()
                    .left(px(32.))
                    .right(px(32.))
                    .bottom(px(20.))
                    .gap(px(28.))
                    .items_end()
                    .child(cover(artist.picture.as_ref(), &artist.name, px(sizes.picture), px(sizes.picture / 2.)))
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .gap(px(10.))
                            .pb(px(6.))
                            .child(
                                div()
                                    .font_family(DISPLAY_FONT)
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_size(px(sizes.name))
                                    .line_height(px(sizes.name + 4.))
                                    .truncate()
                                    .child(artist.name.clone()),
                            )
                            // The page's own text colour: the fainter one is too faint on a picture.
                            .child(div().text_sm().child(artist::counts(albums.len(), songs.len(), secs)))
                            .child(buttons),
                    ),
            );

        let about = self.biographies.of(name).map(|text| {
            let open = self.about_open;
            // The card is the pane less the page's padding and its own.
            let more = artist::runs_over(text, self.pane.0 - 108., 3).then(|| {
                div()
                    .id("about-more")
                    .text_sm()
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(p.primary)
                    .cursor_pointer()
                    .hover(|s| s.underline())
                    .child(if open { "Less" } else { "More" })
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.about_open = !this.about_open;
                        cx.notify();
                    }))
            });
            v_flex()
                .w_full()
                .px(px(22.))
                .py(px(18.))
                .gap_1()
                .rounded(px(20.))
                .bg(p.surface_container_low)
                .child(div().font_family(DISPLAY_FONT).text_lg().font_weight(FontWeight::MEDIUM).child("About"))
                .child(
                    div()
                        .text_sm()
                        .text_color(p.on_surface_variant)
                        .when(!open, |text| text.line_clamp(3).text_ellipsis())
                        .child(text.to_string()),
                )
                .children(more.map(|more| h_flex().child(more)))
        });

        let cards: Vec<_> = albums
            .iter()
            .take(MOST_ALBUMS)
            .map(|&album| {
                let (year, held) = (self.library.albums[album].year, self.library.albums[album].tracks.len());
                let card = self.album_card_saying(album, artist::album_line(year, held), p, cx);
                self.album_menu(card, album, cx)
            })
            .collect();
        let rows: Vec<_> = songs
            .iter()
            .take(MOST_SONGS)
            .enumerate()
            .map(|(n, &song)| {
                let queue = songs.clone();
                let row = self
                    .track_row(("artist-song", n), song, None, p)
                    .on_click(cx.listener(move |this, event: &ClickEvent, window, cx| this.clicked(queue.clone(), n, event.click_count(), window, cx)));
                self.track_menu(row, song, cx)
            })
            .collect();
        let note = |text: Option<String>| text.map(|text| div().px_1().text_sm().text_color(p.on_surface_variant).child(text));
        let more_albums = note(artist::cut_note(cards.len(), albums.len(), "album", "The others are on the Albums page."));
        let more_songs =
            note(artist::cut_note(rows.len(), songs.len(), "song", "Play, Shuffle and Add to queue take all of them."));

        ScrollPage { id: "artist", scroll: self.page_scroll.clone(), content: v_flex() }
            .child(banner)
            .child(
                v_flex()
                    .px_8()
                    .pt_6()
                    .pb_8()
                    .gap_8()
                    .children(about)
                    .child(section(
                        "Albums",
                        v_flex()
                            .w_full()
                            .min_w_0()
                            .gap_2()
                            .child(
                                h_flex()
                                    .id("artist-albums")
                                    .w_full()
                                    .gap_2()
                                    .track_scroll(&self.recent_scroll)
                                    .overflow_x_scroll()
                                    .children(cards),
                            )
                            .children(more_albums),
                    ))
                    .child(section("Songs", v_flex().children(rows).children(more_songs))),
            )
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
                            div().text_sm().text_color(p.on_surface_variant).child(if self.picks_source() {
                                "One source is shown at a time. What plays goes on when you pick another."
                            } else {
                                "Library, search and playback span every source."
                            }),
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
                                    .on_click(cx.listener(|this, _, window, cx| this.add_folder(window, cx))),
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
            // With one source there is nothing to show together.
            .children((cards.len() > 1).then(|| {
                div().p_4().rounded(px(16.)).bg(p.surface_container_low).child(self.several_sources_row(p, cx).body)
            }))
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
        // One at a time, a source is shown or not, and its switch counts for nothing.
        let (several, shown) = (self.settings.several_sources, self.shows(&id));
        let off = several && !shown;
        let count = self.synced.get(&id).map(|t| t.len());
        let (state, failed) = match self.status.get(&id) {
            _ if off => (count.map_or("Off".into(), |n| format!("{} hidden", plural(n, "track"))), false),
            Some(Status::Syncing) if count.is_some() => ("Updating…".to_string(), false),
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
        let open = source.has_libraries() && self.source_options.as_deref() == Some(id.as_str());

        let row = h_flex()
            .gap_4()
            .items_center()
            .child(source_sign(source, p))
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .when(off, |d| d.opacity(0.6))
                    .child(div().text_sm().font_weight(FontWeight::MEDIUM).child(source.label()))
                    .child(div().text_xs().text_color(p.on_surface_variant).truncate().child(source.location()))
                    .when(failed, |d| d.child(div().text_xs().text_color(p.error).child(state.clone())))
                    .when(failed && count.is_some(), |d| {
                        let said = self.shelves.said(&source.id, shelves::now());
                        d.child(div().text_xs().text_color(p.on_surface_variant).child(said))
                    }),
            )
            .when(!failed, |d| d.child(div().flex_none().text_sm().text_color(p.on_surface_variant).child(state)))
            .child(
                Button::new(SharedString::from(format!("rescan-{id}")))
                    .ghost()
                    .rounded(ButtonRounded::Size(px(20.)))
                    .label("Rescan")
                    .disabled(syncing || !shown)
                    .on_click(cx.listener({
                        let source = source.clone();
                        move |this, _, _, cx| this.sync(source.clone(), cx)
                    })),
            )
            .when(source.has_libraries(), |d| {
                let id = id.clone();
                d.child(
                    Button::new(SharedString::from(format!("options-{id}")))
                        .ghost()
                        .rounded(ButtonRounded::Size(px(20.)))
                        .label("Options")
                        .selected(open)
                        .on_click(cx.listener(move |this, _, _, cx| this.toggle_source_options(&id, cx))),
                )
            })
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
            .when(several, |d| {
                d.child(
                    Switch::new(SharedString::from(format!("enable-{id}")))
                        .checked(shown)
                        .accessibility_label(format!("Show songs from {} {}", source.label(), source.location()))
                        .on_click(cx.listener({
                            let id = id.clone();
                            move |this, on: &bool, window, cx| this.enable_source(&id, *on, window, cx)
                        })),
                )
            })
            .when(self.picks_source(), |d| d.child(self.show_or_shown(source, shown, p, cx)));
        v_flex()
            .p_4()
            .gap_4()
            .rounded(px(16.))
            .bg(p.surface_container_low)
            .child(row)
            .when(open, |d| d.child(self.library_options(source, p, cx)))
    }

    /// What stands in the place of a source's switch while one is shown at a
    /// time: that it is the one, or a button that makes it so.
    fn show_or_shown(&self, source: &SourceConfig, shown: bool, p: Palette, cx: &mut Context<Self>) -> Div {
        let id = source.id.clone();
        // As wide either way, so that the buttons of all cards stand in line.
        h_flex().flex_none().w(px(84.)).justify_end().child(if shown {
            h_flex()
                .gap_1()
                .items_center()
                .text_sm()
                .font_weight(FontWeight::MEDIUM)
                .text_color(p.primary)
                .child(Icon::new(IconName::Check).small())
                .child("Shown")
                .into_any_element()
        } else {
            Button::new(SharedString::from(format!("show-{id}")))
                .outline()
                .rounded(ButtonRounded::Size(px(20.)))
                .label("Show")
                .accessibility_label(format!("Show songs from {} {}", source.label(), source.location()))
                .on_click(cx.listener(move |this, _, window, cx| this.show_source(&id, window, cx)))
                .into_any_element()
        })
    }

    /// The switches for which of a server's libraries to show.
    fn library_options(&self, source: &SourceConfig, p: Palette, cx: &mut Context<Self>) -> Div {
        let quiet = |text: String| div().text_sm().text_color(p.on_surface_variant).child(text);
        let list = v_flex()
            .pl(px(56.))
            .gap_3()
            .child(
                v_flex()
                    .gap_1()
                    .child(div().text_sm().font_weight(FontWeight::MEDIUM).child("Libraries"))
                    .child(div().text_xs().text_color(p.on_surface_variant).child(
                        "Songs in a library that is off stay out of your tracks, albums, artists, search and \
                         shuffle. The server's playlists still play them.",
                    )),
            );
        match self.server_libraries.get(&source.id) {
            None if self.fetching.contains(&libraries_request(&source.id)) => list.child(quiet("Loading…".into())),
            None => list.child(quiet("Not loaded yet.".into())),
            Some(Err(err)) => list.child(div().text_sm().text_color(p.error).child(err.clone())),
            Some(Ok(libraries)) if libraries.is_empty() => {
                list.child(quiet("This server does not list any libraries.".into()))
            }
            Some(Ok(libraries)) => list.children(libraries.iter().map(|library| {
                let (id, of) = (source.id.clone(), library.id.clone());
                h_flex()
                    .gap_4()
                    .items_center()
                    .justify_between()
                    .child(div().min_w_0().truncate().text_sm().child(library.name.clone()))
                    .child(
                        Switch::new(SharedString::from(format!("library-{id}-{of}")))
                            .checked(!source.hidden_libraries.contains(&of))
                            .accessibility_label(format!("Show songs from the library {}", library.name))
                            .on_click(cx.listener(move |this, on: &bool, _, cx| this.show_library(&id, &of, *on, cx))),
                    )
            })),
        }
    }

    // ---- Now playing ---------------------------------------------------

    fn player_bar(&self, p: Palette, cx: &mut Context<Self>) -> impl IntoElement {
        let track = self.current();
        let idle = track.is_none();
        let secs = track.map(|t| t.secs).unwrap_or(0);
        let (led, going) = (self.company.leads() || self.watches(), self.is_going());
        let along = self.along_pill("bar-leave-along", p, cx);
        let source = track.and_then(|t| self.source(&t.source_id)).filter(|_| along.is_none()).map(|s| s.label());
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
                                .child(if self.waits { "Loading…".to_string() } else { t.artist.clone() }),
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
                                    .selected(self.is_shuffled() && !led)
                                    .disabled(led)
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.toggle_shuffle(cx);
                                    })),
                            )
                            .child(
                                icon_button("previous", Lucide::SkipBack, "Previous")
                                    .disabled(idle || led)
                                    .on_click(cx.listener(|this, _, window, cx| this.previous(window, cx))),
                            )
                            .child(
                                // A fixed slot: the button changes shape inside it, so its
                                // neighbours never move.
                                h_flex().w(px(72.)).flex_none().justify_center().child(
                                Button::new("play")
                                    .primary()
                                    .large()
                                    .rounded(ButtonRounded::Size(if going { px(20.) } else { px(14.) }))
                                    .w(if going { px(72.) } else { px(48.) })
                                    .h(px(40.))
                                    .icon(Icon::new(if going { IconName::Pause } else { IconName::Play }))
                                    .tooltip(if going { "Pause" } else { "Play" })
                                    .disabled(
                                        idle || (self.loading && !self.shares()) || self.company.has_paused() || self.watches(),
                                    )
                                    .on_click(cx.listener(|this, _, window, cx| this.toggle_play(window, cx))),
                                ),
                            )
                            .child(
                                icon_button("next", Lucide::SkipForward, "Next")
                                    .disabled(idle || led)
                                    .on_click(cx.listener(|this, _, window, cx| this.next(false, window, cx))),
                            )
                            .child(
                                icon_button(
                            "repeat",
                            if self.repeats() == Repeat::One { Lucide::Repeat1 } else { Lucide::Repeat },
                            match self.repeats() {
                                Repeat::Off => "Repeat is off",
                                Repeat::All => "Repeating the queue",
                                Repeat::One => "Repeating this track",
                            },
                        )
                                    .selected(self.repeats() != Repeat::Off && !led)
                                    .disabled(led)
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.cycle_repeat(cx);
                                    })),
                            ),
                    )
                    .child(
                        h_flex().w_full().max_w(px(560.)).gap_3().items_center().map(|row| match self.watches() {
                            // There is no progress of anything that plays here.
                            true => row
                                .justify_center()
                                .text_xs()
                                .text_color(p.on_surface_variant)
                                .child(Icon::new(Lucide::Film).small().text_color(p.primary))
                                .child(div().min_w_0().truncate().child(format!("{}. sympHH only plays music.", symphh_engine::together::WATCHES))),
                            false => row
                                .child(time_label(format_time(self.elapsed), p).text_right())
                                .child(div().flex_1().child(bar_seek))
                                .child(time_label(if secs == 0 { "–".into() } else { format_time(secs) }, p)),
                        }),
                    ),
            )
            .child(
                h_flex()
                    .w(px(320.))
                    .justify_end()
                    .gap_3()
                    .items_center()
                    .children(along)
                    .when_some(source, |d, label| d.child(chip(label, p)))
                    .child(self.mute_button("bar-mute", cx))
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
                .relative()
                .rounded(PANEL_CORNER)
                .bg(p.surface)
                .overflow_hidden()
                .child(page)
                .child(corner_cover(false, PANEL_CORNER, p.surface_container))
                .child(corner_cover(true, PANEL_CORNER, p.surface_container))
                .children(self.notice_card(p, cx)),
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
            let wait = seek_redraw(every_frame, width, secs, shell.speed());
            // A track that is still arriving shows how far it has come, also
            // while it stands still.
            let arrives = (shell.coming || shell.loading).then_some(Duration::from_millis(100));
            let wait = [wait.filter(|_| moving), arrives].into_iter().flatten().min();
            (shell.wavy_seek(id, cell, p, cx).into_any_element(), wait)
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
        let (part, me) = (self.part, cx.entity_id());
        let drawn = self.shell.update(cx, |shell, cx| {
            // The covers this part showed until now may go, unless it shows them again.
            shell.covers.update(cx, |covers, _| covers.redrawn(me));
            match part {
                Part::Rail => (h_flex().child(shell.nav_rail(p, cx)), None),
                Part::Page => (v_flex().child(shell.page(p, cx)), None),
                Part::Side => {
                    if shell.settings.player_panel == PlayerPanel::Lyrics {
                        shell.follow_lyrics(window);
                    }
                    if shell.settings.player_panel == PlayerPanel::Queue {
                        shell.scroll_to_drag(window, cx);
                    }
                    (h_flex().children(shell.side_panel(p, cx)), shell.lyrics_wait())
                }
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
        // What is drawn here and not in a part of its own shows its covers afresh.
        let me = cx.entity_id();
        self.covers.update(cx, |covers, _| covers.redrawn(me));
        let p = cx.m3();
        let wide = f32::from(window.viewport_size().width);
        // Rail 88 + pane margin 12 + the page's padding 4 + the list's 44 leave this for the grid of albums.
        let room = wide - 88. - 12. - 4. - 44.;
        (self.columns, self.card) = album_grid(room);
        self.arrange_results(room, window, cx);
        self.home_room = crate::home::room(wide);
        // The now-playing page has its own controls, so the bottom bar steps aside for it.
        let immersive = self.view == View::Player
            && self.current().is_some()
            && self.search.read(cx).value().trim().is_empty();
        // Title bar 52 above; player bar 96 (or a 12 margin) below; rail 88 and margin 12 beside.
        let viewport = window.viewport_size();
        let below = if immersive { 12. } else { 96. };
        self.pane = (f32::from(viewport.width) - 100., f32::from(viewport.height) - 52. - below);
        if !self.visualizer_open {
            self.tend_banners(window, cx);
        }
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
        // Nor anything to tell of.
        if self.audio_info_open && self.current().is_none() {
            self.audio_info_open = false;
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
            visual::Feel::of(&self.own).follow(&mut self.levels, self.analyzer.levels(), seconds);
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
            // Time moves on while music plays, a little quicker when it is loud.
            // The backdrop drifts by it, and with rotation switched on the ring
            // styles turn by it: a full turn about every 50 seconds.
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
            let layout = self.settings.visual_layout;
            let place = across(layout.ring);
            self.visual_ring_at = crate::visualizer::glide(self.visual_ring_at, place, seconds, 9., 9.);
            let sung = match &self.lyrics {
                Lyrics::Ready(lines) if lines.iter().any(|line| line.at.is_some()) => {
                    Some(current_lyric(lines, self.lyric_position()).map_or(-1., |line| line as f32))
                }
                _ => None,
            };
            self.visual_lyric_at = sung.map(|line| match self.visual_lyric_at {
                Some(at) => crate::visualizer::glide(at, line, seconds, 8., 3.5),
                None => line,
            });
            // The drawing makes room for the lyrics only while there are some
            // to show, and takes it back for a song without. Whether a song
            // has any is not known while they are looked for.
            let lyrics = match &self.lyrics {
                _ if !self.settings.visual_lyrics => Some(false),
                Lyrics::Unloaded | Lyrics::Loading => None,
                _ => Some(sung.is_some()),
            };
            if sung.is_some() {
                self.visual_lyrics_were = self.visual_lyric_kind();
            }
            // Where the ring stands without lyrics. Set to have them beside
            // it and with none to show, it has nothing to keep to its side
            // for and takes the middle. With lyrics it is not seen there, and
            // while they are looked for it stays where it is.
            let beside = matches!(layout.lyrics, LyricPlace::Left | LyricPlace::Right);
            let alone = match lyrics {
                _ if !(self.settings.visual_lyrics && beside) => Some(place),
                Some(false) => Some(0.),
                _ => None,
            };
            // What the visualiser opens with is not worth a glide: the song's
            // lyrics are mostly at hand a few frames later.
            let at_once = now.duration_since(self.visual_opened) < Self::VISUAL_SETTLES;
            if let Some(alone) = alone {
                // Nor is a place the ring is not seen at, the lyrics having all of their room.
                let unseen = self.visual_lyric_room.share() >= 1.;
                self.visual_ring_alone = match at_once || unseen {
                    true => alone,
                    false => crate::visualizer::glide(self.visual_ring_alone, alone, seconds, 9., 9.),
                };
            }
            let making = self.visual_lyric_room.step(lyrics, seconds, at_once);
            let gliding = self.visual_ring_at != place || alone.is_some_and(|alone| self.visual_ring_alone != alone);
            if gliding || making || self.visual_lyric_at != sung {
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
        if self.view == View::Settings {
            self.show_equaliser(window, cx);
        }
        // The visualiser covers the whole window, so nothing under it is built.
        let covered = self.visualizer_open;
        let main = (!covered).then(|| self.main_area(immersive, p, cx));
        let title = (!covered).then(|| self.title_bar(p, cx).into_any_element());
        let bar = if covered { None } else { self.sliding_bar(immersive, p, cx) };
        let visualizer = self.visualizer_open.then(|| self.visualizer_view(window, p, cx).into_any_element());
        let company = if covered { None } else { self.company_panel(p, cx) };
        let switcher = if covered { None } else { self.source_panel(p, cx) };
        let doubt = self.lost_dialog(p, cx);
        let finder = self.equaliser.finder.as_ref().map(|finder| self.finder_dialog(finder, p, cx).into_any_element());
        let picker = self.adding.clone().map(|tracks| self.playlist_picker(&tracks, p, cx).into_any_element());
        let shortcuts = self.show_shortcuts.then(|| self.shortcuts_overlay(p, cx).into_any_element());
        let dictionaries =
            self.dictionary_choice.clone().map(|choice| self.dictionary_card(&choice, p, cx).into_any_element());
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
            // Every cover and picture drawn in the window is kept by this, within its budget.
            .image_cache(self.covers.clone())
            .key_context("Shell")
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::queue_key))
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
                // The Settings page has a search of its own.
                let field = if this.on_settings(cx) { this.settings_search.clone() } else { this.search.clone() };
                field.update(cx, |input, cx| input.focus(window, cx));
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
            .children(company)
            .children(switcher)
            .children(picker)
            .children(doubt)
            .children(finder)
            .children(shortcuts)
            .children(dictionaries)
    }
}

fn single(value: SliderValue) -> f32 {
    match value {
        SliderValue::Single(v) | SliderValue::Range(_, v) => v,
    }
}

/// `text`, cut to `most` characters at most, the last of them an ellipsis.
fn shortened(text: &str, most: usize) -> String {
    if text.chars().count() <= most {
        return text.to_string();
    }
    let kept: String = text.chars().take(most.saturating_sub(1)).collect();
    format!("{}…", kept.trim_end())
}

/// How many tracks a list shows, and how many of its own it can't.
fn track_count(shown: usize, hidden: usize) -> String {
    let count = plural(shown, "track");
    if hidden > 0 { format!("{count} · {hidden} not available right now") } else { count }
}

/// The line under the name of one of the user's own playlists. `elsewhere` is
/// how many of its songs are of sources that are not shown.
fn own_playlist_detail(shown: usize, hidden: usize, elsewhere: usize) -> String {
    let count = track_count(shown, hidden);
    if elsewhere > 0 { format!("{count} · {elsewhere} from other sources") } else { count }
}

/// What the page of the liked songs, or else of one of the user's own
/// playlists, says in place of rows. `elsewhere`: songs of sources that are
/// not shown are in it.
fn empty_list_text(liked: bool, elsewhere: bool) -> &'static str {
    match (liked, elsewhere) {
        (true, true) => {
            "No liked songs from this source yet. Press L while a track plays, or right-click a track and choose Like."
        }
        (true, false) => "No liked songs yet. Press L while a track plays, or right-click a track and choose Like.",
        (false, true) => {
            "No tracks from this source in this playlist. Show the source its other tracks are from to see them."
        }
        (false, false) => "This playlist is empty. Right-click a track or album and choose Add to it.",
    }
}

/// What `Shell::fetching` holds while a server playlist's songs are asked for.
fn playlist_request(source: &str, playlist: &str) -> String {
    format!("{source}\n{playlist}")
}

/// What `Shell::fetching` holds while a server is asked for its libraries.
fn libraries_request(source: &str) -> String {
    format!("{source}\n\nlibraries")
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

/// Whether the choice of interface size is shown: where it does something,
/// which is Windows. A development build shows it anywhere when asked, to
/// look at the row.
fn interface_size_offered() -> bool {
    cfg!(windows) || (cfg!(debug_assertions) && std::env::var_os("SYMPHH_SHOW_INTERFACE_SIZE").is_some())
}

/// How the grid of albums fills a list `room` wide: how many cards go in a
/// row, and how wide each is. As many as fit at their usual width of 184
/// with 8 between them; what would be left over at the right is shared
/// among them, so that a row ends where the list does.
fn album_grid(room: f32) -> (usize, f32) {
    const CARD: f32 = 184.;
    const GAP: f32 = 8.;
    let columns = (((room + GAP) / (CARD + GAP)).floor() as usize).max(1);
    (columns, (room + GAP) / columns as f32 - GAP)
}

/// A field to search with: a glass, what is typed, and a cross to empty it.
fn search_box(input: &Entity<InputState>, width: Pixels, p: Palette) -> Div {
    h_flex().w(width).h(px(36.)).px_3().rounded_full().bg(p.surface_container_high).child(
        Input::new(input)
            .appearance(false)
            .cleanable(true)
            .prefix(Icon::new(IconName::Search).small().text_color(p.on_surface_variant)),
    )
}

/// How much of something has arrived: a line that fills, and the percentage.
fn progress_line(percent: u8, width: Pixels, p: Palette) -> Div {
    let filled = div().h_full().w(relative(f32::from(percent) / 100.)).rounded_full().bg(p.primary);
    h_flex()
        .gap_2()
        .child(div().flex_none().w(width).h(px(4.)).rounded_full().overflow_hidden().bg(p.secondary_container).child(filled))
        .child(div().min_w(px(32.)).text_xs().text_right().text_color(p.on_surface_variant).child(format!("{percent} %")))
}

/// How far the download of an update is, in the title bar.
fn update_progress(version: &str, got: u64, size: u64, p: Palette) -> impl IntoElement + use<> {
    let says = SharedString::from(format!("Downloading sympHH {version}: {}", crate::update::amount(got, size)));
    h_flex()
        .id("update-progress")
        .role(Role::ProgressIndicator)
        .aria_label(says.clone())
        .occlude()
        .h(px(32.))
        .px_3()
        .gap_2()
        .rounded_full()
        .bg(p.surface_container_high)
        .child(Icon::new(Lucide::Download).with_size(px(14.)).text_color(p.on_surface_variant))
        .child(progress_line(crate::update::percent(got, size), px(56.), p))
        .tooltip(move |window, cx| gpui_kit::component::tooltip::Tooltip::new(says.clone()).build(window, cx))
}

/// How round the corners of the page's panel are.
const PANEL_CORNER: Pixels = px(24.);

/// What lies outside a rounded top corner of the page's panel, painted over
/// the page. The panel clips what scrolls in it to a rectangle, not to its
/// rounding, so a picture that reaches its edges, as an artist's banner
/// does, would fill the corner square once it has scrolled past it.
fn corner_cover(right: bool, radius: Pixels, colour: Hsla) -> impl IntoElement {
    let cover = canvas(
        |_, _, _| (),
        move |bounds, _, window, _| {
            let top = bounds.top();
            let (edge, inward) = if right { (bounds.right(), -radius) } else { (bounds.left(), radius) };
            // The corner's square, less the quarter circle the panel fills.
            let mut shape = PathBuilder::fill();
            shape.move_to(point(edge, top + radius));
            shape.line_to(point(edge, top));
            shape.line_to(point(edge + inward, top));
            shape.arc_to(point(radius, radius), px(0.), false, right, point(edge, top + radius));
            shape.close();
            if let Ok(path) = shape.build() {
                window.paint_path(path, colour);
            }
        },
    )
    .absolute()
    .top_0()
    .size(radius);
    if right { cover.right_0() } else { cover.left_0() }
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

/// The title of a page that can be sorted, and how much is on it. The control
/// that sorts it goes beside them, or under them where that is too narrow.
fn sorted_header(title: &'static str, detail: String, p: Palette) -> Div {
    h_flex().flex_none().flex_wrap().px_8().pt_8().pb_3().gap_x_4().gap_y_3().items_end().justify_between().child(
        v_flex().gap_1().child(headline(title)).child(div().text_sm().text_color(p.on_surface_variant).child(detail)),
    )
}

/// The orders of a page, and an arrow that turns the chosen one round. Another
/// order starts out the way it is named. `said`: which way round it is now.
fn sort_control<T: Copy + PartialEq + 'static>(
    (id, arrow): (&'static str, &'static str),
    sorts: &[(T, &'static str)],
    (sort, back): (T, bool),
    said: &'static str,
    on_pick: impl Fn(&mut Shell, T, bool) + Copy + 'static,
    cx: &mut Context<Shell>,
) -> Div {
    let pick = move |this: &mut Shell, sort: T, back: bool, cx: &mut Context<Shell>| {
        on_pick(this, sort, back);
        this.save_own();
        cx.notify();
    };
    let picked = cx.listener(move |this, picked: &T, _, cx| {
        if *picked != sort {
            pick(this, *picked, false, cx);
        }
    });
    h_flex()
        .gap_1()
        .items_center()
        .child(
            icon_button(arrow, Icon::new(if back { IconName::ArrowUp } else { IconName::ArrowDown }), said)
                .on_click(cx.listener(move |this, _, _, cx| pick(this, sort, !back, cx))),
        )
        .child(choices(id, sorts, sort, true, picked))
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

/// How far the styles drawn around the cover are turned: by `turn` when
/// rotation is switched on, and not at all otherwise, which leaves them
/// upright and the same on both sides.
fn ring_turn(rotate: bool, turn: f32) -> f32 {
    if rotate { turn } else { 0. }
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
                let angle = drawing::angle_at(i, total, turn);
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
    /// How far the styles drawn around the cover have turned, in radians.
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
            Motion::Halo(past) => drawing::paint_halo(past, bounds, radius, *turn, ink, *p, window),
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

/// Which of `STREAMING_BITRATES` a bitrate is: its place on the slider.
fn bitrate_place(kbps: u32) -> usize {
    STREAMING_BITRATES.iter().position(|stop| *stop == kbps).unwrap_or(3)
}

/// The copy to ask a track's server for in place of the song's own file.
/// `wanted` is what the streaming settings ask for; `server` says the track's
/// source is one that converts; `failed` that a copy of this song was no use
/// earlier in this run. A song that is small already is fetched as it is.
fn copy_to_ask(wanted: Option<Conversion>, track: &Track, server: bool, failed: bool) -> Option<Conversion> {
    wanted.filter(|copy| server && !failed && copy.wanted_for(track))
}

/// A track's audio that was fetched and opened.
struct Opened {
    audio: anyhow::Result<Audio>,
    song: Song,
    arrived: sources::Arrived,
}

/// Decode the beginning of what was fetched. Not for the thread that draws:
/// more of the song may have to come first. `stop` ends that.
fn open_song(fetched: Fetched, stop: &AtomicBool) -> Opened {
    let Fetched { song, arrived } = fetched;
    Opened { audio: song.open_unless(stop), song, arrived }
}

/// Whether a song that was fetched as `asked` is what would be fetched
/// `now`. The streaming settings can change while a song is on its way, or
/// waits to follow the playing one.
fn still_wanted(asked: Option<Conversion>, now: Option<Conversion>) -> bool {
    asked == now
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
fn panel_frame(title: impl Into<SharedString>, detail: String, action: Option<AnyElement>, p: Palette) -> Div {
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
                    .child(div().font_family(DISPLAY_FONT).text_lg().font_weight(FontWeight::MEDIUM).truncate().child(title.into()))
                    .child(div().text_sm().text_color(p.on_surface_variant).truncate().child(detail)),
            )
            .children(action),
    )
}

/// The line under "Lyrics": where they are from, and whether they fit. Ones
/// `timed` to a `longer` version of the song say so, since they run behind
/// it until they are fitted; ones `moved` by hand say that instead.
fn lyrics_detail(detail: &str, timed: bool, longer: bool, moved: bool) -> String {
    if moved {
        format!("{detail} · adjusted")
    } else if timed && longer && detail.starts_with("Timed ·") {
        "Timed to a longer version".into()
    } else {
        detail.to_string()
    }
}

/// Whether the dialog for the lyrics' timing is there to be seen: open, on
/// the now-playing page, with its Lyrics panel showing and the visualiser
/// not over it.
fn timing_on_screen(open: bool, on_player: bool, visualizer: bool, panel: PlayerPanel) -> bool {
    open && on_player && !visualizer && panel == PlayerPanel::Lyrics
}

/// How much of the fade at the top of a list shows when the list is
/// `scrolled` so many pixels: none at rest, where the first row is whole,
/// and all of it once a row is well under what stands above the list.
fn list_fade(scrolled: f32) -> f32 {
    (scrolled / 32.).clamp(0., 1.)
}

/// A virtual list with a scrollbar beside it. Scrolled, its rows dissolve
/// into the page at the top: cut off in a line, they looked sliced under
/// whatever stands above the list.
fn scrolling_list(list: UniformList, handle: &UniformListScrollHandle, p: Palette) -> Div {
    let scrolled = -f32::from(handle.0.borrow().base_handle.offset().y);
    list_frame(list.track_scroll(handle).size_full().pl_5().pr_6(), scrolled, Scrollbar::vertical(handle), p)
}

/// What is around such a list that is `scrolled` so many pixels.
fn list_frame(list: impl IntoElement, scrolled: f32, scrollbar: Scrollbar, p: Palette) -> Div {
    let fade = list_fade(scrolled);
    div()
        .relative()
        .flex_1()
        .min_h_0()
        .w_full()
        .child(list)
        // Painted over the rows and clear of the scrollbar; it takes no clicks.
        .children((fade > 0.).then(|| {
            div().absolute().top_0().left_0().right_4().h(px(28.)).bg(linear_gradient(
                180.,
                linear_color_stop(p.surface.opacity(fade), 0.),
                linear_color_stop(p.surface.opacity(0.), 1.),
            ))
        }))
        .child(scrollbar)
}

/// One choice out of a few, as a rounded track with a pill for each: the
/// chosen one filled, the others plain. The same look as the switcher of the
/// now-playing page, with words where that one has icons.
#[derive(IntoElement)]
struct Choice {
    id: &'static str,
    labels: Vec<&'static str>,
    /// An icon for each, to show in place of its name, which is then the
    /// tooltip. Empty: the names are shown.
    icons: Vec<Lucide>,
    chosen: Option<usize>,
    usable: bool,
    /// The pills share the track's width evenly, where it is given more
    /// than it needs.
    even: bool,
    on_pick: Rc<dyn Fn(&Vec<usize>, &mut Window, &mut App)>,
    style: StyleRefinement,
}

impl Styled for Choice {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl RenderOnce for Choice {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let p = cx.m3();
        let pills = self.labels.iter().enumerate().map(|(n, label)| {
            let pill = Button::new((self.id, n)).rounded(ButtonRounded::Size(px(18.))).h(px(36.)).disabled(!self.usable);
            let pill = match self.icons.get(n) {
                Some(icon) => pill.w(px(44.)).icon(Icon::new(*icon)).tooltip(*label),
                None => pill.px_3().label(*label),
            };
            let pill = if self.chosen == Some(n) { pill.primary() } else { pill.ghost() };
            let on_pick = self.on_pick.clone();
            pill.when(self.even, |pill| pill.flex_1()).on_click(move |_, window, cx| on_pick(&vec![n], window, cx))
        });
        let mut track = h_flex().flex_none().p_1().gap_0p5().rounded(px(22.)).bg(p.surface_container_high).children(pills);
        track.style().refine(&self.style);
        track
    }
}

/// One choice out of a few, by its place among `labels`.
fn segmented(
    id: &'static str,
    labels: &[&'static str],
    selected: usize,
    on_pick: impl Fn(&Vec<usize>, &mut Window, &mut App) + 'static,
) -> Choice {
    Choice {
        id,
        labels: labels.to_vec(),
        icons: Vec::new(),
        chosen: Some(selected),
        usable: true,
        even: false,
        on_pick: Rc::new(on_pick),
        style: StyleRefinement::default(),
    }
}

/// One choice out of a few that are told apart by an icon, by its place
/// among `options`. Each has its name as a tooltip.
fn icon_choice(
    id: &'static str,
    options: &[(Lucide, &'static str)],
    selected: usize,
    on_pick: impl Fn(&Vec<usize>, &mut Window, &mut App) + 'static,
) -> Choice {
    Choice {
        icons: options.iter().map(|(icon, _)| *icon).collect(),
        ..segmented(id, &options.iter().map(|(_, name)| *name).collect::<Vec<_>>(), selected, on_pick)
    }
}

/// One of `options`, each a value and its name.
fn choices<T: Copy + PartialEq + 'static>(
    id: &'static str,
    options: &[(T, &'static str)],
    selected: T,
    usable: bool,
    on_pick: impl Fn(&T, &mut Window, &mut App) + 'static,
) -> Choice {
    let values: Vec<T> = options.iter().map(|(value, _)| *value).collect();
    Choice {
        id,
        labels: options.iter().map(|(_, label)| *label).collect(),
        icons: Vec::new(),
        chosen: values.iter().position(|value| *value == selected),
        usable,
        // Of equal width where the track is given more room than it needs.
        even: true,
        on_pick: Rc::new(move |picked: &Vec<usize>, window: &mut Window, cx: &mut App| {
            if let Some(value) = picked.first().and_then(|&n| values.get(n)) {
                on_pick(value, window, cx);
            }
        }),
        style: StyleRefinement::default(),
    }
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

/// What stands at the right of a setting. The names of its choices are words
/// the setting is found by.
trait SettingControl: IntoElement {
    fn words(&self) -> String {
        String::new()
    }
}

impl SettingControl for Choice {
    fn words(&self) -> String {
        self.labels.join(" ")
    }
}

impl SettingControl for Switch {}
impl SettingControl for Button {}
impl SettingControl for Div {}
impl SettingControl for AnyElement {}

/// A setting as the Settings page draws it, and what its search finds it by.
struct Setting {
    words: Words,
    body: Div,
    /// How far it keeps from the settings above and below. Of two that differ,
    /// the wider counts.
    gap: Pixels,
}

impl Setting {
    fn new(words: &[&str], body: Div) -> Self {
        Self { words: Words::new(words), body, gap: px(20.) }
    }

    /// More words to find it by, which its row does not say in so many words.
    fn also(mut self, words: &str) -> Self {
        self.words.add(words);
        self
    }

    /// Something more that belongs to it, under its row.
    fn below(mut self, part: impl IntoElement) -> Self {
        self.body = v_flex().gap_5().child(self.body).child(part);
        self
    }

    fn apart(mut self, gap: Pixels) -> Self {
        self.gap = gap;
        self
    }
}

/// What is on the Settings page, one below the other: in the middle of a page
/// wider than this, or a switch would be a long way from what it is for.
fn settings_column() -> Div {
    v_flex().w_full().max_w(px(960.)).mx_auto().flex_grow_1().gap_8()
}

/// One row on the Settings page: label and detail on the left, control on the right.
fn setting_row(
    label: impl Into<SharedString>,
    detail: impl Into<SharedString>,
    control: impl SettingControl,
    p: Palette,
) -> Setting {
    let (label, detail) = (label.into(), detail.into());
    let words = Words::new(&[&label, &detail, &control.words()]);
    let body = h_flex()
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
        .child(control);
    Setting { words, body, gap: px(20.) }
}

/// Settings that stand together on one of `SETTINGS_TABS`, under a heading.
struct SettingsCard {
    tab: &'static str,
    title: Option<&'static str>,
    settings: Vec<Setting>,
}

impl SettingsCard {
    fn new(tab: &'static str, title: &'static str) -> Self {
        Self { tab, title: Some(title), settings: Vec::new() }
    }

    fn untitled(tab: &'static str) -> Self {
        Self { tab, title: None, settings: Vec::new() }
    }

    fn child(mut self, setting: Setting) -> Self {
        self.settings.push(setting);
        self
    }

    fn children(mut self, settings: impl IntoIterator<Item = Setting>) -> Self {
        self.settings.extend(settings);
        self
    }

    /// The card with only what `query` finds in it, if that is anything. The
    /// card's heading and its tab's name find all of it.
    fn found(mut self, query: &str) -> Option<Self> {
        let (tab, title) = (self.tab, self.title.unwrap_or_default());
        self.settings.retain_mut(|setting| {
            setting.words.add(title);
            setting.words.add(tab);
            setting.words.found_by(query)
        });
        (!self.settings.is_empty()).then_some(self)
    }

    /// `searching`: it stands among cards of other tabs, so it says which
    /// tab it is from.
    fn draw(self, searching: bool, p: Palette) -> Div {
        let title = self.title.or(searching.then_some(self.tab));
        let from = (searching && title != Some(self.tab)).then_some(self.tab);
        // A heading keeps its distance, however close the settings stand.
        let mut above = title.map(|_| px(20.));
        let settings = self.settings.into_iter().map(|setting| {
            let gap = above.map_or(px(0.), |above| above.max(setting.gap));
            above = Some(setting.gap);
            setting.body.mt(gap)
        });
        v_flex()
            .p_5()
            .rounded(px(16.))
            .bg(p.surface_container_low)
            .children(title.map(|title| {
                h_flex()
                    .items_end()
                    .gap_2()
                    .child(div().font_family(DISPLAY_FONT).text_lg().font_weight(FontWeight::MEDIUM).child(title))
                    // Raised by what the smaller type is lower by, onto the heading's line.
                    .children(from.map(|tab| div().pb(px(1.)).text_sm().text_color(p.on_surface_variant).child(tab)))
            }))
            .children(settings)
    }
}

/// The Shortcuts tab: every key and what it does.
fn shortcut_settings(step: u32) -> SettingsCard {
    SettingsCard::new("Shortcuts", "Keyboard shortcuts").children(SHORTCUTS.iter().map(|(keys, what)| {
        let what = shortcut_does(what, step);
        let row = h_flex()
            .justify_between()
            .items_center()
            .child(div().child(what.clone()))
            .children(Keystroke::parse(keys).ok().map(Kbd::new));
        Setting::new(&[&what, keys], row).apart(px(12.))
    }))
}

/// A part of a page under a heading.
fn section_named(title: &'static str, content: impl IntoElement) -> Div {
    v_flex()
        .w_full()
        .min_w_0()
        .gap_3()
        .child(div().font_family(DISPLAY_FONT).text_lg().font_weight(FontWeight::MEDIUM).child(title))
        .child(content)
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

/// What stands in place of a page while the library is read.
fn reading_library(p: Palette) -> AnyElement {
    empty_state(Lucide::Disc3, "Reading your library…", "This can take a while the first time.", p).into_any_element()
}

fn back_button(
    label: SharedString,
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

/// The sign of a source: a folder on this computer, or a server.
fn source_sign(source: &SourceConfig, p: Palette) -> Div {
    let icon = if matches!(source.kind, SourceKind::Local { .. }) { Lucide::HardDrive } else { Lucide::Server };
    div()
        .size(px(40.))
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .rounded_full()
        .bg(p.secondary_container)
        .child(Icon::new(icon).small().text_color(p.on_secondary_container))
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

/// How far the slider of the volume and of the speed comes out beside them on
/// the now-playing page.
const SLIDER_OUT: Pixels = px(140.);

/// How much of its colour the seek bar's line keeps where the track is not here
/// yet.
const YET_TO_COME: f32 = 0.4;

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

/// Every file in the cover cache that something may still show: the covers of
/// the songs read from each source and of those in the queue, the covers
/// albums may get from elsewhere, and artists' pictures with the collages
/// made of them, also the ones still being made.
fn covers_in_use<'a>(
    synced: &'a HashMap<String, Vec<Track>>,
    library: &Library,
    queue: impl IntoIterator<Item = &'a Track>,
) -> HashSet<PathBuf> {
    let songs = synced.values().flatten().chain(queue).filter_map(|track| track.cover.as_ref());
    let albums = library.albums.iter().flat_map(|album| &album.cover_candidates);
    let artists = library.artists.iter().flat_map(|artist| artist.members.iter().flatten().chain(&artist.picture));
    let mut in_use: HashSet<PathBuf> = songs.chain(albums).chain(artists).cloned().collect();
    in_use.extend(library.wanted_collages().into_iter().map(|(collage, _)| collage));
    in_use
}

/// Whether every source is shown and has been read, its artists included, in
/// this run and not in an earlier one. Only then is it known what the cover cache
/// is still needed for: what a source that is not shown or out of reach holds
/// can't be told from leftovers.
fn all_read(
    settings: &Settings,
    sources: &[SourceConfig],
    status: &HashMap<String, Status>,
    artists: &HashSet<String>,
) -> bool {
    sources.iter().all(|source| {
        settings.shows(sources, &source.id)
            && matches!(status.get(&source.id), Some(Status::Ready))
            && artists.contains(&source.id)
    })
}

/// Whether the library has the album or the artist this page is about. Other
/// pages are not about anything in it.
fn in_library(library: &Library, view: &View) -> bool {
    match view {
        View::Album { artist, title } => library.albums.iter().any(|a| a.artist == *artist && a.title == *title),
        View::Artist(name) => library.artists.iter().any(|a| a.name == *name),
        _ => true,
    }
}

/// Those of a source's `songs` that are wanted, by where they are in it, each
/// with the cover of its album, if that is on disk.
fn known_songs<'a>(
    songs: impl Iterator<Item = &'a Track> + Clone,
    wanted: &HashSet<&Locator>,
) -> HashMap<Locator, Track> {
    let wanted = |song: &&Track| wanted.contains(&song.locator);
    let album = |song: &'a Track| (song.album_artist.as_str(), song.album.as_str());
    let albums: HashSet<(&str, &str)> = songs.clone().filter(wanted).map(album).collect();
    let library = Library::build_with(songs.filter(|song| albums.contains(&album(song))).cloned().collect(), Vec::new());
    let with_cover = |(place, song): (usize, &Track)| {
        (song.locator.clone(), Track { cover: library.cover_of(place).cloned(), ..song.clone() })
    };
    library.tracks.iter().enumerate().filter(|(_, song)| wanted(song)).map(with_cover).collect()
}

/// Where songs to go on with come from while the music is of a source that is
/// not shown: from that one's `songs`. Which one is looked at makes no
/// difference to the music, unless the other was not read yet.
fn spare_library(is_shown: bool, songs: Option<&Vec<Track>>) -> Option<Library> {
    let songs = songs.filter(|_| !is_shown)?;
    Some(Library::build_with(songs.clone(), Vec::new()))
}

/// How many of these songs count, of those the user likes or has put in a
/// playlist. While one source is shown at a time, songs of the others don't.
fn counted(settings: &Settings, sources: &[SourceConfig], songs: &[TrackKey]) -> usize {
    let Some(shown) = settings.one_source(sources) else { return songs.len() };
    let elsewhere = |song: &TrackKey| song.source_id != shown.id && sources.iter().any(|source| source.id == song.source_id);
    songs.iter().filter(|song| !elsewhere(song)).count()
}

/// The sources that are asked who listens and which groups there are: those
/// that are shown, and those one has to do `with`, whatever is shown.
fn to_ask<'a>(settings: &Settings, sources: &'a [SourceConfig], with: &[Option<&str>]) -> Vec<&'a SourceConfig> {
    let asked = |source: &&SourceConfig| settings.shows(sources, &source.id) || with.contains(&Some(source.id.as_str()));
    sources.iter().filter(asked).collect()
}

/// What Home says there is. Without `sources`, how many of them goes unsaid.
fn holdings(sources: Option<usize>, albums: usize, tracks: usize) -> String {
    let music = format!("{} · {}", plural(albums, "album"), plural(tracks, "track"));
    sources.map_or(music.clone(), |many| format!("{} · {music}", plural(many, "source")))
}

/// The pictures a source has of artists the library shows, each once, as
/// `(server id, where it is kept)`.
fn wanted_pictures(library: &Library, listed: &[SourceArtist]) -> Vec<(String, PathBuf)> {
    let shown: HashSet<&PathBuf> = library.artists.iter().flat_map(|a| a.members.iter().flatten()).collect();
    let mut wanted: Vec<(String, PathBuf)> = listed
        .iter()
        .filter_map(|artist| Some((artist.picture_id.clone()?, artist.picture.clone()?)))
        .filter(|(_, path)| shown.contains(path))
        .collect();
    wanted.sort();
    wanted.dedup();
    wanted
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
    /// How many of those asked for to follow the playing track are left behind it.
    asked: usize,
    lined_up: Option<usize>,
}

/// Take the tracks that `gone` picks out of a queue. `lined_up` has already
/// been handed to the player to follow the one at `position`, so it stays
/// for as long as that one does. `None` when nothing had to go.
fn thin_out<T>(
    queue: &mut Vec<T>,
    position: usize,
    asked: usize,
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
    // Where the playing track went, the first of those asked for takes over.
    let asked = (moved(position + 1 + asked) - moved(position + 1)).saturating_sub(usize::from(playing_went));
    let thinned = Thinned { position: moved(position), playing_went, asked, lined_up: lined_up.map(moved) };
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

/// The levelling gains for the song that is sounding and for the one lined up
/// behind it, 0 where there is none. `loaded` is how many songs the deck holds:
/// after a gapless join, and until the app notices it, only the lined-up one is
/// left. Both gains are then its own: until its first sound the player still
/// counts the song before it as sounding, and takes it for the one behind.
fn gains_to_set(current: f32, next: Option<f32>, queued: bool, loaded: usize) -> (f32, f32) {
    match next.filter(|_| queued) {
        Some(next) if loaded <= 1 => (next, next),
        next => (current, next.unwrap_or(0.)),
    }
}

#[cfg(test)]
mod tests {
    // Not `super::*`: GPUI has a `test` attribute of its own.
    use super::{
        Arc, Asked, AtomicU64, Dictionary, DictionaryChoice, DictionaryDownload, DictionaryRow, Duration, HashMap, HashSet, Library, Locator, LyricFit, LyricLine, PathBuf,
        ABOUT_BUILT_WITH, ABOUT_INSPIRED_BY, ABOUT_SERVICES, Biographies, Credit, Place, PlaylistInfo, album_grid, list_fade, lyrics_detail, timing_on_screen, PlayerPanel, QUIET_ENERGY, ServerPlaylists, ListOffset, SourceArtist, Trail, View, point, px,
        Settings, SourceConfig, Status, Thinned, Track, TrackKey, album_tracks, all_read, counted, covers_in_use, dictionary_actions, dictionary_row, empty_list_text, holdings, in_library, known_songs,
        own_playlist_detail, spare_library, to_ask,
        lyric_block,
        readings_of,
        ring_turn, ruby_spread, should_fetch,
        artist_tracks, colour_pieces, drifted, held_tracks, mixed, no_rows_text, seek_redraw, server_playlist_detail, thin_out,
        unknown_tracks, wanted_pictures, gains_to_set, copy_to_ask, still_wanted,
        Length, SHORTCUTS, Setting, SettingControl as _, SettingsCard, Styled as _, div, relative, segmented,
        settings_column, shortcut_does, shortcut_settings,
    };
    use crate::sources::{Codec, Conversion};

    #[test]
    fn the_new_gains_go_to_the_song_that_is_sounding() {
        // Arguments: current track's gain, the next one's, whether it is queued, songs on the deck.
        // Nothing lined up, though the next one may be planned.
        assert_eq!(gains_to_set(-6., None, false, 1), (-6., 0.));
        assert_eq!(gains_to_set(-6., Some(-12.), false, 1), (-6., 0.));
        // Lined up, not yet joined.
        assert_eq!(gains_to_set(-6., Some(-12.), true, 2), (-6., -12.));
        // Joined, before the app has noticed.
        assert_eq!(gains_to_set(-6., Some(-12.), true, 1), (-12., -12.));
    }

    #[test]
    fn every_credit_says_what_for_and_where() {
        assert_eq!((ABOUT_SERVICES.len(), ABOUT_BUILT_WITH.len(), ABOUT_INSPIRED_BY.len()), (7, 16, 7));
        let all: Vec<&Credit> = ABOUT_SERVICES.iter().chain(&ABOUT_BUILT_WITH).chain(&ABOUT_INSPIRED_BY).collect();
        for credit in &all {
            let name = credit.name;
            assert!(!name.is_empty() && credit.what.ends_with('.'), "{name}: a name and a sentence");
            let words = credit.role.split_whitespace().count();
            assert!((1..=4).contains(&words), "{name}: a role of a few words, not {:?}", credit.role);
            assert!(credit.url.starts_with("https://"), "{name}: {}", credit.url);
            assert_eq!(all.iter().filter(|other| other.name == name).count(), 1, "{name} twice");
        }
        // A mark that is named is there to be drawn, and is a PNG.
        use gpui_kit::AssetSource as _;
        for credit in &all {
            if let Some(picture) = credit.picture {
                let bytes = crate::assets::AppAssets.load(picture).unwrap().unwrap_or_else(|| panic!("{picture} is not bundled"));
                assert!(bytes.starts_with(b"\x89PNG"), "{picture}");
            }
        }
        let marked = |name: &str| all.iter().find(|credit| credit.name == name).is_some_and(|credit| credit.picture.is_some());
        // The language comes first among what sympHH is built with.
        assert_eq!(ABOUT_BUILT_WITH[0].name, "Rust");
        let with_marks = [
            "LRCLIB", "GitHub", "MusicBrainz", "Rust", "GPUI", "Lucide", "Rubik", "Gabarito", "Navidrome", "Jellyfin", "Symfonium",
            "Feishin",
        ];
        for name in with_marks {
            assert!(marked(name), "{name} has a mark of its own");
        }
        assert_eq!(all.iter().filter(|credit| credit.picture.is_some()).count(), 19);
        // A symbol is bundled too: one that is not draws as nothing.
        for credit in &all {
            let symbol = credit.icon.path();
            let bundled = crate::assets::AppAssets.load(&symbol).ok().flatten().is_some();
            assert!(bundled, "{}: {symbol} is not bundled", credit.name);
        }
        // Each is told apart by its icon within its act, as far as that goes.
        let icons = |act: &[Credit]| act.iter().map(|credit| format!("{:?}", credit.icon)).collect::<HashSet<_>>().len();
        assert_eq!((icons(&ABOUT_SERVICES), icons(&ABOUT_BUILT_WITH), icons(&ABOUT_INSPIRED_BY)), (7, 16, 7));
    }

    #[test]
    fn lyrics_say_when_they_are_timed_to_a_longer_version() {
        let said = |detail: &str, timed: bool, longer: bool, moved: bool| lyrics_detail(detail, timed, longer, moved);
        assert_eq!(said("Timed · from LRCLIB", true, false, false), "Timed · from LRCLIB");
        // Short enough to stand whole beside the panel's buttons: where they
        // are from gives way to what is wrong with them.
        assert_eq!(said("Timed · from LRCLIB", true, true, false), "Timed to a longer version");
        assert_eq!(said("Timed · from your library", true, true, false), "Timed to a longer version");
        // Once fitted by hand, that is what there is to say.
        assert_eq!(said("Timed · from LRCLIB", true, true, true), "Timed · from LRCLIB · adjusted");
        assert_eq!(said("Timed · from your library", true, false, true), "Timed · from your library · adjusted");
        // Other lines under the title are left as they are.
        assert_eq!(said("Machine translation by MyMemory", true, true, false), "Machine translation by MyMemory");
        assert_eq!(said("Not timed · from LRCLIB", false, true, false), "Not timed · from LRCLIB");
    }

    #[test]
    fn escape_closes_the_timing_dialog_only_where_it_shows() {
        use PlayerPanel::{Lyrics, Queue};
        // On the now-playing page, on the Lyrics panel, with nothing over it.
        assert!(timing_on_screen(true, true, false, Lyrics));
        assert!(!timing_on_screen(false, true, false, Lyrics));
        // Left open and then covered or left behind, it is not there to close:
        // Escape belongs to what is on screen.
        assert!(!timing_on_screen(true, false, false, Lyrics));
        assert!(!timing_on_screen(true, true, true, Lyrics));
        assert!(!timing_on_screen(true, true, false, Queue));
    }

    #[test]
    fn a_list_fades_at_the_top_only_once_it_is_scrolled() {
        // At rest the first row is whole: nothing lies over it.
        assert_eq!(list_fade(0.), 0.);
        // It comes in over the first pixels of scrolling, not all at once.
        assert!((list_fade(8.) - 0.25).abs() < 1e-5);
        assert_eq!(list_fade(32.), 1.);
        assert_eq!(list_fade(4000.), 1.);
        // A list pulled past its top, as a bounce does, is at rest.
        assert_eq!(list_fade(-12.), 0.);
    }

    #[test]
    fn a_row_of_albums_ends_where_the_list_does() {
        for room in [816., 951., 1136., 1856., 1857., 2416.] {
            let (columns, card) = album_grid(room);
            let row = columns as f32 * card + (columns - 1) as f32 * 8.;
            assert!((row - room).abs() < 0.01, "a list {room} wide: {columns} cards of {card} make {row}");
            assert!((184. ..232.).contains(&card), "a list {room} wide: cards of {card}");
        }
        // The window of the report, 2000 wide: nine to a row as before, and
        // no 136 left over at the right.
        assert_eq!(album_grid(1856.).0, 9);
        // Where they fit exactly, they are as they were.
        assert_eq!(album_grid(1144.), (6, 184.));
    }

    #[test]
    fn a_biography_is_kept_under_its_own_artist() {
        let mut kept = Biographies::default();
        assert!(kept.wanted("a"));
        kept.asked("a", "src");
        assert!(!kept.wanted("a"), "not asked twice while the answer is on its way");
        // The answer for "a" comes when another artist's page is open.
        kept.answered("a", "src", Ok(Some("A's".into())));
        assert_eq!((kept.of("a"), kept.of("b")), (Some("A's"), None));
        assert!(!kept.wanted("a"));
        // A request that failed is not repeated until a page is opened again.
        kept.asked("b", "src");
        kept.answered("b", "src", Err("offline".into()));
        assert!(!kept.wanted("b"));
        kept.visit();
        assert!(kept.wanted("b"));
        // A server with nothing to say is not asked again at all.
        kept.asked("c", "src");
        kept.answered("c", "src", Ok(None));
        kept.visit();
        assert_eq!(kept.of("c"), None);
        assert!(!kept.wanted("c") && !kept.wanted("a"));
    }

    #[test]
    fn a_late_answer_of_a_source_left_behind_is_not_the_biography() {
        let mut kept = Biographies::default();
        kept.asked("x", "a");
        // Another source is shown before the answer is here.
        kept = Biographies::default();
        kept.answered("x", "a", Ok(None));
        assert!(kept.wanted("x"), "the one that is shown now was not asked yet");
        kept.asked("x", "b");
        kept.answered("x", "a", Ok(Some("what a says".into())));
        assert_eq!(kept.of("x"), None);
        kept.answered("x", "b", Ok(Some("what b says".into())));
        kept.answered("x", "a", Err("offline".into()));
        assert_eq!(kept.of("x"), Some("what b says"));
    }

    /// The search results for `query`, over `view`, scrolled down a little.
    fn searched(view: View, query: &str) -> Place {
        Place { query: query.into(), results: ListOffset { item_ix: 5, offset_in_item: px(20.) }, ..Place::top_of(view) }
    }

    fn album(title: &str) -> View {
        View::Album { artist: "tuki.".into(), title: title.into() }
    }

    #[test]
    fn back_from_a_song_s_page_leads_to_the_search_it_was_found_with() {
        // Found by searching, then "Go to album" on the result.
        let mut trail = Trail::default();
        let results = searched(View::Home, "tuki");
        assert_eq!(trail.leave(results.clone(), album("Saitei Kaiwai")), Place::top_of(album("Saitei Kaiwai")));
        assert_eq!(trail.before(&album("Saitei Kaiwai")), Some(results.clone()));
        assert_eq!(trail.back(&album("Saitei Kaiwai")), Some(results.clone()), "the search, as it was scrolled");
        // The same from the now-playing page, opened while the results showed.
        trail.leave(results.clone(), View::Player);
        assert_eq!(trail.back(&View::Player), Some(results));
        // Nothing is left to go back to: Home has no page above it.
        assert_eq!(trail.back(&View::Home), None);
    }

    #[test]
    fn back_goes_the_way_one_came() {
        let mut trail = Trail::default();
        let home = Place { page: point(px(0.), px(-900.)), ..Place::top_of(View::Home) };
        trail.leave(home.clone(), album("Saitei Kaiwai"));
        trail.leave(Place::top_of(album("Saitei Kaiwai")), View::Artist("tuki.".into()));
        trail.leave(Place::top_of(View::Artist("tuki.".into())), album("Hyururirapappa"));
        assert_eq!(trail.back(&album("Hyururirapappa")), Some(Place::top_of(View::Artist("tuki.".into()))));
        assert_eq!(trail.back(&View::Artist("tuki.".into())), Some(Place::top_of(album("Saitei Kaiwai"))));
        assert_eq!(trail.back(&album("Saitei Kaiwai")), Some(home), "not the list of albums, and where it was scrolled");
        // With no way remembered, a page leads to the list it belongs to.
        assert_eq!(trail.back(&album("Saitei Kaiwai")), Some(Place::top_of(View::Albums)));
        assert_eq!(trail.before(&View::Settings), Some(Place::top_of(View::Home)));
    }

    #[test]
    fn going_to_where_one_came_from_is_a_step_back() {
        let mut trail = Trail::default();
        let artist = Place { page: point(px(0.), px(-40.)), ..Place::top_of(View::Artist("tuki.".into())) };
        trail.leave(Place::top_of(View::Artists), View::Artist("tuki.".into()));
        trail.leave(artist.clone(), album("Saitei Kaiwai"));
        // "Go to artist" on the album leads back to the page, as it was left.
        assert_eq!(trail.leave(Place::top_of(album("Saitei Kaiwai")), View::Artist("tuki.".into())), artist);
        assert_eq!(trail.back(&View::Artist("tuki.".into())), Some(Place::top_of(View::Artists)));
        // The page that is open, asked for again, is no step at all.
        trail.leave(Place::top_of(View::Artists), album("Saitei Kaiwai"));
        trail.leave(Place::top_of(album("Saitei Kaiwai")), album("Saitei Kaiwai"));
        assert_eq!(trail.back(&album("Saitei Kaiwai")), Some(Place::top_of(View::Artists)));
        // But from the search results over it, it is one.
        trail.leave(searched(album("Saitei Kaiwai"), "kaiwai"), album("Saitei Kaiwai"));
        assert_eq!(trail.back(&album("Saitei Kaiwai")), Some(searched(album("Saitei Kaiwai"), "kaiwai")));
    }

    #[test]
    fn a_search_is_never_skipped_on_the_way_back() {
        // Artists, an artist, their album; then a search there, and "Go to
        // artist" on a result. The artist is where one came from, but the
        // results are where one is.
        let artist = View::Artist("tuki.".into());
        let mut trail = Trail::default();
        trail.leave(Place::top_of(View::Artists), artist.clone());
        trail.leave(Place::top_of(artist.clone()), album("Saitei Kaiwai"));
        let results = searched(album("Saitei Kaiwai"), "kaiwai");
        assert_eq!(trail.leave(results.clone(), artist.clone()), Place::top_of(artist.clone()));
        assert_eq!(trail.back(&artist), Some(results.clone()));
        // The same through the now-playing page.
        trail.leave(Place::top_of(album("Saitei Kaiwai")), View::Player);
        trail.leave(Place::top_of(View::Player), artist.clone());
        trail.leave(searched(artist.clone(), "tuki"), View::Player);
        assert_eq!(trail.back(&View::Player), Some(searched(artist, "tuki")));
    }

    #[test]
    fn back_does_not_lead_to_a_playlist_that_was_deleted() {
        let list = |id: &str| View::Playlist(id.into());
        let mut trail = Trail::default();
        for (from, to) in [(View::Home, list("1")), (list("1"), list("2")), (list("2"), View::Player)] {
            trail.leave(Place::top_of(from), to);
        }
        trail.forget(&View::Player, |page| *page == list("1"));
        assert_eq!(trail.back(&View::Player).map(|place| place.view), Some(list("2")));
        assert_eq!(trail.back(&list("2")).map(|place| place.view), Some(View::Home));
        assert_eq!(trail.back(&list("2")).map(|place| place.view), Some(View::Playlists));
    }

    #[test]
    fn a_tab_starts_the_way_back_over() {
        let mut trail = Trail::default();
        trail.leave(searched(View::Home, "tuki"), album("Saitei Kaiwai"));
        assert_eq!(trail.leave(Place::top_of(album("Saitei Kaiwai")), View::Tracks), Place::top_of(View::Tracks));
        assert_eq!(trail.back(&View::Tracks), None);
        // Only so many places are kept, the latest ones.
        for n in 0..Trail::MOST + 5 {
            trail.leave(Place::top_of(album(&n.to_string())), album(&(n + 1).to_string()));
        }
        let mut steps = 0;
        let mut from = album(&(Trail::MOST + 5).to_string());
        while let Some(place) = trail.back(&from) {
            from = place.view;
            steps += 1;
        }
        // The last step is the one to the list of albums.
        assert_eq!((steps, from), (Trail::MOST + 1, View::Albums));
    }

    #[test]
    fn the_way_back_passes_by_pages_that_are_gone() {
        let (theirs, ours) = (album("Theirs"), album("Ours"));
        let gone = |view: &View| *view == album("Theirs");
        let way = |places: &[Place], open: &View| -> Vec<Place> {
            let mut trail = Trail(places.to_vec());
            trail.forget(open, gone);
            trail.0
        };
        let top = |view: &View| Place::top_of(view.clone());
        assert_eq!(way(&[top(&View::Home), top(&theirs), top(&ours)], &View::Player), [top(&View::Home), top(&ours)]);
        // A search over such a page would lead back to it as well.
        assert_eq!(way(&[top(&View::Home), searched(theirs.clone(), "sea")], &View::Player), [top(&View::Home)]);
        // What lay between two visits is gone, so they are one.
        assert_eq!(way(&[top(&View::Player), top(&theirs), top(&View::Player)], &ours), [top(&View::Player)]);
        assert_eq!(way(&[top(&View::Home), top(&View::Player), top(&theirs)], &View::Player), [top(&View::Home)], "it is open");
        // The results of a search are a place of their own.
        let found = searched(View::Home, "sea");
        assert_eq!(way(&[top(&View::Home), found.clone(), top(&theirs)], &ours), [top(&View::Home), found.clone()]);
        assert_eq!(way(&[found.clone(), top(&theirs)], &View::Home), [found]);
    }

    #[test]
    fn a_page_is_there_only_for_what_the_library_has() {
        let mut library = Library::build(vec![song("1")]);
        let album = |artist: &str, title: &str| View::Album { artist: artist.into(), title: title.into() };
        assert!(in_library(&library, &album("a", "b")) && in_library(&library, &View::Artist("a".into())));
        assert!(!in_library(&library, &album("a", "other")) && !in_library(&library, &album("other", "b")));
        assert!(!in_library(&library, &View::Artist("b".into())));
        library = Library::default();
        assert!(!in_library(&library, &album("a", "b")) && !in_library(&library, &View::Artist("a".into())));
        for view in [View::Home, View::Albums, View::Liked, View::Player, View::Settings, View::Sources] {
            assert!(in_library(&library, &view), "{view:?} is about no album or artist");
        }
    }

    /// A folder as a source, by its id.
    fn folder(id: &str, enabled: bool) -> SourceConfig {
        let kind = super::SourceKind::Local { path: format!("/{id}").into() };
        SourceConfig { enabled, ..SourceConfig::new(id.into(), kind) }
    }

    /// One song of each of these sources.
    fn of(sources: &[&str]) -> Vec<TrackKey> {
        sources.iter().map(|source| TrackKey { source_id: source.to_string(), ..song("1").key() }).collect()
    }

    #[test]
    fn songs_of_a_source_that_is_not_shown_do_not_count() {
        let sources = [folder("a", true), folder("b", false)];
        let mut settings = Settings { several_sources: true, ..Default::default() };
        let songs = of(&["a", "b", "a", "gone"]);
        assert_eq!(counted(&settings, &sources, &songs), 4, "all of them, as ever, with several");
        settings.several_sources = false;
        assert_eq!(counted(&settings, &sources, &songs), 3);
        settings.shown_source = Some("b".into());
        assert_eq!(counted(&settings, &sources, &songs), 2);
        // With one source there is nothing to leave out, and the page of the
        // playlist says which songs are not there.
        assert_eq!(counted(&settings, &sources[..1], &of(&["a", "gone"])), 2);
        assert_eq!(counted(&settings, &[], &of(&["gone"])), 1);
    }

    #[test]
    fn a_playlist_says_what_it_holds_of_other_sources() {
        assert_eq!(own_playlist_detail(3, 0, 0), "3 tracks");
        assert_eq!(own_playlist_detail(3, 0, 50), "3 tracks · 50 from other sources", "deleting it deletes those too");
        assert_eq!(own_playlist_detail(1, 2, 1), "1 track · 2 not available right now · 1 from other sources");
        // Nor is it empty where only those are left, and what is right-clicked
        // here cannot be added to it: it is not listed here any more.
        let left = empty_list_text(false, true);
        assert!(!left.contains("empty") && !left.contains("Add to"), "{left}");
        assert!(empty_list_text(false, false).starts_with("This playlist is empty."));
        assert!(empty_list_text(true, false).starts_with("No liked songs yet."));
        assert!(empty_list_text(true, true).starts_with("No liked songs from this source yet."));
    }

    #[test]
    fn songs_of_a_source_that_is_not_shown_have_their_covers() {
        let dir = std::env::temp_dir().join(format!("symphh-known-songs-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (here, coming) = (dir.join("here"), dir.join("coming"));
        std::fs::write(&here, crate::sources::tiny_picture()).unwrap();
        let on = |id: &str, album: &str, cover: Option<&PathBuf>| Track { album: album.into(), cover: cover.cloned(), ..song(id) };
        let songs = [on("1", "b", Some(&here)), on("2", "b", None), on("3", "c", Some(&coming)), on("4", "d", None)];
        let at = |id: &str| Locator::Subsonic(id.into());
        // "9" is not in what was read of it.
        let wanted = [at("2"), at("3"), at("9")];
        let covers = || -> Vec<(Locator, Option<PathBuf>)> {
            let mut known: Vec<_> =
                known_songs(songs.iter(), &wanted.iter().collect()).into_iter().map(|(at, song)| (at, song.cover)).collect();
            known.sort_by_key(|(at, _)| format!("{at:?}"));
            known
        };
        // One has its album's. The file of the other is still to come.
        assert_eq!(covers(), [(at("2"), Some(here.clone())), (at("3"), None)]);
        std::fs::write(&coming, crate::sources::tiny_picture()).unwrap();
        assert_eq!(covers(), [(at("2"), Some(here.clone())), (at("3"), Some(coming.clone()))]);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn the_music_goes_on_with_the_source_it_is_of_whatever_is_looked_at() {
        let playing = vec![song("2"), song("3")];
        let titles = |library: Library| -> Vec<String> { library.tracks.into_iter().map(|track| track.title).collect() };
        assert_eq!(spare_library(false, Some(&playing)).map(titles), Some(vec!["2".to_string(), "3".to_string()]));
        assert!(spare_library(true, Some(&playing)).is_none(), "the library has them");
        assert!(spare_library(false, None).is_none(), "it was not read yet");
    }

    #[test]
    fn whoever_one_is_with_is_asked_about_whatever_is_shown() {
        let sources = [folder("a", true), folder("b", true), folder("c", false)];
        let ask = |settings: &Settings, with: &[Option<&str>]| -> String {
            to_ask(settings, &sources, with).into_iter().map(|source| source.id.as_str()).collect()
        };
        let mut settings = Settings { shown_source: Some("b".into()), ..Default::default() };
        assert_eq!(ask(&settings, &[None, None]), "b");
        assert_eq!(ask(&settings, &[Some("a"), None]), "ab", "sam may be listening to it too");
        assert_eq!(ask(&settings, &[Some("b"), Some("c"), Some("b")]), "bc", "each once");
        assert_eq!(ask(&settings, &[Some("gone")]), "b");
        settings.several_sources = true;
        assert_eq!(ask(&settings, &[None]), "ab");
        assert_eq!(ask(&settings, &[Some("a")]), "ab");
    }

    #[test]
    fn home_counts_the_sources_where_they_are_together() {
        assert_eq!(holdings(Some(2), 3, 40), "2 sources · 3 albums · 40 tracks");
        assert_eq!(holdings(Some(1), 1, 1), "1 source · 1 album · 1 track");
        assert_eq!(holdings(None, 3, 40), "3 albums · 40 tracks");
    }

    #[test]
    fn a_hidden_sources_songs_leave_the_queue() {
        // Capitals are from the source that gets switched off.
        let thinned = |queue: &str, position, lined_up| {
            let mut queue: Vec<char> = queue.chars().collect();
            let result = thin_out(&mut queue, position, 0, lined_up, |c| c.is_uppercase());
            (queue.into_iter().collect::<String>(), result)
        };
        let at = |position, playing_went, lined_up| Some(Thinned { position, playing_went, asked: 0, lined_up });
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
    fn songs_asked_for_are_counted_again_when_some_are_hidden() {
        let left = |queue: &str, position, asked, lined_up| {
            let mut queue = queue.chars().collect();
            thin_out(&mut queue, position, asked, lined_up, |c: &char| c.is_uppercase()).map(|thinned| thinned.asked)
        };
        assert_eq!(left("abCdEf", 1, 3, None), Some(1));
        assert_eq!(left("Abcdef", 1, 3, None), Some(3), "none of them went");
        assert_eq!(left("abCD", 1, 2, None), Some(0));
        assert_eq!(left("abCD", 1, 2, Some(2)), Some(1), "one is in the player already");
        assert_eq!(left("aBcde", 1, 2, None), Some(1), "the first of them plays now");
        assert_eq!(left("aBCDe", 1, 2, None), Some(0));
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

    #[test]
    fn a_copy_is_asked_for_only_where_one_is_to_be_had_and_worth_having() {
        let opus = Conversion { codec: Codec::Opus, kbps: 160 };
        let at = |kbps: Option<u32>| Track { bitrate: kbps, ..song("s") };
        let (large, small, unknown) = (at(Some(900)), at(Some(128)), at(None));
        assert_eq!(copy_to_ask(Some(opus), &large, true, false), Some(opus));
        assert_eq!(copy_to_ask(Some(opus), &unknown, true, false), Some(opus), "a song of unknown bitrate");
        assert_eq!(copy_to_ask(None, &large, true, false), None, "Original is chosen");
        assert_eq!(copy_to_ask(Some(opus), &large, false, false), None, "its source converts nothing");
        assert_eq!(copy_to_ask(Some(opus), &small, true, false), None, "it is small already");
        assert_eq!(copy_to_ask(Some(opus), &large, true, true), None, "its copy was no use earlier in this run");
    }

    #[test]
    fn a_song_fetched_under_other_settings_is_not_lined_up() {
        let copy = |codec, kbps| Some(Conversion { codec, kbps });
        let opus = copy(Codec::Opus, 160);
        assert!(still_wanted(opus, opus) && still_wanted(None, None));
        // The format was changed, or the bitrate, while it was on its way.
        assert!(!still_wanted(opus, None) && !still_wanted(None, opus));
        assert!(!still_wanted(opus, copy(Codec::Mp3, 160)) && !still_wanted(opus, copy(Codec::Opus, 224)));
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
            year: None,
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

    #[test]
    fn a_lyric_line_is_only_as_high_as_what_it_shows() {
        // Lyrics with furigana on some lines, beside the drawing.
        let fit = LyricFit::new(7, true, (600., 800.), true, 1.75);
        assert_eq!(fit.line(1, false), fit.size * 1.24 + fit.gap, "a line without furigana keeps none of their room");
        assert_eq!(fit.line(1, true) - fit.line(1, false), fit.text - fit.size * 1.24);
        assert!(fit.line(1, true) > fit.line(1, false));
        assert_eq!(fit.line(2, false) - fit.line(1, false), fit.size * 1.24, "a second row adds a row, not a gap");
        // Lyrics without furigana at all: nothing to tell apart.
        let plain = LyricFit::new(7, true, (600., 800.), false, 0.);
        assert_eq!(plain.line(1, true), plain.line(1, false));
    }

    #[test]
    fn lyrics_beside_the_drawing_stand_in_the_middle_of_their_room() {
        // A song of short lines: as wide as its longest, with as much room left as right.
        let (from, width) = lyric_block(500., 1000., 1.);
        assert!(width >= 500. && width < 540., "{width}");
        assert!((from - (1000. - width) / 2.).abs() < 1e-3);
        // A song of long lines gets all of the room, from its start.
        assert_eq!(lyric_block(1500., 1000., 1.), (0., 1000.));
        // The longer the lines, the further towards the start they begin.
        assert!(lyric_block(800., 1000., 1.).0 < lyric_block(300., 1000., 1.).0);
    }

    #[test]
    fn lyrics_beside_the_drawing_are_as_wide_as_they_are_drawn() {
        // GPUI draws a box on whole device pixels. Lyrics set between two
        // would be drawn narrower than the width their rows were counted
        // at, and a line that only just fitted would wrap into a row it
        // was given no room for.
        for scale in [1., 1.125, 1.25, 1.5, 1.75, 2.] {
            for room in [664.44446, 771.2, 1000., 1000.3] {
                for longest in [300.7, 2000.] {
                    let (from, width) = lyric_block(longest, room, scale);
                    let drawn = width * scale;
                    assert!((drawn - drawn.round()).abs() < 1e-3, "{width} wide at {scale} is {drawn} device pixels");
                    assert!(from >= 0. && width <= room, "{width} wide from {from} in a room of {room}");
                }
            }
        }
        // As it was seen: 664.44 wide at 112.5% is 747.5 device pixels, which GPUI drew as 747.
        assert_eq!(lyric_block(2000., 664.44446, 1.125).1, 747. / 1.125);
        // All of the room is still theirs, but for less than a device pixel.
        assert!(1000.3 - lyric_block(2000., 1000.3, 1.25).1 < 1. / 1.25);
    }

    #[test]
    fn furigana_wider_than_their_kanji_make_a_line_longer() {
        let piece = |text: &str, reading: Option<&str>| crate::romanize::Ruby {
            text: text.into(),
            reading: reading.map(str::to_string),
        };
        // Furigana are half the size: two fit over one kanji, a third sticks out by half a letter.
        assert_eq!(ruby_spread(&[piece("惑", Some("まど"))], 40.), 0.);
        assert_eq!(ruby_spread(&[piece("志", Some("こころざし"))], 40.), 60.);
        let line = [piece("志", Some("こころざし")), piece("を", None), piece("一", Some("ひと")), piece("つに", None)];
        assert_eq!(ruby_spread(&line, 40.), 60.);
        assert_eq!(ruby_spread(&[], 40.), 0.);
    }

    #[test]
    fn a_dictionary_is_downloaded_once() {
        let download = |running, failed: Option<&str>| DictionaryDownload {
            got: Default::default(),
            cancel: Default::default(),
            running,
            failed: failed.map(str::to_string),
        };
        let mut downloads: HashMap<Dictionary, DictionaryDownload> = HashMap::new();
        assert!(should_fetch(&downloads, Dictionary::Ipadic, false));
        assert!(!should_fetch(&downloads, Dictionary::Ipadic, true), "already there");
        downloads.insert(Dictionary::Ipadic, download(true, None));
        assert!(!should_fetch(&downloads, Dictionary::Ipadic, false), "asked for twice");
        assert!(should_fetch(&downloads, Dictionary::Sudachi, false));
        downloads.insert(Dictionary::Ipadic, download(false, Some("offline")));
        assert!(should_fetch(&downloads, Dictionary::Ipadic, false), "one that failed can be tried again");
    }

    #[test]
    fn the_first_start_card_keeps_one_ticked_dictionary_in_use() {
        use Dictionary::{Ipadic, Sudachi};
        let mut choice = DictionaryChoice::start();
        assert_eq!(choice, DictionaryChoice { ticked: vec![Ipadic], in_use: Some(Ipadic) });
        assert_eq!(choice.button(), "Get and continue");
        choice.toggle(Sudachi);
        assert_eq!((choice.ticked.clone(), choice.in_use), (vec![Ipadic, Sudachi], Some(Ipadic)));
        choice.toggle(Ipadic);
        assert_eq!((choice.ticked.clone(), choice.in_use), (vec![Sudachi], Some(Sudachi)), "the mark moves to the other");
        choice.toggle(Sudachi);
        assert_eq!((choice.ticked.clone(), choice.in_use), (vec![], None));
        assert_eq!(choice.button(), "Continue");
        choice.toggle(Sudachi);
        assert_eq!(choice.in_use, Some(Sudachi), "ticking with none in use marks it");
        choice.mark(Ipadic);
        assert_eq!((choice.ticked.len(), choice.in_use), (2, Some(Ipadic)), "marking one ticks it");
    }

    #[test]
    fn a_dictionarys_row_offers_what_can_be_done() {
        assert_eq!(dictionary_actions(&DictionaryRow::Missing), ["Get"]);
        assert_eq!(dictionary_actions(&DictionaryRow::Downloading(40)), ["Cancel"]);
        let failed = DictionaryRow::Failed("offline".into());
        assert_eq!(dictionary_actions(&failed), ["Get", "Cancel"], "one that failed can be given up");
        assert_eq!(dictionary_actions(&DictionaryRow::Installed), ["Use", "Remove"]);
        assert_eq!(dictionary_actions(&DictionaryRow::InUse), ["Remove"]);
    }

    #[test]
    fn only_the_last_change_of_dictionary_takes_effect() {
        let mut asked = Asked::default();
        let (first, second) = (asked.again(), asked.again());
        assert!(!asked.is_latest(first), "overtaken while its dictionary was being opened");
        assert!(asked.is_latest(second));
    }

    #[test]
    fn a_dictionarys_row_shows_where_it_stands() {
        use Dictionary::{Ipadic, Sudachi};
        let download = |got: u64, running, failed: Option<&str>| DictionaryDownload {
            got: Arc::new(AtomicU64::new(got)),
            cancel: Default::default(),
            running,
            failed: failed.map(str::to_string),
        };
        assert_eq!(dictionary_row(Ipadic, None, false, None), DictionaryRow::Missing);
        assert_eq!(dictionary_row(Ipadic, Some(Ipadic), true, None), DictionaryRow::InUse);
        assert_eq!(dictionary_row(Ipadic, Some(Sudachi), true, None), DictionaryRow::Installed);
        let half = download(Ipadic.pin().bytes.div_ceil(2), true, None);
        assert_eq!(dictionary_row(Ipadic, Some(Ipadic), false, Some(&half)), DictionaryRow::Downloading(50));
        let whole = download(Ipadic.pin().bytes, true, None);
        assert_eq!(dictionary_row(Ipadic, None, false, Some(&whole)), DictionaryRow::Downloading(99), "unpacking still");
        let failed = download(0, false, Some("offline"));
        assert_eq!(dictionary_row(Ipadic, Some(Ipadic), false, Some(&failed)), DictionaryRow::Failed("offline".into()));
    }

    #[test]
    fn readings_come_line_by_line() {
        crate::romanize::set_reader(crate::romanize::embedded_reader());
        let line = |text: &str| LyricLine { at: None, text: text.into() };
        let (readings, ruby) = readings_of(&[line("君の名は"), line("hello"), line("")]);
        assert_eq!(readings, [Some("kimi no na wa".to_string()), None, None]);
        assert!(ruby[0].is_some() && ruby[1].is_none() && ruby[2].is_none());
    }

    #[test]
    fn the_ring_stands_upright_unless_rotation_is_on() {
        assert_eq!(ring_turn(false, 1.2), 0.);
        assert_eq!(ring_turn(true, 1.2), 1.2);
    }

    #[test]
    fn only_pictures_of_artists_in_the_library_are_asked_for() {
        let picture = |name: &str| SourceArtist {
            name: name.into(),
            id: None,
            picture_id: Some(format!("id-{name}")),
            picture: Some(PathBuf::from(format!("/nowhere/{name}"))),
        };
        // The one song is by "a".
        let mut library = Library::build(vec![song("1")]);
        let without = SourceArtist { name: "without".into(), id: None, picture_id: None, picture: None };
        let listed = [picture("a"), picture("someone else"), without, picture("a")];
        library.set_artist_pictures(&listed);
        assert_eq!(wanted_pictures(&library, &listed), [("id-a".to_string(), PathBuf::from("/nowhere/a"))]);
        assert!(wanted_pictures(&Library::default(), &listed).is_empty());
    }

    #[test]
    fn covers_in_use_are_those_of_songs_albums_artists_and_the_queue() {
        let with_cover = |id: &str, cover: &str| {
            let mut song = song(id);
            song.cover = Some(PathBuf::from(cover));
            song
        };
        let synced: HashMap<String, Vec<Track>> =
            [("src".to_string(), vec![with_cover("1", "/c/one"), song("2")])].into();
        let mut library = Library::build(synced["src"].clone());
        let picture = PathBuf::from("/c/artist");
        library.set_artist_pictures(&[SourceArtist {
            name: "a".into(),
            id: None,
            picture_id: Some("id".into()),
            picture: Some(picture.clone()),
        }]);
        // A song the server has since dropped can still be in the queue.
        let queue = [with_cover("9", "/c/queued")];
        let in_use = covers_in_use(&synced, &library, &queue);
        let online = crate::sources::online_cover_path("a", "b").unwrap();
        let expected: HashSet<PathBuf> =
            [PathBuf::from("/c/one"), online, picture, PathBuf::from("/c/queued")].into();
        assert_eq!(in_use, expected);
    }

    #[test]
    fn a_collage_is_in_use_before_and_after_it_is_made() {
        let dir = std::env::temp_dir().join(format!("symphh-collage-in-use-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (one, two) = (dir.join("one"), dir.join("two"));
        for path in [&one, &two] {
            std::fs::write(path, crate::sources::tiny_picture()).unwrap();
        }
        let mut joint = song("1");
        joint.album_artist = "One & Two".into();
        let mut library = Library::build(vec![joint]);
        let artist = |name: &str, picture: &PathBuf| SourceArtist {
            name: name.into(),
            id: None,
            picture_id: Some(name.into()),
            picture: Some(picture.clone()),
        };
        library.set_artist_pictures(&[artist("One", &one), artist("Two", &two)]);
        let collage = crate::sources::collage::path(&[one.clone(), two.clone()]);
        // Being made: clearing it out now would only have it made again.
        let in_use = covers_in_use(&HashMap::new(), &library, &[]);
        assert!(in_use.contains(&collage) && in_use.contains(&one) && in_use.contains(&two));
        std::fs::write(&collage, crate::sources::tiny_picture()).unwrap();
        assert!(library.refresh_covers());
        assert!(covers_in_use(&HashMap::new(), &library, &[]).contains(&collage));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn covers_are_cleared_out_only_once_every_source_has_been_read() {
        let source = |id: &str, enabled: bool| -> SourceConfig {
            serde_json::from_value(serde_json::json!({
                "id": id, "kind": {"type": "local", "path": "/music"}, "enabled": enabled,
            }))
            .unwrap()
        };
        let status = |pairs: Vec<(&str, Status)>| -> HashMap<String, Status> {
            pairs.into_iter().map(|(id, status)| (id.to_string(), status)).collect()
        };
        let artists = |ids: &[&str]| -> HashSet<String> { ids.iter().map(|id| id.to_string()).collect() };
        let several = Settings { several_sources: true, ..Default::default() };
        let all_read = |sources: &[SourceConfig], status: &_, artists: &_| all_read(&several, sources, status, artists);
        let both = [source("a", true), source("b", true)];
        let ready = || status(vec![("a", Status::Ready), ("b", Status::Ready)]);
        assert!(all_read(&both, &ready(), &artists(&["a", "b"])));
        assert!(!all_read(&both, &status(vec![("a", Status::Ready), ("b", Status::Syncing)]), &artists(&["a", "b"])));
        let failed = status(vec![("a", Status::Ready), ("b", Status::Failed("offline".into()))]);
        assert!(!all_read(&both, &failed, &artists(&["a", "b"])));
        assert!(!all_read(&both, &status(vec![("a", Status::Ready)]), &artists(&["a", "b"])));
        // Until a source's artists are known, their pictures look like leftovers.
        assert!(!all_read(&both, &ready(), &artists(&["a"])));
        // What a source that is switched off holds is not known either.
        let one_off = [source("a", true), source("b", false)];
        assert!(!all_read(&one_off, &status(vec![("a", Status::Ready)]), &artists(&["a"])));
        assert!(!all_read(&one_off, &ready(), &artists(&["a", "b"])), "what it held when it was read may have changed");
    }

    #[test]
    fn covers_of_a_source_that_is_not_shown_are_not_cleared_out() {
        let read = |ids: &[&str]| -> (HashMap<String, Status>, HashSet<String>) {
            (ids.iter().map(|id| (id.to_string(), Status::Ready)).collect(), ids.iter().map(|id| id.to_string()).collect())
        };
        let one = Settings::default();
        let (status, artists) = read(&["a", "b"]);
        let both = [folder("a", true), folder("b", true)];
        assert!(!all_read(&one, &both, &status, &artists), "the library is of one of them, also where both were read");
        // The only one there is is shown, whatever its switch said.
        let (status, artists) = read(&["a"]);
        assert!(all_read(&one, &[folder("a", false)], &status, &artists));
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

    /// A card as on the Playback tab, its rows drawn as nothing.
    fn between_tracks() -> SettingsCard {
        SettingsCard::new("Playback", "Between tracks")
            .child(Setting::new(&["Crossfade", "The end of one track overlaps the start of the next."], div()))
            .child(Setting::new(&["Fade on pause", "Instead of cutting."], div()).also("soften"))
            .child(Setting::new(&["Gapless playback", "No silence between them."], div()))
    }

    fn rows_found(query: &str) -> usize {
        between_tracks().found(query).map_or(0, |card| card.settings.len())
    }

    #[test]
    fn settings_are_no_wider_than_can_be_read_across() {
        let mut column = settings_column();
        let style = column.style();
        assert_eq!(style.max_size.width, Some(px(960.).into()));
        assert_eq!(style.size.width, Some(relative(1.).into()), "in a narrower window it fills the page");
        let beside = (style.margin.left, style.margin.right);
        assert_eq!(beside, (Some(Length::Auto), Some(Length::Auto)), "and is in the middle of a wider one");
    }

    #[test]
    fn a_search_leaves_a_card_the_settings_it_finds() {
        assert_eq!(rows_found("fade"), 2);
        assert_eq!(rows_found("gapless"), 1);
        assert_eq!(rows_found("soften"), 1, "a word its row does not say");
        assert!(between_tracks().found("equaliser").is_none(), "an empty card is not shown");
    }

    #[test]
    fn a_card_s_heading_and_tab_find_all_that_is_in_it() {
        assert_eq!(rows_found("between tracks"), 3);
        assert_eq!(rows_found("playback"), 3);
        assert_eq!(rows_found("playback pause"), 1);
    }

    #[test]
    fn a_setting_is_found_by_the_names_of_its_choices() {
        let control = segmented("levelling", &["Off", "Track", "Album"], 0, |_, _, _| {});
        assert_eq!(control.words(), "Off Track Album");
    }

    #[test]
    fn every_shortcut_is_found_by_what_it_does() {
        for (_, what) in SHORTCUTS {
            let what = shortcut_does(what, 5);
            assert!(shortcut_settings(5).found(&what).is_some(), "{what}");
        }
        let found = |query, step| shortcut_settings(step).found(query).map_or(0, |card| card.settings.len());
        assert_eq!(found("mute", 5), 1);
        // The arrow keys say how far they jump.
        assert_eq!((found("30 seconds", 30), found("5 seconds", 30)), (2, 0));
    }
}
