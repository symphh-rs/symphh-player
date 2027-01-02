//! What was last read of each source, kept on disk by the engine. The library
//! is there at once when the app opens, and stays while a source is out of
//! reach. It may be out of date, so every source is read again all the same,
//! and nothing is thrown away because of an old list.

use std::path::Path;
use std::time::Instant;

use symphh_engine::shelf_store::{self, KeptPlaylist, Shelf};

use super::*;

/// Which sources were read in this run, and which are to be tried again.
#[derive(Default)]
pub(super) struct Shelves {
    read: HashSet<String>,
    /// Those whose artists were read as well.
    pub(super) artists: HashSet<String>,
    /// When each was last read, in this run or before, in seconds since 1970.
    at: HashMap<String, i64>,
    again: HashMap<String, Again>,
    /// Those whose list from before is being loaded. It is not written over
    /// until then: it may know songs of playlists that the server does not tell
    /// of by itself.
    loading: HashSet<String>,
}

/// A source that could not be read.
struct Again {
    /// How many times in a row.
    failed: u32,
    next: Instant,
}

/// How long to wait before it is tried again.
fn rest(failed: u32) -> Duration {
    Duration::from_secs(60 * match failed {
        0 | 1 => 1,
        2 => 5,
        _ => 15,
    })
}

impl Shelves {
    /// Whether the source was read in this run, and is not only known from before.
    pub(super) fn is_read(&self, id: &str) -> bool {
        self.read.contains(id)
    }

    /// Whether what is known of the source now is to be written down.
    fn may_be_kept(&self, id: &str) -> bool {
        self.is_read(id) && !self.loading.contains(id)
    }

    /// What came of reading a source. When that failed, the songs it had stay.
    pub(super) fn answered(
        &mut self,
        id: &str,
        answer: anyhow::Result<Vec<Track>>,
        synced: &mut HashMap<String, Vec<Track>>,
        (seconds, now): (i64, Instant),
    ) -> Status {
        match answer {
            Ok(tracks) => {
                synced.insert(id.into(), tracks);
                self.read.insert(id.into());
                self.at.insert(id.into(), seconds);
                self.again.remove(id);
                Status::Ready
            }
            Err(err) => {
                let failed = self.again.get(id).map_or(0, |again| again.failed) + 1;
                self.again.insert(id.into(), Again { failed, next: now + rest(failed) });
                Status::Failed(format!("{err:#}"))
            }
        }
    }

    /// Show songs from before, if the source has none yet.
    fn put_out(&mut self, id: &str, at: i64, tracks: Vec<Track>, synced: &mut HashMap<String, Vec<Track>>) -> bool {
        if self.is_read(id) || synced.contains_key(id) {
            return false;
        }
        synced.insert(id.into(), tracks);
        if at > 0 {
            self.at.insert(id.into(), at);
        }
        true
    }

    /// Those whose time it is to be tried again.
    fn due(&self, now: Instant) -> Vec<String> {
        self.again.iter().filter(|(_, again)| now >= again.next).map(|(id, _)| id.clone()).collect()
    }

    /// What it has is of other libraries than are chosen now.
    pub(super) fn outdated(&mut self, id: &str) {
        self.read.remove(id);
    }

    /// The source is no more.
    pub(super) fn forget(&mut self, id: &str) {
        self.read.remove(id);
        self.artists.remove(id);
        self.at.remove(id);
        self.again.remove(id);
        self.loading.remove(id);
    }

    /// What is said of a source that could not be read and has songs all the same.
    pub(super) fn said(&self, id: &str, now: i64) -> String {
        let when = self.at.get(id).map_or("before".into(), |at| ago(now - at));
        format!("Last read {when}. The songs from then are shown, and it is tried again by itself.")
    }
}

/// So many seconds ago.
fn ago(seconds: i64) -> String {
    let (many, what) = match seconds {
        ..60 => return "a moment ago".into(),
        60..3600 => (seconds / 60, "minute"),
        3600..86_400 => (seconds / 3600, "hour"),
        _ => (seconds / 86_400, "day"),
    };
    format!("{} ago", plural(many as usize, what))
}

/// Seconds since 1970.
pub(super) fn now() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_secs() as i64
}

fn folder() -> Option<PathBuf> {
    config::data_dir().ok().map(|dir| dir.join("library"))
}

/// What is kept of these sources.
fn load(folder: &Path, sources: Vec<SourceConfig>) -> Vec<(SourceConfig, Shelf)> {
    sources.into_iter().filter_map(|source| shelf_store::load(folder, &source.id).map(|shelf| (source, shelf))).collect()
}

/// Forget what is kept of a source that is gone, or has other libraries now.
pub(super) fn forget(id: &str) {
    if let Some(folder) = folder() {
        shelf_store::forget(&folder, id);
    }
}

impl ServerPlaylists {
    fn kept(&self) -> Vec<KeptPlaylist> {
        let kept = |info: &PlaylistInfo| KeptPlaylist { info: info.clone(), tracks: self.songs.get(&info.id).cloned() };
        self.lists.iter().map(kept).collect()
    }

    fn from_kept(kept: Vec<KeptPlaylist>) -> Self {
        let mut this = Self::default();
        for KeptPlaylist { info, tracks } in kept {
            this.songs.extend(tracks.map(|tracks| (info.id.clone(), tracks)));
            this.lists.push(info);
        }
        this
    }

    /// Take over what was known before of playlists that the server has told of
    /// meanwhile: the songs of those that have not been opened in this run. Of
    /// a server that could not be asked, the playlists as well.
    fn add_kept(&mut self, kept: Vec<KeptPlaylist>) {
        let unknown = self.error.is_some() && self.lists.is_empty();
        for KeptPlaylist { info, tracks } in kept {
            if !unknown && !self.lists.iter().any(|list| list.id == info.id) {
                continue;
            }
            if let Some(tracks) = tracks {
                self.songs.entry(info.id.clone()).or_insert(tracks);
            }
            if unknown {
                self.lists.push(info);
            }
        }
    }
}

impl Shell {
    /// Show what these sources had when they were last read, until they have
    /// been read again.
    pub(super) fn take_from_shelves(&mut self, sources: Vec<SourceConfig>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(folder) = folder() else { return };
        let ids: Vec<String> = sources.iter().map(|source| source.id.clone()).collect();
        self.shelves.loading.extend(ids.iter().cloned());
        let loading = cx.background_executor().spawn(async move { load(&folder, sources) });
        cx.spawn_in(window, async move |this, cx| {
            let loaded = loading.await;
            this.update_in(cx, |this, window, cx| {
                let mut new = false;
                for id in &ids {
                    this.shelves.loading.remove(id);
                }
                for (source, shelf) in loaded {
                    // It may have been changed meanwhile.
                    if this.source(&source.id) != Some(&source) {
                        continue;
                    }
                    // Or read already, faster than this.
                    new |= this.shelves.put_out(&source.id, shelf.read_at, shelf.tracks, &mut this.synced);
                    this.artist_pictures.entry(source.id.clone()).or_insert(shelf.artists);
                    match this.server_playlists.get_mut(&source.id) {
                        Some(playlists) => playlists.add_kept(shelf.playlists),
                        None => _ = this.server_playlists.insert(source.id, ServerPlaylists::from_kept(shelf.playlists)),
                    }
                }
                for id in &ids {
                    this.keep_shelf(id, cx);
                }
                if new {
                    this.rebuild(cx);
                    // Covers are looked for online once the servers were asked.
                    this.cover_epoch += 1;
                } else {
                    this.show_artist_pictures(cx);
                    cx.notify();
                }
                this.open_page_waiting(window, cx);
            })
            .ok();
        })
        .detach();
    }

    /// Write down what is known of a source that was read in this run.
    pub(super) fn keep_shelf(&self, id: &str, cx: &mut Context<Self>) {
        let (Some(folder), Some(tracks)) = (folder(), self.synced.get(id).filter(|_| self.shelves.may_be_kept(id))) else { return };
        let shelf = Shelf {
            read_at: self.shelves.at.get(id).copied().unwrap_or(0),
            tracks: tracks.clone(),
            artists: self.artist_pictures.get(id).cloned().unwrap_or_default(),
            playlists: self.server_playlists.get(id).map(ServerPlaylists::kept).unwrap_or_default(),
        };
        let turn = shelf_store::turn(&folder, id);
        cx.background_executor()
            .spawn(async move {
                if let Err(err) = shelf_store::save(&turn, &shelf) {
                    log::warn!("keeping the library: {err:#}");
                }
            })
            .detach();
    }

    /// Change what is known of a server's playlists, and write it down if it
    /// is something else now.
    pub(super) fn playlists_told(&mut self, id: &str, change: impl FnOnce(&mut ServerPlaylists), cx: &mut Context<Self>) {
        let playlists = self.server_playlists.entry(id.into()).or_default();
        let before = playlists.kept();
        change(playlists);
        if playlists.kept() != before {
            self.keep_shelf(id, cx);
        }
    }

    /// Read the sources again that could not be read, each in its time.
    pub(super) fn try_sources_again(&mut self, cx: &mut Context<Self>) {
        for id in self.shelves.due(Instant::now()) {
            let source = self.source(&id).filter(|_| self.shows(&id) && !self.is_syncing(&id)).cloned();
            if let Some(source) = source {
                self.sync(source, cx);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    // Not `super::*`: GPUI has a `test` attribute of its own.
    use super::{
        Duration, HashMap, Instant, KeptPlaylist, Locator, PlaylistInfo, ServerPlaylists, Shelf, Shelves, SourceConfig,
        SourceKind, Status, Track, TrackKey, ago, load, shelf_store,
    };
    use crate::kept::Folder;

    fn songs(many: usize) -> Vec<Track> {
        let song = |n: usize| {
            serde_json::from_value(serde_json::json!({
                "source_id": "home", "locator": Locator::Subsonic(n.to_string()), "title": format!("Song {n}"),
                "artist": "A", "album": format!("Album {}", n / 12), "album_artist": "A", "disc": 1, "number": n % 12 + 1,
                "secs": 60, "added": 0, "cover": null, "cover_id": null,
            }))
        };
        (0..many).map(|n| song(n).unwrap()).collect()
    }

    fn source(id: &str) -> SourceConfig {
        SourceConfig::new(id.into(), SourceKind::Subsonic { url: "http://music.test".into(), username: "me".into() })
    }

    #[test]
    fn a_source_that_cannot_be_read_keeps_its_songs() {
        let (mut shelves, mut synced, now) = (Shelves::default(), HashMap::new(), Instant::now());
        assert!(shelves.put_out("home", 1000, songs(3), &mut synced));
        assert!(!shelves.is_read("home"), "they are from before");
        let status = shelves.answered("home", Err(anyhow::anyhow!("no answer")), &mut synced, (5000, now));
        assert!(matches!(status, Status::Failed(why) if why == "no answer"));
        assert_eq!(synced["home"].len(), 3);
        assert!(!shelves.is_read("home"));
        assert!(shelves.said("home", 1000 + 2 * 3600).starts_with("Last read 2 hours ago."));
        // Once it answers, what it says counts, and nothing from before.
        let status = shelves.answered("home", Ok(songs(2)), &mut synced, (9000, now));
        assert!(matches!(status, Status::Ready) && shelves.is_read("home"));
        assert!(!shelves.put_out("home", 1000, songs(3), &mut synced), "it was slower than the server");
        assert_eq!((synced["home"].len(), shelves.at["home"]), (2, 9000));
        // With other libraries chosen it has to be read anew, and until then
        // what it has is not written down.
        shelves.outdated("home");
        assert!(!shelves.is_read("home"));
        shelves.answered("home", Ok(songs(2)), &mut synced, (9000, now));
        // Later in the same run it stays read, also when it is gone again.
        shelves.answered("home", Err(anyhow::anyhow!("no answer")), &mut synced, (9500, now));
        assert!(shelves.is_read("home") && synced["home"].len() == 2);
    }

    #[test]
    fn a_source_is_tried_again_after_one_five_and_fifteen_minutes() {
        let (mut shelves, mut synced, mut now) = (Shelves::default(), HashMap::new(), Instant::now());
        for minutes in [1, 5, 15, 15] {
            shelves.answered("home", Err(anyhow::anyhow!("no answer")), &mut synced, (0, now));
            let later = |secs| now + Duration::from_secs(secs);
            assert!(shelves.due(later(minutes * 60 - 1)).is_empty());
            assert_eq!(shelves.due(later(minutes * 60)), ["home"]);
            now = later(minutes * 60);
        }
        shelves.answered("home", Ok(songs(1)), &mut synced, (0, now));
        assert!(shelves.due(now + Duration::from_secs(9999)).is_empty());
        shelves.answered("home", Err(anyhow::anyhow!("no answer")), &mut synced, (0, now));
        shelves.forget("home");
        assert!(shelves.due(now + Duration::from_secs(9999)).is_empty() && !shelves.is_read("home"));
    }

    #[test]
    fn a_source_removed_while_it_is_read_leaves_no_file() {
        let folder = Folder::new("removed");
        let (turn, shelf) = (shelf_store::turn(&folder.0, "home"), Shelf { tracks: songs(2), ..Shelf::default() });
        shelf_store::forget(&folder.0, "home");
        assert!(!shelf_store::save(&turn, &shelf).unwrap());
        assert!(load(&folder.0, vec![source("home")]).is_empty());
        assert_eq!(std::fs::read_dir(&folder.0).unwrap().count(), 0);
    }

    #[test]
    fn a_large_library_is_there_soon() {
        let folder = Folder::new("large");
        let shelf = Shelf { read_at: 7, tracks: songs(50_000), ..Shelf::default() };
        assert!(shelf_store::save(&shelf_store::turn(&folder.0, "home"), &shelf).unwrap());
        let begun = Instant::now();
        let loaded = load(&folder.0, vec![source("none"), source("home")]);
        println!("50 000 songs in {:?}", begun.elapsed());
        assert_eq!((loaded.len(), loaded[0].0.id.as_str(), loaded[0].1.tracks.len()), (1, "home", 50_000));
    }

    #[test]
    fn a_servers_playlists_are_kept_with_their_songs() {
        let info = |id: &str| PlaylistInfo { id: id.into(), name: id.to_uppercase(), songs: 1, smart: false };
        let key = TrackKey { source_id: "home".into(), locator: Locator::Subsonic("1".into()) };
        let kept = vec![
            KeptPlaylist { info: info("a"), tracks: Some(vec![key]) },
            KeptPlaylist { info: info("b"), tracks: None },
        ];
        let read = ServerPlaylists::from_kept(kept.clone());
        assert_eq!((read.lists.len(), read.songs.len()), (2, 1), "one was never opened");
        assert_eq!(read.kept(), kept);
    }

    #[test]
    fn a_list_from_before_is_not_written_over_until_it_is_loaded() {
        let (mut shelves, mut synced) = (Shelves::default(), HashMap::new());
        shelves.loading.insert("home".into());
        shelves.answered("home", Ok(songs(2)), &mut synced, (9000, Instant::now()));
        assert!(shelves.is_read("home") && !shelves.may_be_kept("home"), "the server was faster");
        shelves.loading.remove("home");
        assert!(shelves.may_be_kept("home"));
        assert!(!Shelves::default().may_be_kept("home"), "never read");
    }

    #[test]
    fn songs_of_playlists_are_taken_over_also_when_the_server_was_faster() {
        let info = |id: &str| PlaylistInfo { id: id.into(), name: id.to_uppercase(), songs: 1, smart: false };
        let key = |n: &str| vec![TrackKey { source_id: "home".into(), locator: Locator::Subsonic(n.into()) }];
        let kept = ["a", "b", "gone"].map(|id| KeptPlaylist { info: info(id), tracks: Some(key("old")) }).to_vec();
        let mut told = ServerPlaylists::default();
        told.list_answered(Ok(vec![info("b"), info("a"), info("new")]));
        told.songs.insert("b".into(), key("now"));
        told.add_kept(kept.clone());
        let ids: Vec<_> = told.lists.iter().map(|list| list.id.as_str()).collect();
        assert_eq!(ids, ["b", "a", "new"], "as the server has them");
        let of = |id: &str| told.songs.get(id).cloned();
        assert_eq!([of("a"), of("b"), of("new"), of("gone")], [Some(key("old")), Some(key("now")), None, None]);
        // The server could not be asked: what was known stands.
        let mut failed = ServerPlaylists::default();
        failed.list_answered(Err(anyhow::anyhow!("no answer")));
        failed.add_kept(kept.clone());
        assert_eq!((failed.kept(), failed.error.is_some()), (kept, true));
    }

    #[test]
    fn it_is_said_how_long_ago_a_source_was_read() {
        let told = [-5, 59, 60, 7199, 7200, 86_399, 86_400, 864_000].map(ago);
        let wanted = ["a moment ago", "a moment ago", "1 minute ago", "1 hour ago", "2 hours ago", "23 hours ago", "1 day ago", "10 days ago"];
        assert_eq!(told, wanted);
    }
}
