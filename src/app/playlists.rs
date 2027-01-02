//! Your own playlists: what they are called, what is in them, and what is
//! asked before one of them changes. Those a server keeps are only shown.

use gpui_kit::component::input;

use super::*;

/// How many characters of a name are kept.
const NAME: usize = 200;

/// What is asked about playlists: where a new one goes, in the row of one, or
/// on its own page.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Asking {
    NewName,
    /// By id, like the next.
    Rename(String),
    Delete(String),
    /// The name for the queue, in the panel it is shown in.
    SaveQueue,
}

/// A playlist that was deleted, and where among the others it was.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Deleted {
    place: usize,
    playlist: Playlist,
}

impl Deleted {
    fn said(&self) -> String {
        format!("“{}” was deleted", self.playlist.name)
    }
}

impl Shell {
    pub(super) fn playlist(&self, id: &str) -> Option<&Playlist> {
        self.collections.playlists.iter().find(|p| p.id == id)
    }

    pub(super) fn playlist_tracks(&self, id: &str) -> Vec<usize> {
        self.playlist(id)
            .map(|p| p.tracks.iter().filter_map(|k| self.library.by_key.get(k).copied()).collect())
            .unwrap_or_default()
    }

    /// Enter in the name field does what the button beside it does.
    pub(super) fn watch_playlist_name(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let field = self.new_playlist.clone();
        self._subscriptions.push(cx.subscribe_in(&field, window, |this, _, event: &InputEvent, window, cx| {
            if matches!(event, InputEvent::PressEnter { .. }) {
                this.take_name(window, cx);
            }
        }));
    }

    pub(super) fn ask(&mut self, asking: Asking, window: &mut Window, cx: &mut Context<Self>) {
        self.stop_asking(window, cx);
        if let Asking::Rename(id) = &asking {
            let Some(name) = self.playlist(id).map(|list| list.name.clone()) else { return };
            self.new_playlist.update(cx, |input, cx| {
                input.set_value(name, window, cx);
                // So that typing takes the place of the old name.
                input.select_all(window, cx);
            });
        }
        if !matches!(asking, Asking::Delete(_)) {
            // The menu this was chosen from gives the focus back as it closes.
            let field = self.new_playlist.clone();
            window.defer(cx, move |window, cx| field.update(cx, |input, cx| input.focus(window, cx)));
        }
        self.asking = Some(asking);
        cx.notify();
    }

    /// The same from a menu: in the playlist's row, or on its page where there
    /// are no rows.
    fn ask_about(&mut self, id: &str, asking: Asking, window: &mut Window, cx: &mut Context<Self>) {
        if self.view != View::Playlists {
            self.go(View::Playlist(id.into()), window, cx);
        }
        self.ask(asking, window, cx);
    }

    /// Leave all as it is. False when nothing was asked.
    pub(super) fn stop_asking(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(asked) = self.asking.take() else { return false };
        // The field is the one for a new playlist too, which has no name yet.
        if let Asking::Rename(_) = asked {
            self.empty_name(window, cx);
        }
        self.focus.focus(window, cx);
        cx.notify();
        true
    }

    fn empty_name(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.new_playlist.update(cx, |input, cx| input.set_value("", window, cx));
    }

    /// Do with the name in the field what was asked. It stays open until there is one.
    fn take_name(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self.asking.clone() {
            Some(Asking::NewName) => {
                self.create_playlist(window, cx);
            }
            Some(Asking::Rename(id)) => {
                let name = self.new_playlist.read(cx).value().to_string();
                if tidied(&name).is_none() {
                    return;
                }
                if rename(&mut self.collections.playlists, &id, &name) {
                    self.save_collections();
                }
                self.stop_asking(window, cx);
            }
            Some(Asking::SaveQueue) => {
                let keys: Vec<TrackKey> = self.own_queue().iter().map(|track| track.key()).collect();
                if let Some(id) = self.create_playlist(window, cx) {
                    self.fill_playlist(&id, &keys, cx);
                }
            }
            Some(Asking::Delete(_)) | None => {}
        }
    }

    /// Create a playlist from the name field. Returns its id.
    pub(super) fn create_playlist(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<String> {
        let name = tidied(&self.new_playlist.read(cx).value())?;
        let id = config::new_id();
        self.collections.playlists.push(Playlist { id: id.clone(), name, tracks: Vec::new() });
        self.save_collections();
        self.asking = None;
        self.empty_name(window, cx);
        // The name field is about to disappear; keep focus in the window so shortcuts work.
        self.focus.focus(window, cx);
        cx.notify();
        Some(id)
    }

    /// Add tracks to a playlist, skipping ones already in it or no longer in
    /// the library.
    pub(super) fn add_to_playlist(&mut self, id: &str, tracks: Vec<TrackKey>, cx: &mut Context<Self>) {
        let keys = self.keys_of(held_tracks(&self.library, &tracks));
        if !keys.is_empty() {
            self.fill_playlist(id, &keys, cx);
        }
    }

    fn fill_playlist(&mut self, id: &str, keys: &[TrackKey], cx: &mut Context<Self>) {
        let Some(playlist) = self.collections.playlists.iter_mut().find(|p| p.id == id) else { return };
        let (added, there) = add(&mut playlist.tracks, keys);
        self.notice = Some(said_added(&playlist.name, added, there));
        if added > 0 {
            self.save_collections();
        }
        cx.notify();
    }

    pub(super) fn remove_from_playlist(&mut self, id: &str, key: &TrackKey, cx: &mut Context<Self>) {
        if let Some(playlist) = self.collections.playlists.iter_mut().find(|p| p.id == id) {
            playlist.tracks.retain(|k| k != key);
            self.save_collections();
            cx.notify();
        }
    }

    /// Delete a playlist. What is said then can also bring it back.
    fn delete_playlist(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.stop_asking(window, cx);
        let Some(deleted) = delete(&mut self.collections.playlists, id) else { return };
        // First, so that it gives way to what is said when it goes wrong.
        self.notice = Some(deleted.said());
        self.deleted = Some(deleted);
        self.save_collections();
        let page = View::Playlist(id.into());
        self.trail.forget(&self.view, |left| *left == page);
        if self.view == page {
            self.step_back(window, cx);
        }
        cx.notify();
    }

    /// Whether the notice is about a playlist that can be brought back.
    pub(super) fn notice_undoes(&self) -> bool {
        self.notice.is_some() && self.notice == self.deleted.as_ref().map(Deleted::said)
    }

    pub(super) fn undo_delete(&mut self, cx: &mut Context<Self>) {
        let Some(deleted) = self.deleted.take() else { return };
        self.notice = None;
        put_back(&mut self.collections.playlists, deleted);
        self.save_collections();
        cx.notify();
    }

    // ---- How it looks

    /// Right-click menu for one of your playlists, as a row or a card.
    pub(super) fn playlist_menu(&self, row: Stateful<Div>, id: &str, cx: &mut Context<Self>) -> AnyElement {
        let shell = cx.weak_entity();
        let id = id.to_string();
        let clicked: Clicked = {
            let id = id.clone();
            Rc::new(move |this| this.playlist_tracks(&id))
        };
        let empty = clicked(self).is_empty();
        row.context_menu(move |menu, _, cx| {
            let playlists = playlists_to_offer(&shell, cx);
            let menu = if empty {
                menu
            } else {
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
                    .map(|menu| playlist_items(menu, &shell, &playlists, Some(&id), clicked.clone()))
                    .separator()
            };
            let asks = |asking: fn(String) -> Asking| -> MenuAction {
                let id = id.clone();
                Rc::new(move |this, w, cx| this.ask_about(&id, asking(id.clone()), w, cx))
            };
            menu.item(menu_item(&shell, "Rename", asks(Asking::Rename)))
                .item(menu_item(&shell, "Delete", asks(Asking::Delete)))
        })
        .into_any_element()
    }

    /// What is being asked about this playlist, if something is.
    pub(super) fn asked_about(&self, list: &Playlist, p: Palette, cx: &mut Context<Self>) -> Option<Div> {
        match self.asking.as_ref()? {
            Asking::Rename(id) if *id == list.id => Some(self.name_panel("Rename", p, cx)),
            Asking::Delete(id) if *id == list.id => Some(self.sure_panel(list, p, cx)),
            _ => None,
        }
    }

    /// The field for a name. `done` is what the button says that takes it.
    pub(super) fn name_panel(&self, done: &'static str, p: Palette, cx: &mut Context<Self>) -> Div {
        panel(p)
            .items_end()
            .on_action(cx.listener(|this, _: &input::Escape, window, cx| {
                this.stop_asking(window, cx);
            }))
            .child(
                v_flex()
                    .flex_1()
                    .gap_1()
                    .child(div().text_xs().text_color(p.on_surface_variant).child("Playlist name"))
                    .child(Input::new(&self.new_playlist)),
            )
            .child(self.leave_button("Cancel", cx))
            .child(
                Button::new("take-playlist-name")
                    .primary()
                    .rounded(ButtonRounded::Size(px(20.)))
                    .label(done)
                    .on_click(cx.listener(|this, _, window, cx| this.take_name(window, cx))),
            )
    }

    fn sure_panel(&self, list: &Playlist, p: Palette, cx: &mut Context<Self>) -> Div {
        let id = list.id.clone();
        panel(p)
            .items_center()
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .child(div().font_weight(FontWeight::MEDIUM).child(format!("Delete “{}”?", list.name)))
                    .child(div().text_sm().text_color(p.on_surface_variant).child(what_goes(list.tracks.len()))),
            )
            .child(self.leave_button("Keep it", cx))
            .child(
                Button::new("delete-playlist-now")
                    .danger()
                    .rounded(ButtonRounded::Size(px(20.)))
                    .label("Delete")
                    .on_click(cx.listener(move |this, _, window, cx| this.delete_playlist(&id, window, cx))),
            )
    }

    fn leave_button(&self, label: &'static str, cx: &mut Context<Self>) -> Button {
        Button::new("leave-playlist").ghost().rounded(ButtonRounded::Size(px(20.))).label(label).on_click(cx.listener(
            |this, _, window, cx| {
                this.stop_asking(window, cx);
            },
        ))
    }
}

fn panel(p: Palette) -> Div {
    h_flex().p_4().gap_3().rounded(px(16.)).bg(p.surface_container_low)
}

/// What a playlist takes with it when it is deleted.
fn what_goes(count: usize) -> String {
    match count {
        0 => "There is nothing in it.".into(),
        1 => "It has 1 song, and the song itself stays.".into(),
        _ => format!("It has {}, and the songs themselves stay.", plural(count, "song")),
    }
}

/// A name as it is kept, or nothing where none is left of it.
fn tidied(name: &str) -> Option<String> {
    let name: String = name.trim().chars().take(NAME).collect();
    let name = name.trim_end();
    (!name.is_empty()).then(|| name.into())
}

/// False when nothing is different now.
fn rename(playlists: &mut [Playlist], id: &str, name: &str) -> bool {
    let playlist = playlists.iter_mut().find(|playlist| playlist.id == id);
    match playlist.zip(tidied(name)) {
        Some((playlist, name)) if playlist.name != name => {
            playlist.name = name;
            true
        }
        _ => false,
    }
}

fn delete(playlists: &mut Vec<Playlist>, id: &str) -> Option<Deleted> {
    let place = playlists.iter().position(|playlist| playlist.id == id)?;
    Some(Deleted { place, playlist: playlists.remove(place) })
}

fn put_back(playlists: &mut Vec<Playlist>, deleted: Deleted) {
    if playlists.iter().all(|playlist| playlist.id != deleted.playlist.id) {
        playlists.insert(deleted.place.min(playlists.len()), deleted.playlist);
    }
}

/// Put the songs at the end, each once and none that is in it already. Gives
/// how many that were, and how many were there before.
fn add(tracks: &mut Vec<TrackKey>, songs: &[TrackKey]) -> (usize, usize) {
    let mut held: HashSet<TrackKey> = tracks.iter().cloned().collect();
    let before = tracks.len();
    let there = songs.iter().collect::<HashSet<_>>().into_iter().filter(|key| held.contains(key)).count();
    tracks.extend(songs.iter().filter(|key| held.insert((*key).clone())).cloned());
    (tracks.len() - before, there)
}

/// What is said when songs were to go into a playlist, `there` of which were
/// in it before.
fn said_added(name: &str, added: usize, there: usize) -> String {
    match (added, there) {
        (1, 0) => format!("Added to {name}"),
        (_, 0) => format!("Added {} to {name}", plural(added, "song")),
        (0, 1) => format!("It is in {name} already"),
        (0, _) => format!("All {} are in {name} already", plural(there, "song")),
        (_, 1) => format!("Added {} to {name}. The other one was in it already.", plural(added, "song")),
        _ => format!("Added {} to {name}. The other {there} were in it already.", plural(added, "song")),
    }
}

#[cfg(test)]
mod tests {
    // Not `super::*`: GPUI has a `test` attribute of its own.
    use super::{Locator, NAME, Playlist, TrackKey, add, delete, put_back, rename, said_added, tidied, what_goes};

    fn songs(ids: &[&str]) -> Vec<TrackKey> {
        ids.iter().map(|id| TrackKey { source_id: "s".into(), locator: Locator::Subsonic((*id).into()) }).collect()
    }

    fn three() -> Vec<Playlist> {
        let list = |id: &str, name: &str, ids: &[&str]| Playlist { id: id.into(), name: name.into(), tracks: songs(ids) };
        vec![list("1", "Night", &["a", "b"]), list("2", "Night", &["c"]), list("3", "Empty", &[])]
    }

    #[test]
    fn a_name_is_trimmed_and_not_endless() {
        assert_eq!(tidied("  Night drive \n").as_deref(), Some("Night drive"));
        assert_eq!([tidied(""), tidied("   ")], [None, None]);
        assert_eq!(tidied(&"夜".repeat(300)).unwrap(), "夜".repeat(NAME));
        assert_eq!(tidied(&format!("{} b", "a".repeat(NAME - 1))).unwrap(), "a".repeat(NAME - 1), "cut at a space");
    }

    #[test]
    fn a_new_name_changes_nothing_else() {
        let mut lists = three();
        assert!(rename(&mut lists, "2", " Empty "), "two may have the same name");
        let mut wanted = three();
        wanted[1].name = "Empty".into();
        assert_eq!(lists, wanted);

        assert!(!rename(&mut lists, "2", "Empty"), "it is that already");
        assert!(!rename(&mut lists, "2", "  "));
        assert!(!rename(&mut lists, "9", "Gone"));
        assert_eq!(lists, wanted);
    }

    #[test]
    fn a_deleted_playlist_comes_back_where_it_was() {
        for id in ["1", "2", "3"] {
            let mut lists = three();
            let deleted = delete(&mut lists, id).expect("it is there");
            assert!(lists.len() == 2 && lists.iter().all(|list| list.id != id));
            assert_eq!(deleted.said(), format!("“{}” was deleted", deleted.playlist.name));
            put_back(&mut lists, deleted);
            assert_eq!(lists, three());
        }
        assert_eq!(delete(&mut three(), "9"), None);
    }

    #[test]
    fn a_deleted_playlist_comes_back_once_and_fits_what_is_left() {
        let mut lists = three();
        let last = delete(&mut lists, "3").unwrap();
        delete(&mut lists, "1");
        put_back(&mut lists, last.clone());
        put_back(&mut lists, last);
        assert_eq!(lists, three()[1..]);
    }

    #[test]
    fn of_an_album_only_what_is_missing_goes_in() {
        let mut tracks = songs(&["x", "b", "d"]);
        assert_eq!(add(&mut tracks, &songs(&["a", "b", "c", "d", "a"])), (2, 2));
        assert_eq!(tracks, songs(&["x", "b", "d", "a", "c"]), "what was in it stays in its order");
        assert_eq!(add(&mut tracks, &songs(&["a", "b"])), (0, 2));
    }

    #[test]
    fn a_queue_is_saved_in_its_order_with_each_song_once() {
        let mut queue = songs(&["c", "a", "c", "b"]);
        // Two servers can give their songs the same ids.
        queue.push(TrackKey { source_id: "other".into(), ..queue[1].clone() });
        let mut tracks = Vec::new();
        assert_eq!(add(&mut tracks, &queue), (4, 0));
        assert_eq!(tracks, [&queue[0], &queue[1], &queue[3], &queue[4]].map(Clone::clone));
    }

    #[test]
    fn it_is_said_how_many_went_in() {
        let said = |added, there| said_added("Mix", added, there);
        assert_eq!(said(1, 0), "Added to Mix");
        assert_eq!(said(12, 0), "Added 12 songs to Mix");
        assert_eq!(said(0, 1), "It is in Mix already");
        assert_eq!(said(0, 12), "All 12 songs are in Mix already");
        assert_eq!(said(1, 1), "Added 1 song to Mix. The other one was in it already.");
        assert_eq!(said(5, 7), "Added 5 songs to Mix. The other 7 were in it already.");
    }

    #[test]
    fn it_is_asked_with_how_many_songs_are_in_it() {
        assert_eq!([0, 1, 12].map(what_goes), [
            "There is nothing in it.",
            "It has 1 song, and the song itself stays.",
            "It has 12 songs, and the songs themselves stay.",
        ]);
    }
}
