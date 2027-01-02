//! What the search box in the title bar finds: artists and albums as cards,
//! and the songs under them. It is one list, of which only what is in view is
//! drawn.

use gpui_kit::component::input;
use symphh_engine::library::Found;

use super::*;

/// How many artists are shown before all of them are asked for. There are as
/// many albums as fit in a row.
const ARTISTS: usize = 6;
/// The width of an artist's card with the gap behind it.
const ARTIST_STEP: f32 = 160.;

/// Something that is found besides songs.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Kind {
    Artists,
    Albums,
}

/// One row of the results.
#[derive(Debug, PartialEq)]
enum Row {
    Heading(Kind),
    /// Cards, by their places among those found.
    Cards(Kind, Range<usize>),
    SongsHeading,
    Song(usize),
}

/// How the results are arranged in rows.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Rows {
    /// How many cards are shown, and how many of them go in a row.
    artists: (usize, usize),
    albums: (usize, usize),
    songs: usize,
}

impl Rows {
    /// `whole`: which of them are shown to the last one. `columns`: how many
    /// artists and how many albums fit in a row.
    fn new(found: &Found, whole: [bool; 2], columns: (usize, usize)) -> Self {
        let shown = |many: usize, few: usize, whole: bool| if whole { many } else { many.min(few) };
        let artists = shown(found.artists.len(), ARTISTS.min(columns.0), whole[0]);
        let albums = shown(found.albums.len(), columns.1, whole[1]);
        Self { artists: (artists, columns.0.max(1)), albums: (albums, columns.1.max(1)), songs: found.tracks.len() }
    }

    /// How many rows a kind takes, with its heading.
    fn taken((cards, columns): (usize, usize)) -> usize {
        if cards == 0 { 0 } else { 1 + cards.div_ceil(columns) }
    }

    /// The row the first song is in.
    fn first_song(&self) -> usize {
        let above = Self::taken(self.artists) + Self::taken(self.albums);
        // With nothing but songs there is nothing to tell them from.
        above + usize::from(above > 0 && self.songs > 0)
    }

    fn count(&self) -> usize {
        self.first_song() + self.songs
    }

    fn at(&self, mut row: usize) -> Row {
        let songs = self.first_song();
        if row >= songs {
            return Row::Song(row - songs);
        }
        for (kind, held) in [(Kind::Artists, self.artists), (Kind::Albums, self.albums)] {
            let taken = Self::taken(held);
            if row < taken {
                let (cards, columns) = held;
                return match row {
                    0 => Row::Heading(kind),
                    n => Row::Cards(kind, (n - 1) * columns..(n * columns).min(cards)),
                };
            }
            row -= taken;
        }
        Row::SongsHeading
    }
}

/// What was found, and how it is shown.
pub(super) struct Results {
    found: Found,
    /// What it was found with.
    query: String,
    /// Whether all artists and all albums are shown, and not the first few.
    pub(super) whole: [bool; 2],
    /// How many artists and how many albums fit in a row.
    columns: (usize, usize),
    rows: Rows,
    pub(super) list: ListState,
    /// The song the arrow keys are at, and the keyboard while they are.
    at: usize,
    keys: FocusHandle,
}

impl Results {
    pub(super) fn new(cx: &App) -> Self {
        Self {
            found: Found::default(),
            query: String::new(),
            whole: [false; 2],
            columns: (1, 1),
            rows: Rows::default(),
            list: ListState::new(0, ListAlignment::Top, px(200.)),
            at: 0,
            keys: cx.focus_handle(),
        }
    }

    /// Show them as they were when they were left.
    pub(super) fn go_back_to(&mut self, whole: [bool; 2], place: ListOffset) {
        self.whole = whole;
        self.arrange();
        self.list.scroll_to(place);
    }

    /// Put what was found in its rows, if it fills others than before.
    /// Scrolled as it was, unless something else was searched for.
    fn arrange(&mut self) {
        let rows = Rows::new(&self.found, self.whole, self.columns);
        if rows != self.rows {
            let scrolled = self.list.logical_scroll_top();
            self.rows = rows;
            self.list.reset_with_uniform_height(rows.count(), ROW);
            self.list.scroll_to(scrolled);
        }
    }
}

/// How many cards of artists fit in a list `room` wide.
fn artist_columns(room: f32) -> usize {
    ((room + 8.) / ARTIST_STEP).floor().max(1.) as usize
}

/// How much was found of each kind that was: "2 artists · 1 album · 14 tracks".
fn said(found: &Found) -> String {
    let counts = [(found.artists.len(), "artist"), (found.albums.len(), "album"), (found.tracks.len(), "track")];
    counts.into_iter().filter(|(many, _)| *many > 0).map(|(many, what)| plural(many, what)).collect::<Vec<_>>().join(" · ")
}

impl Shell {
    /// Enter in the field plays the first song.
    pub(super) fn watch_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let field = self.search.clone();
        self._subscriptions.push(cx.subscribe_in(&field, window, |this, _, event: &InputEvent, window, cx| match event {
            InputEvent::Change => {
                this.refresh_results(cx);
                cx.notify();
            }
            InputEvent::PressEnter { .. } => this.play_result(0, window, cx),
            _ => {}
        }));
    }

    pub(super) fn refresh_results(&mut self, cx: &mut Context<Self>) {
        let query = self.search.read(cx).value().trim().to_string();
        self.results.found = self.library.found(&query);
        if query != self.results.query {
            self.results.query = query;
            self.results.whole = [false; 2];
            self.results.at = 0;
            self.results.list.scroll_to(ListOffset::default());
        }
        self.results.at = self.results.at.min(self.results.found.tracks.len().saturating_sub(1));
    }

    /// Before the window is drawn: the results in a list `room` wide.
    pub(super) fn arrange_results(&mut self, room: f32, window: &mut Window, cx: &mut Context<Self>) {
        self.results.columns = (artist_columns(room), self.columns);
        self.results.arrange();
        // The keyboard would be lost in a list that is no longer there.
        if self.results.rows.count() == 0 && self.results.keys.is_focused(window) {
            self.focus.focus(window, cx);
        }
    }

    fn play_result(&mut self, n: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.clicked(self.results.found.tracks.clone(), n, 1, window, cx);
        cx.notify();
    }

    /// Empty the search box, and have what it lay over back. False when there
    /// was nothing in it.
    pub(super) fn end_search(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.results.query.is_empty() {
            return false;
        }
        self.search.update(cx, |input, cx| input.set_value("", window, cx));
        self.refresh_results(cx);
        self.focus.focus(window, cx);
        cx.notify();
        true
    }

    /// The search box of the title bar.
    pub(super) fn library_search(&self, wide: Pixels, p: Palette, cx: &mut Context<Self>) -> Div {
        search_box(&self.search, wide, p)
            .occlude()
            .capture_action(cx.listener(|this, _: &input::MoveDown, window, cx| {
                if !this.results.found.tracks.is_empty() {
                    cx.stop_propagation();
                    this.results.keys.focus(window, cx);
                    this.mark_result(0, cx);
                }
            }))
            // The field empties itself first, and lets it pass once it is empty.
            .on_action(cx.listener(|this, _: &input::Escape, window, cx| {
                this.focus.focus(window, cx);
                this.go_back(window, cx);
            }))
    }

    fn mark_result(&mut self, n: usize, cx: &mut Context<Self>) {
        self.results.at = n;
        self.results.list.scroll_to_reveal_item(self.results.rows.first_song() + n);
        cx.notify();
    }

    fn result_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if event.keystroke.modifiers.modified() || !self.results.keys.is_focused(window) {
            return;
        }
        let (at, last) = (self.results.at, self.results.found.tracks.len().saturating_sub(1));
        match event.keystroke.key.as_str() {
            "down" => self.mark_result((at + 1).min(last), cx),
            "up" if at == 0 => {
                self.results.list.scroll_to(ListOffset::default());
                self.search.update(cx, |input, cx| input.focus(window, cx));
            }
            "up" => self.mark_result(at - 1, cx),
            "enter" => self.play_result(at, window, cx),
            _ => return,
        }
        cx.stop_propagation();
    }

    pub(super) fn search_page(&self, query: &str, p: Palette, cx: &mut Context<Self>) -> AnyElement {
        // A source that was just switched to may still have to be read.
        let reading = self.picks_source() && self.shown_sources().any(|source| self.is_syncing(&source.id));
        if reading && self.library.shown_tracks == 0 {
            return reading_library(p);
        }
        let Results { found, rows, list, keys, .. } = &self.results;
        if rows.count() == 0 {
            return empty_state(
                Lucide::Disc3,
                "Nothing found",
                &format!("No title, artist or album contains “{query}”."),
                p,
            )
            .into_any_element();
        }
        let scrolled = list.scroll_px_offset_for_scrollbar().y;
        let rows = gpui_kit::list(list.clone(), cx.processor(|this, row, window, cx| this.result_row(row, window, cx)));
        list_page()
            .track_focus(keys)
            .on_key_down(cx.listener(Self::result_key))
            .child(page_header(headline("Search"), said(found), p))
            .child(list_frame(rows.size_full().pl_5().pr_6().pb(self.foot()), -f32::from(scrolled), Scrollbar::vertical(list), p))
            .into_any_element()
    }

    fn result_row(&self, row: usize, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let p = cx.m3();
        let found = &self.results.found;
        match self.results.rows.at(row) {
            Row::Heading(kind) => self.kind_heading(kind, row > 0, cx),
            Row::SongsHeading => result_heading("Songs").pt_6().into_any_element(),
            Row::Cards(Kind::Artists, places) => {
                let cards = places.filter_map(|n| found.artists.get(n)).map(|&artist| self.artist_card(artist, p, cx));
                h_flex().w_full().gap_2().pb_2().items_start().children(cards.collect::<Vec<_>>()).into_any_element()
            }
            Row::Cards(Kind::Albums, places) => {
                let cards = places.filter_map(|n| found.albums.get(n)).map(|&album| {
                    let said = self.library.albums[album].artist.clone();
                    self.album_menu(self.album_card_sized(album, said, self.card, p, cx), album, cx)
                });
                h_flex().w_full().gap_2().pb_2().items_start().children(cards.collect::<Vec<_>>()).into_any_element()
            }
            Row::Song(n) => {
                let Some(&track) = found.tracks.get(n) else { return div().into_any_element() };
                let marked = n == self.results.at && self.results.keys.is_focused(window);
                let row = self
                    .track_row(("result", n), track, None, p)
                    .when(marked && !self.is_current(&self.library.tracks[track]), |row| row.bg(p.hover()))
                    .when(marked, |row| row.border_1().border_color(p.primary))
                    .on_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
                        // A click gives the list the keyboard, which goes on from here.
                        this.results.at = n;
                        this.clicked(this.results.found.tracks.clone(), n, event.click_count(), window, cx)
                    }));
                self.track_menu(row, track, cx)
            }
        }
    }

    /// The name of a kind, and a button that shows all there are of it.
    fn kind_heading(&self, kind: Kind, below: bool, cx: &mut Context<Self>) -> AnyElement {
        let (name, id, found, shown) = match kind {
            Kind::Artists => ("Artists", "all-artists", self.results.found.artists.len(), self.results.rows.artists.0),
            Kind::Albums => ("Albums", "all-albums", self.results.found.albums.len(), self.results.rows.albums.0),
        };
        let whole = self.results.whole[kind as usize];
        let button = (shown < found || whole).then(|| {
            Button::new(id)
                .ghost()
                .rounded(ButtonRounded::Size(px(20.)))
                .label(if whole { "Show fewer".to_string() } else { format!("Show all {found}") })
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.results.whole[kind as usize] = !whole;
                    cx.notify();
                }))
        });
        result_heading(name).when(below, |heading| heading.pt_4()).children(button).into_any_element()
    }
}

fn result_heading(name: &'static str) -> Div {
    h_flex()
        .w_full()
        .px_3()
        .pb_2()
        .gap_4()
        .items_center()
        .justify_between()
        // As high without a button as with one.
        .child(div().py_1().font_family(DISPLAY_FONT).text_lg().font_weight(FontWeight::MEDIUM).child(name))
}

#[cfg(test)]
mod tests {
    use super::{Found, Kind, Row, Rows, artist_columns, said};

    fn found(artists: usize, albums: usize, tracks: usize) -> Found {
        Found { artists: (0..artists).collect(), albums: (0..albums).collect(), tracks: (0..tracks).collect() }
    }

    fn all(rows: Rows) -> Vec<Row> {
        (0..rows.count()).map(|row| rows.at(row)).collect()
    }

    #[test]
    fn songs_alone_look_as_they_did() {
        let rows = Rows::new(&found(0, 0, 3), [false; 2], (7, 5));
        assert_eq!(all(rows), [Row::Song(0), Row::Song(1), Row::Song(2)]);
        assert_eq!(Rows::new(&found(0, 0, 0), [false; 2], (7, 5)).count(), 0);
    }

    #[test]
    fn artists_and_albums_stand_over_the_songs() {
        let rows = Rows::new(&found(2, 9, 2), [false; 2], (7, 5));
        let wanted = [
            Row::Heading(Kind::Artists),
            Row::Cards(Kind::Artists, 0..2),
            Row::Heading(Kind::Albums),
            Row::Cards(Kind::Albums, 0..5),
            Row::SongsHeading,
            Row::Song(0),
            Row::Song(1),
        ];
        assert_eq!(all(rows), wanted);
        assert_eq!(rows.at(rows.first_song()), Row::Song(0));
        // An album whose songs are all hidden from the list leaves no heading over nothing.
        assert_eq!(all(Rows::new(&found(0, 1, 0), [false; 2], (7, 5))), [Row::Heading(Kind::Albums), Row::Cards(Kind::Albums, 0..1)]);
    }

    #[test]
    fn all_of_a_kind_are_shown_once_they_are_asked_for() {
        let found = found(20, 12, 1);
        let few = Rows::new(&found, [false; 2], (16, 12));
        assert_eq!((few.artists.0, few.albums.0), (6, 12), "no more than six artists, however wide the window");
        assert_eq!(Rows::new(&found, [false; 2], (4, 4)).artists.0, 4, "one row, where fewer fit");
        let whole = Rows::new(&found, [true, false], (7, 5));
        assert_eq!((whole.artists.0, whole.albums.0), (20, 5));
        let cards: Vec<Row> = all(whole).into_iter().take(5).collect();
        let row = |places| Row::Cards(Kind::Artists, places);
        assert_eq!(cards, [Row::Heading(Kind::Artists), row(0..7), row(7..14), row(14..20), Row::Heading(Kind::Albums)]);
    }

    #[test]
    fn cards_of_artists_fill_the_row_and_no_more() {
        // The list in a window of 960, 1280 and 2560.
        assert_eq!([812., 1132., 2412., 100.].map(artist_columns), [5, 7, 15, 1]);
        for room in [812_f32, 1132., 2412.] {
            assert!(artist_columns(room) as f32 * 160. - 8. <= room);
        }
    }

    #[test]
    fn it_says_how_much_was_found_of_each_kind() {
        assert_eq!(said(&found(2, 1, 1400)), "2 artists · 1 album · 1,400 tracks");
        assert_eq!(said(&found(0, 0, 1)), "1 track", "as it did");
    }
}
