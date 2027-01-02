//! How the app begins where it was left: songs asked for with Play next are
//! next again, the music goes on by itself if that is wanted, and the window
//! is where it was, on the page one wants.

use std::borrow::Borrow;
use std::fs::File;
use std::path::Path;

use serde::{Deserialize, Serialize};

use super::*;
use crate::own::OpensOn;
use crate::window_place::{Stands, WindowPlace};

/// How many songs behind the playing one were asked for with Play next. The
/// engine's session has no place for it, so it has a file of its own.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(super) struct Asked {
    /// The song they were to follow, and its place in the queue.
    after: TrackKey,
    at: usize,
    songs: usize,
}

impl Asked {
    const FILE: &str = "asked.json";

    /// So many `songs` were asked for to follow the one at this place.
    fn noted<T: Borrow<Track>>(queue: &[T], at: usize, songs: usize) -> Option<Self> {
        queue.get(at).filter(|_| songs > 0).map(|track| Self { after: track.borrow().key(), at, songs })
    }

    fn load(folder: &Path) -> Option<Self> {
        let text = std::fs::read_to_string(folder.join(Self::FILE)).ok()?;
        serde_json::from_str(&text).ok()
    }

    /// With nothing asked for there is no file.
    fn save(asked: Option<&Self>, folder: &Path) -> anyhow::Result<()> {
        let file = folder.join(Self::FILE);
        match asked {
            Some(asked) => kept::write(&file, &serde_json::to_string(asked)?),
            None => match std::fs::remove_file(&file) {
                Err(err) if err.kind() != std::io::ErrorKind::NotFound => Err(err.into()),
                _ => Ok(()),
            },
        }
    }

    /// How many are still asked for, of those that `stays` leaves in the
    /// queue. None where the queue was another when it was noted.
    fn left_in(&self, queue: &[Track], position: usize, stays: impl Fn(&Track) -> bool) -> usize {
        if position != self.at || queue.get(position).is_none_or(|track| track.key() != self.after) {
            return 0;
        }
        queue.iter().skip(position + 1).take(self.songs).filter(|track| stays(track)).count()
    }
}

/// Where the song at `position` is once only those that `stays` leaves are in
/// the queue. None if it went itself.
pub(super) fn place_left(queue: &[Track], position: usize, stays: impl Fn(&Track) -> bool) -> Option<usize> {
    stays(queue.get(position)?).then(|| queue[..position].iter().filter(|track| stays(track)).count())
}

/// Mark this copy of the app as running, for as long as the file is held open.
/// `None` when another one is. Where that cannot be told, this is the only one.
fn only_copy(folder: &Path) -> Option<Option<File>> {
    let open = || File::options().create(true).truncate(false).write(true).open(folder.join("running"));
    let Ok(file) = open() else { return Some(None) };
    match file.try_lock() {
        Err(std::fs::TryLockError::WouldBlock) => None,
        _ => Some(Some(file)),
    }
}

/// Whether the music starts by itself once the app is there.
#[derive(Debug, PartialEq)]
enum Starts {
    Now,
    /// The library is still being read.
    Later,
    No,
}

/// `untouched`: nothing was played or asked for yet. `status` is how the
/// song's source is doing, and `is_there` whether the song is still in it.
fn starts(untouched: bool, status: Option<&Status>, is_there: bool) -> Starts {
    match status {
        Some(Status::Syncing) if untouched => Starts::Later,
        Some(Status::Ready) if untouched && is_there => Starts::Now,
        _ => Starts::No,
    }
}

/// The page to open with. None is Home, and a page opened last that is not known.
fn first_page(own: &Own) -> Option<View> {
    match own.opens_on {
        OpensOn::Home => None,
        OpensOn::Tracks => Some(View::Tracks),
        OpensOn::Albums => Some(View::Albums),
        OpensOn::Artists => Some(View::Artists),
        OpensOn::Playlists => Some(View::Playlists),
        OpensOn::Liked => Some(View::Liked),
        OpensOn::Last => own.last_page.clone(),
    }
}

/// Whether the page is one of something that comes with the library.
fn needs_library(page: &View) -> bool {
    matches!(page, View::Album { .. } | View::Artist(_) | View::ServerPlaylist { .. })
}

/// Whether what the page shows is still there.
fn is_there(page: &View, playlists: &[Playlist], servers: &HashMap<String, ServerPlaylists>, library: &Library) -> bool {
    match page {
        View::Playlist(id) => playlists.iter().any(|list| list.id == *id),
        View::ServerPlaylist { source, id } => servers.get(source).is_some_and(|kept| kept.lists.iter().any(|list| list.id == *id)),
        View::Album { artist, title } => library.albums.iter().any(|album| album.artist == *artist && album.title == *title),
        View::Artist(name) => library.artists.iter().any(|artist| artist.name == *name),
        _ => true,
    }
}

/// The page to come back to, if this one is. The player and the settings are
/// opened over the others.
fn to_come_back_to(page: &View) -> Option<&View> {
    (!matches!(page, View::Player | View::Settings)).then_some(page)
}

impl Shell {
    fn has_page(&self, page: &View) -> bool {
        is_there(page, &self.collections.playlists, &self.server_playlists, &self.library) && !self.is_gone(page)
    }

    /// Open the page that is wanted first. One that is gone leaves Home.
    pub(super) fn open_first_page(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(page) = first_page(&self.own) else { return };
        if needs_library(&page) {
            self.to_open = Some(page);
        } else if self.has_page(&page) {
            self.show(Place::top_of(page), window, cx);
        }
    }

    /// The same for one that had to wait for the library from before, unless
    /// the user has gone somewhere meanwhile.
    pub(super) fn open_page_waiting(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(page) = self.to_open.take() else { return };
        if self.view == View::Home && !self.place(cx).searching() && self.has_page(&page) {
            self.show(Place::top_of(page), window, cx);
        }
    }

    /// Look how the window stands and which page is open, and remember what
    /// of it is wanted.
    pub(super) fn remember_window(&mut self, window: &Window) {
        let stands = Stands::now(window.window_bounds(), window.is_fullscreen());
        let moved = self.follower.look(stands, window.bounds().size, self.own.window);
        self.remember(moved);
    }

    /// The window is closing.
    pub(super) fn remember_at_end(&mut self) {
        let moved = self.follower.found(self.own.window);
        self.remember(moved);
    }

    fn remember(&mut self, moved: Option<WindowPlace>) {
        let moved = moved.filter(|_| self.own.keeps_window);
        // A page that is still to be opened is the last one until then.
        let wanted = self.own.opens_on == OpensOn::Last && self.to_open.is_none();
        let page = to_come_back_to(&self.view).filter(|page| wanted && self.own.last_page.as_ref() != Some(page)).cloned();
        if moved.is_none() && page.is_none() {
            return;
        }
        self.own.window = moved.or(self.own.window);
        self.own.last_page = page.or(self.own.last_page.take());
        self.save_own();
    }

    pub(super) fn window_settings(&self, p: Palette, cx: &mut Context<Self>) -> SettingsCard {
        const PAGES: [(OpensOn, &str); 7] = [
            (OpensOn::Home, "Home"),
            (OpensOn::Tracks, "Tracks"),
            (OpensOn::Albums, "Albums"),
            (OpensOn::Artists, "Artists"),
            (OpensOn::Playlists, "Playlists"),
            (OpensOn::Liked, "Liked"),
            (OpensOn::Last, "Last open"),
        ];
        SettingsCard::new("Appearance", "Window")
            .child(
                setting_row(
                    "Open where it was",
                    "The window has its last size and place again. Under Wayland only the size, as the desktop chooses the place there.",
                    Switch::new("keeps-window").checked(self.own.keeps_window).on_click(cx.listener(|this, on: &bool, _, cx| {
                        this.own.keeps_window = *on;
                        // Where it is now counts, and no place from some time ago.
                        this.own.window = None;
                        this.follower.begin();
                        this.save_own();
                        cx.notify();
                    })),
                    p,
                )
                .also("remember position maximised restore"),
            )
            .child(
                setting_row(
                    "Open on",
                    "The page shown first.",
                    choices("opens-on", &PAGES, self.own.opens_on, true, cx.listener(|this, page: &OpensOn, _, cx| {
                        this.own.opens_on = *page;
                        this.own.last_page = None;
                        this.save_own();
                        cx.notify();
                    })),
                    p,
                )
                .also("start page liked songs remember"),
            )
    }

    /// The songs asked for, from a queue as it was saved.
    pub(super) fn restore_asked(&mut self, queue: &[Track], position: usize) {
        let Ok(folder) = config::config_dir() else { return };
        let asked = Asked::load(&folder);
        self.asked = asked.as_ref().map_or(0, |asked| asked.left_in(queue, position, |track| self.may_play(&track.source_id)));
        self.saved_asked = asked;
    }

    pub(super) fn save_asked(&mut self) {
        // While somebody else chooses the songs, one's own are what comes back.
        let asked = match self.kept() {
            Some(own) => Asked::noted(&own.queue, own.position, own.asked),
            None => Asked::noted(&self.queue, self.position, self.asked),
        };
        if asked == self.saved_asked {
            return;
        }
        if let Err(err) = config::config_dir().and_then(|folder| Asked::save(asked.as_ref(), &folder)) {
            log::warn!("saving what was asked for: {err:#}");
        }
        self.saved_asked = asked;
    }

    /// Have the music go on where it was left, if that is wanted and another
    /// copy of the app is not at it already.
    pub(super) fn plan_start(&mut self) {
        let only = config::config_dir().map_or(Some(None), |folder| only_copy(&folder));
        self.starts_itself = self.own.plays_on_start && only.is_some();
        self.running = only.flatten();
    }

    /// Start it once the song's source has been read.
    pub(super) fn start_by_itself(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(track) = self.current() else {
            self.starts_itself = false;
            return;
        };
        let untouched = self.generation == 0 && !self.is_going() && !self.loading;
        // A source that is not shown is not read, and its songs play all the same.
        let (status, is_there) = match self.shows(&track.source_id) {
            true => (self.status.get(&track.source_id), self.library.by_key.contains_key(&track.key())),
            false => (Some(&Status::Ready), true),
        };
        match starts(untouched, status, is_there) {
            Starts::Later => return,
            Starts::Now => self.toggle_play(window, cx),
            Starts::No => {}
        }
        self.starts_itself = false;
    }
}

#[cfg(test)]
mod tests {
    use super::{
        Asked, HashMap, Library, Locator, OpensOn, Own, Playlist, PlaylistInfo, ServerPlaylists, Starts, Status, Track, View, first_page,
        is_there, needs_library, only_copy, place_left, starts, to_come_back_to,
    };
    use crate::kept::Folder;

    fn songs(names: &str) -> Vec<Track> {
        let song = |name: char| {
            serde_json::from_value(serde_json::json!({
                "source_id": "home", "locator": Locator::Subsonic(name.into()), "title": name, "artist": "", "album": "",
                "album_artist": "", "disc": 1, "number": 1, "secs": 60, "added": 0, "cover": null, "cover_id": null,
            }))
        };
        names.chars().map(|name| song(name).unwrap()).collect()
    }

    #[test]
    fn songs_asked_for_are_next_after_a_restart() {
        let folder = Folder::new("asked");
        assert_eq!(Asked::load(&folder.0), None);
        let queue = songs("abcde");
        let asked = Asked::noted(&queue, 1, 2).unwrap();
        assert_eq!(asked, Asked { after: queue[1].key(), at: 1, songs: 2 });
        assert!(Asked::noted(&queue, 1, 0).is_none() && Asked::noted::<Track>(&[], 0, 2).is_none());
        Asked::save(Some(&asked), &folder.0).unwrap();
        let read = Asked::load(&folder.0).unwrap();
        assert_eq!(read, asked);
        assert_eq!(read.left_in(&queue, 1, |_| true), 2);
        // Songs of a source that was switched off are not in the queue any more.
        assert_eq!(read.left_in(&queue, 1, |track| track.key() != queue[2].key()), 1);
        assert_eq!(read.left_in(&queue[..3], 1, |_| true), 1);
        // Noted for another song, or at another place.
        assert_eq!(read.left_in(&queue, 2, |_| true), 0);
        assert_eq!(read.left_in(&songs("azcde"), 1, |_| true), 0);
        assert_eq!(read.left_in(&[], 0, |_| true), 0);

        Asked::save(None, &folder.0).unwrap();
        Asked::save(None, &folder.0).unwrap();
        assert_eq!(Asked::load(&folder.0), None);
    }

    #[test]
    fn a_song_that_is_in_the_queue_twice_is_found_where_it_was() {
        let queue = songs("abacd");
        assert_eq!(place_left(&queue, 2, |_| true), Some(2), "what was asked for follows that one");
        let without = |gone: usize| {
            let gone = queue[gone].key();
            move |track: &Track| track.key() != gone
        };
        assert_eq!(place_left(&queue, 3, without(0)), Some(1));
        assert_eq!(place_left(&queue, 2, without(0)), None, "its source was switched off");
        assert_eq!(place_left(&queue, 5, |_| true), None);
        assert_eq!(place_left(&[], 0, |_| true), None);
    }

    #[test]
    fn a_second_copy_of_the_app_knows_of_the_first() {
        let folder = Folder::new("running");
        let first = only_copy(&folder.0);
        assert!(first.as_ref().is_some_and(Option::is_some));
        assert!(only_copy(&folder.0).is_none());
        drop(first);
        assert!(only_copy(&folder.0).is_some());
        // No folder to note it in.
        assert!(only_copy(&folder.0.join("none")).is_some_and(|file| file.is_none()));
    }

    #[test]
    fn the_music_starts_once_its_song_is_there() {
        assert_eq!(starts(true, Some(&Status::Syncing), false), Starts::Later);
        assert_eq!(starts(true, Some(&Status::Ready), true), Starts::Now);
        assert_eq!(starts(true, Some(&Status::Ready), false), Starts::No, "the song is gone");
        assert_eq!(starts(true, Some(&Status::Failed("away".into())), true), Starts::No);
        assert_eq!(starts(true, None, true), Starts::No, "its source is switched off");
        assert_eq!(starts(false, Some(&Status::Syncing), false), Starts::No, "something else was played");
        assert_eq!(starts(false, Some(&Status::Ready), true), Starts::No);
    }

    #[test]
    fn the_app_opens_on_the_page_that_was_chosen() {
        let page = |opens_on, last_page| first_page(&Own { opens_on, last_page, ..Own::default() });
        let last = Some(View::Playlist("mine".into()));
        assert_eq!(first_page(&Own::default()), None, "Home");
        assert_eq!(page(OpensOn::Albums, last.clone()), Some(View::Albums));
        assert_eq!(page(OpensOn::Liked, None), Some(View::Liked));
        assert_eq!(page(OpensOn::Last, last.clone()), last);
        assert_eq!(page(OpensOn::Last, None), None);
        assert_eq!(to_come_back_to(&View::Sources), Some(&View::Sources));
        assert_eq!([View::Player, View::Settings].iter().find_map(to_come_back_to), None);
    }

    #[test]
    fn a_page_of_something_that_is_gone_is_not_opened() {
        let mine = [Playlist { id: "mine".into(), name: "Mine".into(), tracks: Vec::new() }];
        let info = PlaylistInfo { id: "p1".into(), name: "Mix".into(), songs: 1, smart: false };
        let servers = HashMap::from([("home".to_string(), ServerPlaylists { lists: vec![info], ..ServerPlaylists::default() })]);
        let mut song = songs("a").remove(0);
        (song.album, song.album_artist) = ("Tide".into(), "Mira".into());
        let library = Library::build(vec![song]);
        let there = |page: View| is_there(&page, &mine, &servers, &library);
        assert!(there(View::Playlist("mine".into())) && !there(View::Playlist("gone".into())));
        let server = |source: &str, id: &str| View::ServerPlaylist { source: source.into(), id: id.into() };
        assert!(there(server("home", "p1")) && !there(server("home", "p2")) && !there(server("gone", "p1")));
        let album = |title: &str| View::Album { artist: "Mira".into(), title: title.into() };
        assert!(there(album("Tide")) && !there(album("Ebb")));
        assert!(there(View::Artist("Mira".into())) && !there(View::Artist("Oak".into())));
        assert!(there(View::Tracks) && there(View::Liked));
        // One's own playlists are known at once, and the rest is waited for.
        assert!(!needs_library(&View::Playlist("mine".into())) && needs_library(&album("Tide")) && needs_library(&server("home", "p1")));
    }
}
