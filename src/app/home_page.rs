//! The Home page: its sections in the user's order, in one of five layouts.
//! Whatever the layout, a section shows its things as cards in a row, as a
//! grid or as a list, in the room it has.

use symphh_engine::home::{self, Layout, Section, Shape, shape_of};

use super::*;

/// From this much room on, something can stand beside the rest.
const BESIDE: f32 = 880.;
/// How wide a card is, and how far from the next.
const CARD: f32 = 184.;
const SMALL_CARD: f32 = 120.;
const GAP: f32 = 8.;
/// A line of songs narrower than this leaves out the album and the source.
const NARROW: f32 = 640.;
/// How high the tiles beside the banner are together, and how far apart all are.
const TILES: f32 = 416.;
const TILE_GAP: f32 = 14.;
/// How far something on a tile keeps from its edge.
const INSIDE: f32 = 18.;
/// How much of the big picture the first section is laid over.
const OVER: f32 = 76.;
/// How many things a row of cards has at most.
const IN_A_ROW: usize = 12;

/// The room a section has, and how much it may put there.
#[derive(Clone, Copy)]
struct Space {
    wide: f32,
    card: f32,
    /// No higher than this, as on a small tile.
    high: Option<f32>,
    /// How many lines a list has at most, where the page gives it no more.
    lines: Option<usize>,
    /// Lists go on in as many columns as fit.
    columns: bool,
    /// It stands on a tile, which the small tiles on it have to be told from.
    raised: bool,
}

impl Space {
    fn page(wide: f32) -> Self {
        Self { wide, card: CARD, high: None, lines: None, columns: false, raised: false }
    }
}

/// How the banner is drawn.
#[derive(Clone, Copy, PartialEq)]
enum Banner {
    Usual,
    /// Over the whole width of the page, this high.
    Big(f32),
    /// On a tile, this high.
    Tile(f32),
    Low,
}

/// One thing a section shows.
enum Item {
    /// An album, and what is said under its title.
    Album(usize, String),
    Artist(usize),
    Playlist(Listed),
    /// A song, and what is said of it in place of its length.
    Song(usize, Option<String>),
}

/// A playlist as Home and the wide list of tabs show it.
pub(super) struct Listed {
    pub name: String,
    pub said: String,
    pub tracks: Vec<usize>,
    pub view: View,
    /// The id of one of the user's own, which has a menu.
    pub own: Option<String>,
}

/// How wide the banner, the tiles beside it and the list beside those are, in
/// a page with this much room. What is not there leaves its room to the rest.
pub(super) fn tile_widths(room: f32, gap: f32, there: [bool; 3]) -> [f32; 3] {
    const SHARES: [f32; 3] = [0.42, 0.33, 0.25];
    let of = |n: usize| if there[n] { SHARES[n] } else { 0. };
    let (all, many) = ((0..3).map(of).sum::<f32>(), there.iter().filter(|there| **there).count());
    let free = room - gap * many.saturating_sub(1) as f32;
    [0, 1, 2].map(|n| if all > 0. { free * of(n) / all } else { 0. })
}

/// How high the big picture is on a page this high.
fn big_height(page: f32) -> f32 {
    (page * 0.64).clamp(300., 470.)
}

/// How many things to ask for, where `in_a_row` fit side by side.
fn wanted(section: Section, shape: Shape, space: Space, in_a_row: usize) -> usize {
    let list = match section {
        Section::MostPlayed => 5,
        Section::LikedLately => 4,
        Section::NewTracks => 30,
        _ => 6,
    };
    match shape {
        // The playlists are all there, as they always were.
        Shape::Row if section == Section::Playlists => usize::MAX,
        // In a very wide window more of them fit.
        Shape::Row => IN_A_ROW.max(in_a_row + 1),
        Shape::Grid if section.is_songs() => (2 * list).min(30),
        Shape::Grid => 2 * in_a_row,
        Shape::List if space.columns => (2 * list).min(30),
        Shape::List => space.lines.unwrap_or(list),
    }
}

impl Shell {
    /// The column of the page, as wide as the user lets it get, in the middle
    /// of a page wider than that.
    pub(super) fn home_column(&self) -> Div {
        let column = v_flex().w_full().mx_auto();
        match self.settings.home_width {
            Some(wide) => column.max_w(px(wide as f32)),
            None => column,
        }
    }

    /// The sections that are shown, in the user's order, with how each is.
    pub(super) fn home_sections(&self) -> Vec<(Section, Shape)> {
        let all = home::arranged(&self.settings.home).into_iter().filter(|(_, on)| *on);
        all.map(|(section, _)| (section, shape_of(&self.settings.home_shapes, section))).collect()
    }

    /// Home: its sections in the user's order. Which there are, where they
    /// stand and how all of it is laid out is chosen in Settings.
    pub(super) fn home_page(&self, p: Palette, cx: &mut Context<Self>) -> AnyElement {
        let page = scroll_page("home", &self.page_scroll).above(self.foot());
        let big = self.settings.home_layout == Layout::Big;
        if let Some(album) = self.featured().filter(|_| big) {
            let high = big_height(self.pane.1);
            let rest = self.home_sections().into_iter().filter(|(section, _)| section.moves()).collect::<Vec<_>>();
            let rest = self.in_one_column(&rest, Space::page(self.home_room), p, cx);
            return page
                // To the edges of the page, past its padding.
                .child(div().flex_none().mx(px(-32.)).mt(px(-32.)).child(self.home_banner_part(album, Banner::Big(high), p, cx)))
                .child(self.home_column().mt(px(-32. - OVER)).child(rest))
                .into_any_element();
        }
        page.child(self.home_column().gap_8().children(self.home_head(p)).child(self.home_laid_out(p, cx))).into_any_element()
    }

    /// The page's name, and how much there is.
    fn home_head(&self, p: Palette) -> Option<Div> {
        if self.settings.home_layout == Layout::Compact {
            return None;
        }
        let lib = &self.library;
        let several = (!self.picks_source()).then(|| self.shown_sources().count());
        let holds = holdings(several, lib.shown_albums, lib.shown_tracks);
        let holds = div().text_sm().text_color(p.on_surface_variant).child(holds);
        Some(v_flex().gap_1().children(self.page_title("Home")).child(holds))
    }

    /// All sections in the chosen layout.
    pub(super) fn home_laid_out(&self, p: Palette, cx: &mut Context<Self>) -> Div {
        let (room, sections) = (self.home_room, self.home_sections());
        let page = Space::page(room);
        match self.settings.home_layout {
            Layout::Banner | Layout::Big => self.in_one_column(&sections, page, p, cx),
            Layout::Compact => self.in_one_column(&sections, Space { card: SMALL_CARD, columns: true, ..page }, p, cx),
            Layout::Columns => self.in_two_columns(&sections, p, cx),
            Layout::Tiles => self.on_tiles(&sections, p, cx),
        }
    }

    fn in_one_column(&self, sections: &[(Section, Shape)], space: Space, p: Palette, cx: &mut Context<Self>) -> Div {
        let banner = match self.settings.home_layout {
            Layout::Compact => Banner::Low,
            // While it is arranged the picture keeps to the column.
            Layout::Big => Banner::Big(300.),
            _ => Banner::Usual,
        };
        let parts: Vec<Div> =
            sections.iter().filter_map(|(section, shape)| self.home_part(*section, *shape, space, banner, false, p, cx)).collect();
        v_flex().w_full().min_w_0().gap(px(self.home_gap(if space.card < CARD { 22. } else { 32. }))).children(parts)
    }

    /// How far apart the sections are. While they are arranged there is a bar
    /// on the edge of each.
    fn home_gap(&self, usual: f32) -> f32 {
        if self.arranging { usual.max(66.) } else { usual }
    }

    fn in_two_columns(&self, sections: &[(Section, Shape)], p: Palette, cx: &mut Context<Self>) -> Div {
        let room = self.home_room;
        let there = self.with_something(sections);
        let (page, lists) = home::in_columns(&there, room >= BESIDE);
        if lists.is_empty() {
            return self.in_one_column(&there, Space::page(room), p, cx);
        }
        let side = (room * 0.27).clamp(300., 420.);
        let gap = self.home_gap(24.);
        let of = |some: Vec<Section>| there.iter().copied().filter(|(section, _)| some.contains(section)).collect::<Vec<_>>();
        let main = self.in_one_column(&of(page), Space::page(room - side - gap), p, cx);
        let space = Space { lines: Some(6), raised: true, ..Space::page(side - 2. * INSIDE) };
        let lists: Vec<Div> = of(lists)
            .into_iter()
            .filter_map(|(section, shape)| self.home_part(section, shape, space, Banner::Usual, false, p, cx))
            .collect();
        let card = v_flex()
            .flex_none()
            .w(px(side))
            .p(px(INSIDE))
            .gap(px(self.home_gap(24.)))
            .rounded(px(24.))
            .bg(p.surface_container_low)
            .children(lists);
        h_flex().w_full().items_start().gap(px(gap)).child(div().flex_1().min_w_0().child(main)).child(card)
    }

    fn on_tiles(&self, sections: &[(Section, Shape)], p: Palette, cx: &mut Context<Self>) -> Div {
        let (room, gap) = (self.home_room, self.home_gap(TILE_GAP));
        let there = self.with_something(sections);
        let banner = there.iter().any(|(section, _)| *section == Section::Featured);
        let tiled = home::tiled(&there, room >= BESIDE);
        let shape = |section: Section| there.iter().find(|(one, _)| *one == section).map_or(Shape::Row, |(_, shape)| *shape);
        let mut tile = |section: Section, wide: f32, high: Option<f32>| {
            let space = Space {
                wide: wide - 2. * INSIDE,
                // What the name over it and the padding leave.
                high: high.map(|high| high - 2. * INSIDE - 40.),
                lines: high.map(|high| ((high - 2. * INSIDE - 40.) / 56.).floor().max(1.) as usize),
                raised: true,
                ..Space::page(room)
            };
            let how = if room >= BESIDE { Banner::Tile(high.unwrap_or(TILES)) } else { Banner::Usual };
            let part = self.home_part(section, shape(section), space, how, true, p, cx)?;
            Some(part.w(px(wide)).flex_none().when_some(high, |part, high| part.h(px(high))))
        };
        let many = tiled.middle.len() as f32;
        let wide = tile_widths(room, gap, [banner && room >= BESIDE, !tiled.middle.is_empty(), tiled.side.is_some()]);
        let first = (banner && room < BESIDE).then(|| tile(Section::Featured, room, None)).flatten();
        let top = (room >= BESIDE && wide.iter().any(|wide| *wide > 0.)).then(|| {
            let each = (TILES - gap * (many - 1.)) / many.max(1.);
            let middle: Vec<Div> = tiled.middle.iter().filter_map(|section| tile(*section, wide[1], Some(each))).collect();
            h_flex()
                .items_start()
                .gap(px(gap))
                .children(banner.then(|| tile(Section::Featured, wide[0], Some(TILES))).flatten())
                .children((!middle.is_empty()).then(|| v_flex().flex_none().gap(px(gap)).children(middle)))
                .children(tiled.side.and_then(|section| tile(section, wide[2], Some(TILES))))
        });
        let lines: Vec<Div> = tiled
            .lines
            .iter()
            .map(|line| {
                let many = line.len() as f32;
                let wide = (room - gap * (many - 1.)) / many;
                h_flex().items_start().gap(px(gap)).children(line.iter().filter_map(|section| tile(*section, wide, None)).collect::<Vec<_>>())
            })
            .collect();
        v_flex().w_full().min_w_0().gap(px(gap)).children(first).children(top).children(lines)
    }

    /// The sections that have something to show. While they are arranged all
    /// of them are there.
    pub(super) fn with_something(&self, sections: &[(Section, Shape)]) -> Vec<(Section, Shape)> {
        let holds = |section: Section| match section {
            Section::Featured => self.featured().is_some(),
            _ => !self.home_items(section, 1).is_empty(),
        };
        sections.iter().copied().filter(|(section, _)| self.arranging || holds(*section)).collect()
    }

    /// One section as it stands on the page, or `None` when it has nothing to
    /// show. While Home is arranged it says so instead. `tile`: on one of its own.
    #[allow(clippy::too_many_arguments)]
    fn home_part(
        &self,
        section: Section,
        shape: Shape,
        space: Space,
        banner: Banner,
        tile: bool,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        let plain = section == Section::Featured;
        let drawn = match section {
            Section::Featured => self.featured().map(|album| div().child(self.home_banner_part(album, banner, p, cx))),
            _ => self.home_section(section, shape, space, p, cx),
        };
        let drawn = match drawn {
            Some(drawn) => drawn,
            None if self.arranging => v_flex()
                .gap_2()
                .child(section_name(section))
                .child(div().text_sm().text_color(p.on_surface_variant).child("Nothing to show yet.")),
            None => return None,
        };
        let drawn = if tile && !(plain && self.featured().is_some()) {
            drawn.size_full().overflow_hidden().p(px(INSIDE)).rounded(px(24.)).bg(p.surface_container_low)
        } else {
            drawn.w_full().min_w_0()
        };
        Some(self.to_arrange(drawn, section, space.wide, tile, p, cx))
    }

    // ---- What a section shows

    /// At most `most` of the things of a section.
    fn home_items(&self, section: Section, most: usize) -> Vec<Item> {
        let lib = &self.library;
        let by = |album: usize| Item::Album(album, lib.albums[album].artist.clone());
        let songs = |tracks: Vec<usize>| tracks.into_iter().map(|track| Item::Song(track, None)).collect();
        match section {
            Section::Featured => Vec::new(),
            Section::JumpBackIn | Section::RecentlyPlayed => {
                home::recent_albums(lib, &self.history, most).into_iter().map(by).collect()
            }
            Section::RecentlyAdded => lib.recent_albums.iter().take(most).copied().map(by).collect(),
            Section::Explore => {
                let albums = self.home_explore.iter().copied().filter(|album| *album < lib.shown_albums);
                albums.take(most).map(by).collect()
            }
            Section::RecentlyReleased => {
                let said = |album: usize| match lib.albums[album].year {
                    Some(year) => format!("{year} · {}", lib.albums[album].artist),
                    None => lib.albums[album].artist.clone(),
                };
                home::released(lib, most).into_iter().map(|album| Item::Album(album, said(album))).collect()
            }
            Section::Artists => {
                let artists = self.home_artists.iter().copied().filter(|artist| *artist < lib.artists.len());
                artists.take(most).map(Item::Artist).collect()
            }
            Section::Playlists => self.all_playlists().into_iter().take(most).map(Item::Playlist).collect(),
            Section::MostPlayed => home::most_played(lib, &self.history, most)
                .into_iter()
                .map(|(track, count)| Item::Song(track, Some(plural(count as usize, "play"))))
                .collect(),
            Section::LikedLately => songs(home::liked_lately(lib, &self.collections.liked, most)),
            Section::NewTracks => songs(lib.recent_tracks.iter().copied().take(most).collect()),
        }
    }

    /// The user's playlists and those of the servers, Liked songs first.
    pub(super) fn all_playlists(&self) -> Vec<Listed> {
        let liked = self.counted(&self.collections.liked);
        let mut all: Vec<Listed> = Vec::new();
        if liked > 0 {
            let (name, said) = ("Liked songs".to_string(), plural(liked, "song"));
            all.push(Listed { name, said, tracks: self.liked_tracks(), view: View::Liked, own: None });
        }
        all.extend(self.own_playlists().map(|list| Listed {
            name: list.name.clone(),
            said: plural(self.counted(&list.tracks), "song"),
            tracks: self.playlist_tracks(&list.id),
            view: View::Playlist(list.id.clone()),
            own: Some(list.id.clone()),
        }));
        for source in self.shown_sources() {
            for list in self.server_playlists.get(&source.id).into_iter().flat_map(|kept| &kept.lists) {
                let said = plural(list.songs, "song");
                all.push(Listed {
                    name: list.name.clone(),
                    said: if list.smart { format!("Smart · {said}") } else { said },
                    tracks: self.server_playlist_tracks(&source.id, &list.id).unwrap_or_default(),
                    view: View::ServerPlaylist { source: source.id.clone(), id: list.id.clone() },
                    own: None,
                });
            }
        }
        all
    }

    /// One of Home's sections, or `None` when it has nothing to show.
    fn home_section(&self, section: Section, shape: Shape, space: Space, p: Palette, cx: &mut Context<Self>) -> Option<Div> {
        // On a small tile the cards are as high as it lets them be.
        let card = space.high.map_or(space.card, |high| (high - 28.).clamp(72., space.card));
        // Small tiles with the name beside the cover, where that is how it always was.
        let tiles = shape == Shape::Grid && !section.is_songs() && (section == Section::JumpBackIn || space.high.is_some());
        let (in_a_row, wide) = match (tiles, space.high) {
            (true, None) => home::tiles_in_a_row(space.wide),
            (true, Some(_)) => home::columns_in(space.wide, 140., GAP),
            _ => home::columns_in(space.wide, card, GAP),
        };
        let mut items = self.home_items(section, wanted(section, shape, space, in_a_row));
        if shape == Shape::Grid && !section.is_songs() {
            items.truncate(home::whole_rows(items.len(), in_a_row));
        }
        if items.is_empty() {
            return None;
        }
        let at = section as usize;
        let ground = if space.raised { p.surface_container } else { p.surface_container_low };
        let dealt = matches!(section, Section::Explore | Section::Artists);
        let (body, moves) = match shape {
            Shape::Row => {
                let cards = items.iter().enumerate().map(|(n, item)| self.home_card((section, items.len()), n, item, card, space.high.is_some(), p, cx));
                let cards: Vec<AnyElement> = cards.collect();
                // The row Home always had keeps its handle, which the way back restores.
                let handle = match section {
                    Section::RecentlyAdded => self.recent_scroll.clone(),
                    _ => self.home_rows[&section].clone(),
                };
                let row = h_flex().id(("home-row", at)).w_full().gap(px(GAP)).items_start().track_scroll(&handle).overflow_x_scroll();
                (row.children(cards).into_any_element(), Some((handle, 3. * (card + GAP))))
            }
            Shape::Grid if !section.is_songs() => {
                let gap = if tiles && space.high.is_none() { home::TILE_GAP } else { GAP };
                let rows: Vec<Div> = items
                    .chunks(in_a_row)
                    .enumerate()
                    .map(|(row, chunk)| {
                        let drawn = chunk.iter().enumerate().map(|(n, item)| {
                            let n = row * in_a_row + n;
                            if tiles { self.home_tile(n, item, wide, ground, p, cx) } else { self.home_card((section, items.len()), n, item, wide, false, p, cx) }
                        });
                        h_flex().gap(px(gap)).items_start().children(drawn.collect::<Vec<_>>())
                    })
                    .collect();
                (v_flex().id(("home-grid", at)).gap(px(gap)).children(rows).into_any_element(), None)
            }
            Shape::Grid | Shape::List => {
                let columns = if shape == Shape::Grid || space.columns { home::columns_in(space.wide, 400., 16.).0.min(3) } else { 1 };
                let wide = (space.wide - 16. * (columns - 1) as f32) / columns as f32;
                let queue: Rc<Vec<usize>> = Rc::new(match section {
                    // What plays goes on through more than a short list shows.
                    Section::NewTracks => self.library.recent_tracks.iter().copied().take(30).collect(),
                    _ => items.iter().filter_map(|item| if let Item::Song(track, _) = item { Some(*track) } else { None }).collect(),
                });
                let lines = items.iter().enumerate().map(|(n, item)| self.home_line(section, n, item, wide, &queue, p, cx));
                let lines: Vec<AnyElement> = lines.collect();
                let high = lines.len().div_ceil(columns);
                let mut lines = lines.into_iter();
                // Down the first column, then on in the next.
                let columns: Vec<Div> =
                    (0..columns).map(|_| v_flex().w(px(wide)).flex_none().children(lines.by_ref().take(high).collect::<Vec<_>>())).collect();
                (h_flex().id(("home-list", at)).w_full().items_start().gap(px(16.)).children(columns).into_any_element(), None)
            }
        };
        let again = dealt.then(|| {
            small_round(("home-deal", at), Lucide::Shuffle, "Pick others").on_click(cx.listener(move |this, _, _, cx| {
                this.deal(section);
                cx.notify();
            }))
        });
        let moves = moves.filter(|_| space.high.is_none()).map(|(handle, step)| {
            let to = |id: &'static str, icon: IconName, tip: &'static str, by: f32| {
                let handle = handle.clone();
                small_round((id, at), icon, tip).on_click(cx.listener(move |_, _, _, cx| {
                    // Three cards at a time, and not past either end.
                    let (now, far) = (handle.offset(), handle.max_offset().x);
                    handle.set_offset(point((now.x + px(by)).clamp(-far, px(0.)), now.y));
                    cx.notify();
                }))
            };
            [to("home-back", IconName::ChevronLeft, "Back", step), to("home-on-row", IconName::ChevronRight, "On", -step)]
        });
        let head = h_flex()
            .flex_none()
            .justify_between()
            .items_center()
            .child(section_name(section))
            .child(h_flex().gap_1().children(again).children(moves.into_iter().flatten()));
        Some(v_flex().w_full().min_w_0().gap_3().child(head).child(body))
    }

    /// Something as a card. `bare`: its name only, where there is no room for more.
    #[allow(clippy::too_many_arguments)]
    fn home_card(&self, (section, many): (Section, usize), n: usize, item: &Item, wide: f32, bare: bool, p: Palette, cx: &mut Context<Self>) -> AnyElement {
        let said = |text: &str| if bare { String::new() } else { text.to_string() };
        match item {
            Item::Album(album, text) => self.album_menu(self.album_card_sized(*album, said(text), wide, p, cx), *album, cx),
            // Round pictures look larger than square ones.
            Item::Artist(artist) => self.artist_card_sized(*artist, if bare { wide } else { wide - 32. * wide / CARD }, p, cx),
            Item::Playlist(list) => {
                let card = self.playlist_card(n, &list.name, said(&list.said), &list.tracks, list.view.clone(), wide, p, cx);
                match &list.own {
                    Some(id) => self.playlist_menu(card, id, cx),
                    None => card.into_any_element(),
                }
            }
            Item::Song(track, text) => {
                let track = *track;
                let song = &self.library.tracks[track];
                let text = said(text.as_ref().unwrap_or(&song.artist));
                let card = card_of(("song-card", n), cover(self.library.cover_of(track), &song.album, px(wide - 16.), px(16.)), &song.title, text, wide, p)
                    .on_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
                        let shown = this.home_items(section, many);
                        let queue = shown.iter().filter_map(|item| if let Item::Song(track, _) = item { Some(*track) } else { None });
                        this.home_song(section, track, n, Rc::new(queue.collect()), event, window, cx)
                    }));
                self.track_menu(card, track, cx)
            }
        }
    }

    /// Something as a small tile: its picture, and its name beside it.
    fn home_tile(&self, n: usize, item: &Item, wide: f32, ground: Hsla, p: Palette, cx: &mut Context<Self>) -> AnyElement {
        match item {
            Item::Album(album, _) => self.album_tile(*album, wide, ground, p, cx),
            Item::Artist(artist) => {
                let artist = &self.library.artists[*artist];
                self.tile_to(n, artist.picture.as_ref(), &artist.name, View::Artist(artist.name.clone()), wide, ground, p, cx)
            }
            Item::Playlist(list) => {
                let picture = list.tracks.iter().find_map(|&track| self.library.cover_of(track));
                self.tile_to(n, picture, &list.name, list.view.clone(), wide, ground, p, cx)
            }
            Item::Song(..) => div().into_any_element(),
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn tile_to(&self, n: usize, picture: Option<&PathBuf>, name: &str, view: View, wide: f32, ground: Hsla, p: Palette, cx: &mut Context<Self>) -> AnyElement {
        small_tile(("home-tile", n), picture, name, wide, ground, p)
            .on_click(cx.listener(move |this, _, window, cx| this.go(view.clone(), window, cx)))
            .into_any_element()
    }

    /// Something as a line of a list.
    #[allow(clippy::too_many_arguments)]
    fn home_line(&self, section: Section, n: usize, item: &Item, wide: f32, queue: &Rc<Vec<usize>>, p: Palette, cx: &mut Context<Self>) -> AnyElement {
        match item {
            Item::Album(album, _) => self.album_row(*album, p, cx),
            Item::Artist(artist) => self.artist_row(*artist, p, cx),
            Item::Playlist(list) => {
                let picture = list.tracks.iter().find_map(|&track| self.library.cover_of(track));
                let view = list.view.clone();
                let line = line_of(("home-playlist", n), cover(picture, &list.name, px(40.), px(8.)), &list.name, &list.said, None, false, p)
                    .on_click(cx.listener(move |this, _, window, cx| this.go(view.clone(), window, cx)));
                match &list.own {
                    Some(id) => self.playlist_menu(line, id, cx),
                    None => line.into_any_element(),
                }
            }
            Item::Song(track, text) => {
                let (track, queue) = (*track, queue.clone());
                let song = &self.library.tracks[track];
                let line = if wide < NARROW {
                    let picture = cover(self.library.cover_of(track), &song.album, px(40.), px(8.));
                    let end = text.clone().unwrap_or_else(|| format_time(song.secs));
                    line_of(("home-song", n), picture, &song.title, &song.artist, Some(end), self.is_current(song), p)
                } else {
                    self.track_row_saying(("home-song", n), track, None, text.clone(), p)
                };
                let line = line.on_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
                    this.home_song(section, track, n, queue.clone(), event, window, cx)
                }));
                let line = self.track_menu(line, track, cx);
                if section != Section::MostPlayed {
                    return line;
                }
                let number = div().w(px(24.)).flex_none().text_sm().text_center().text_color(p.on_surface_variant);
                let number = number.child((n + 1).to_string());
                h_flex().items_center().child(number).child(div().flex_1().min_w_0().child(line)).into_any_element()
            }
        }
    }

    /// A song of a section was clicked: what it is played with.
    #[allow(clippy::too_many_arguments)]
    fn home_song(
        &mut self,
        section: Section,
        track: usize,
        n: usize,
        queue: Rc<Vec<usize>>,
        event: &ClickEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (queue, at) = match section {
            // Played from here, it goes on through the liked songs, which may
            // hold more than is shown.
            Section::LikedLately => home::liked_from(&self.library, &self.collections.liked, track),
            _ => (queue.to_vec(), n),
        };
        self.clicked(queue, at, event.click_count(), window, cx)
    }

    // ---- The banner

    /// Home's banner: one album on its own colours, with ways to play it and
    /// arrows to the others it was dealt.
    fn home_banner_part(&self, at: usize, how: Banner, p: Palette, cx: &mut Context<Self>) -> AnyElement {
        let album = &self.library.albums[at];
        let view = View::Album { artist: album.artist.clone(), title: album.title.clone() };
        let (play, queue) = (album.tracks.clone(), album.tracks.clone());
        let mut line = vec![album.artist.clone()];
        line.extend(album.year.map(|year| year.to_string()));
        line.push(plural(album.tracks.len(), "song"));
        let to_edges = matches!(how, Banner::Big(_)) && !self.arranging;
        let corner = px(if to_edges { 0. } else { 24. });
        // Under the names of the tabs it has corners like the page they are on.
        let top = if to_edges && self.titles_high(false) > 0. { PANEL_CORNER } else { corner };
        let behind = self.home_banner.drawn("home-banner", top, corner);
        let lit = behind.is_some();
        let (high, picture, letters) = match how {
            Banner::Usual => (252., 188., 44.),
            Banner::Big(high) => (high, (high - 130.).clamp(170., 320.), 60.),
            Banner::Tile(high) => (high, (high * 0.46).min(200.), 32.),
            Banner::Low => (120., 88., 26.),
        };
        let play = cx.listener(move |this: &mut Self, _: &ClickEvent, window: &mut Window, cx: &mut Context<Self>| {
            this.in_their_order();
            this.play(play.clone(), 0, window, cx)
        });
        let open = view.clone();
        let picture = div()
            .id("featured-cover")
            .flex_none()
            .cursor_pointer()
            .on_click(cx.listener(move |this, _, window, cx| this.go(open.clone(), window, cx)))
            .child(cover(album.cover.as_ref(), &album.title, px(picture), px(if high < 200. { 14. } else { 20. })));
        let words = v_flex()
            .flex_1()
            .min_w_0()
            .gap_1()
            .when(how != Banner::Low, |words| {
                words.child(div().text_xs().font_weight(FontWeight::MEDIUM).child("FROM YOUR LIBRARY"))
            })
            .child(
                div()
                    .id("featured-title")
                    .font_family(DISPLAY_FONT)
                    .font_weight(FontWeight::MEDIUM)
                    .text_size(px(letters))
                    .line_height(px((letters * 1.1).ceil()))
                    .truncate()
                    .cursor_pointer()
                    .on_click(cx.listener(move |this, _, window, cx| this.go(view.clone(), window, cx)))
                    .child(album.title.clone()),
            )
            .child(div().text_sm().truncate().child(line.join(" · ")));
        // Large and round, where there is no room for its name.
        let round = |play: Box<dyn Fn(&ClickEvent, &mut Window, &mut App)>| {
            Button::new("featured-play")
                .primary()
                .flex_none()
                .rounded(ButtonRounded::Size(px(26.)))
                .size(px(52.))
                .icon(Icon::new(IconName::Play).with_size(px(22.)))
                .tooltip("Play")
                .on_click(move |event, window, cx| play(event, window, cx))
        };
        let pill = |id: &'static str| Button::new(id).rounded(ButtonRounded::Size(px(20.)));
        let others = self.banner_turns(p, cx);
        let body = match how {
            Banner::Usual | Banner::Big(_) => {
                let add = pill("featured-queue").outline().icon(Icon::new(Lucide::ListPlus)).label("Add to queue").on_click(
                    cx.listener(move |this, _, window, cx| this.enqueue(queue.clone(), false, window, cx)),
                );
                let buttons = h_flex()
                    .pt_3()
                    .gap_2()
                    .items_center()
                    .child(pill("featured-play").primary().icon(Icon::new(IconName::Play)).label("Play").on_click(play))
                    .child(add);
                let row = h_flex().size_full().gap(px(28.)).items_center();
                if how == Banner::Usual {
                    div().absolute().inset_0().p_8().child(row.child(picture).child(words.child(buttons)))
                } else {
                    // The first section lies over the foot of it.
                    let over = if to_edges { OVER } else { 0. };
                    let buttons = buttons.children(others.map(|others| others.pl_3()));
                    let row = self.home_column().h_full().child(row.child(words.child(buttons)).child(picture));
                    return self
                        .banner_ground(high, corner, p)
                        .rounded_t(top)
                        .children(behind.map(|behind| div().absolute().inset_0().child(behind)))
                        .children(banner_shade(lit, corner, p).map(|shade| shade.rounded_t(top)))
                        .when(to_edges, |banner| {
                            banner.child(div().absolute().left_0().right_0().bottom_0().h(px(high * 0.5)).bg(linear_gradient(
                                180.,
                                linear_color_stop(p.surface.opacity(0.), 0.),
                                linear_color_stop(p.surface, 1.),
                            )))
                        })
                        .child(div().absolute().top_0().left_0().right_0().bottom(px(over)).px_8().child(row))
                        .into_any_element();
                }
            }
            Banner::Tile(_) => div().absolute().inset_0().p_6().child(
                v_flex()
                    .size_full()
                    .justify_between()
                    .child(h_flex().w_full().items_start().justify_between().child(picture).children(others.map(|others| others.flex_none())))
                    .child(h_flex().w_full().gap_4().items_end().child(words).child(round(Box::new(play)))),
            ),
            Banner::Low => div().absolute().inset_0().p_4().pr_6().child(
                h_flex()
                    .size_full()
                    .gap_5()
                    .items_center()
                    .child(picture)
                    .child(words)
                    .children(others.map(|others| others.flex_none()))
                    .child(round(Box::new(play))),
            ),
        };
        let others = (how == Banner::Usual).then(|| self.banner_turns(p, cx)).flatten();
        self.banner_ground(high, corner, p)
            .children(behind)
            .children(banner_shade(lit, corner, p))
            .child(body)
            .children(others.map(|others| others.absolute().right(px(20.)).bottom(px(18.))))
            .into_any_element()
    }

    fn banner_ground(&self, high: f32, corner: Pixels, p: Palette) -> Div {
        div().relative().flex_none().w_full().h(px(high)).rounded(corner).bg(p.surface_container_low)
    }

    /// The dots and arrows that turn the banner to another album.
    fn banner_turns(&self, p: Palette, cx: &mut Context<Self>) -> Option<Div> {
        let many = self.home_featured.len();
        if many < 2 {
            return None;
        }
        let shown = self.home_at % many;
        let turn = |id: &'static str, icon: IconName, tip: &'static str, by: usize| {
            Button::new(id).rounded(ButtonRounded::Size(px(18.))).w(px(36.)).h(px(36.)).icon(Icon::new(icon)).tooltip(tip).on_click(
                cx.listener(move |this, _, _, cx| {
                    this.home_at = (this.home_at + by) % this.home_featured.len().max(1);
                    cx.notify();
                }),
            )
        };
        let back = turn("featured-back", IconName::ChevronLeft, "The one before", many - 1);
        let on = turn("featured-on", IconName::ChevronRight, "The next one", 1);
        let dots = (0..many).map(|n| div().size(px(6.)).rounded_full().bg(if n == shown { p.on_surface } else { p.on_surface.opacity(0.35) }));
        Some(h_flex().gap_1().items_center().child(h_flex().gap_1p5().mr_2().children(dots)).child(back).child(on))
    }
}

/// Darker (or lighter) where the words are, so that they stand out.
fn banner_shade(lit: bool, corner: Pixels, p: Palette) -> Option<Div> {
    lit.then(|| {
        div().absolute().inset_0().rounded(corner).bg(linear_gradient(
            90.,
            linear_color_stop(p.surface.opacity(0.55), 0.),
            linear_color_stop(p.surface.opacity(0.), 1.),
        ))
    })
}

fn section_name(section: Section) -> Div {
    div().min_w_0().truncate().font_family(DISPLAY_FONT).text_lg().font_weight(FontWeight::MEDIUM).child(section.name())
}

fn small_round(id: impl Into<ElementId>, icon: impl Into<Icon>, tip: &'static str) -> Button {
    Button::new(id).ghost().rounded(ButtonRounded::Size(px(20.))).icon(icon.into()).tooltip(tip)
}

/// A card: a picture, a name, and something said under it.
pub(super) fn card_of(id: impl Into<ElementId>, picture: AnyElement, name: &str, said: String, wide: f32, p: Palette) -> Stateful<Div> {
    v_flex()
        .id(id)
        .flex_none()
        .w(px(wide))
        .p_2()
        .gap_2()
        .rounded(px(20.))
        .cursor_pointer()
        .hover(|s| s.bg(p.hover()))
        .child(picture)
        .child(
            v_flex()
                .px_1()
                .child(div().text_sm().font_weight(FontWeight::MEDIUM).truncate().child(name.to_string()))
                .when(!said.is_empty(), |words| words.child(div().text_xs().text_color(p.on_surface_variant).truncate().child(said))),
        )
}

/// A small tile: a picture, and a name beside it.
pub(super) fn small_tile(id: impl Into<ElementId>, picture: Option<&PathBuf>, name: &str, wide: f32, ground: Hsla, p: Palette) -> Stateful<Div> {
    h_flex()
        .id(id)
        .flex_none()
        .w(px(wide))
        .h(px(56.))
        .pr_3()
        .gap_3()
        .items_center()
        .rounded(px(12.))
        .bg(ground)
        .cursor_pointer()
        .hover(|s| s.bg(p.surface_container_high))
        .child(cover(picture, name, px(56.), px(12.)))
        .child(div().flex_1().min_w_0().text_sm().font_weight(FontWeight::MEDIUM).truncate().child(name.to_string()))
}

/// A line of a list that has little room: a picture, a name, what is said
/// under it, and something short at its end.
#[allow(clippy::too_many_arguments)]
fn line_of(id: impl Into<ElementId>, picture: AnyElement, name: &str, said: &str, end: Option<String>, lit: bool, p: Palette) -> Stateful<Div> {
    h_flex()
        .id(id)
        .h(ROW)
        .w_full()
        .flex_none()
        .px_2()
        .gap_3()
        .items_center()
        .rounded(px(12.))
        .cursor_pointer()
        .map(|line| if lit { line.bg(p.secondary_container) } else { line.hover(|s| s.bg(p.hover())) })
        .child(picture)
        .child(
            v_flex()
                .flex_1()
                .min_w_0()
                .child(div().text_sm().font_weight(FontWeight::MEDIUM).truncate().when(lit, |name| name.text_color(p.primary)).child(name.to_string()))
                .child(div().text_xs().text_color(p.on_surface_variant).truncate().child(said.to_string())),
        )
        .children(end.map(|end| div().flex_none().text_sm().text_color(p.on_surface_variant).child(end)))
}

#[cfg(test)]
mod tests {
    use symphh_engine::home::{Section, Shape};

    use super::{Space, big_height, tile_widths, wanted};

    #[test]
    fn the_tiles_of_a_line_end_where_the_page_does() {
        for room in [880., 1116., 1320., 2400.] {
            for there in [[true; 3], [true, true, false], [true, false, true], [false, true, true], [false, true, false]] {
                let wide = tile_widths(room, 14., there);
                let many = there.iter().filter(|there| **there).count() as f32;
                assert!((wide.iter().sum::<f32>() + 14. * (many - 1.) - room).abs() < 0.01, "{room} {there:?}: {wide:?}");
                assert!(wide.iter().zip(there).all(|(wide, there)| (*wide > 0.) == there));
            }
        }
        // Each is wide enough for what is on it at the least.
        let [banner, middle, side] = tile_widths(super::BESIDE, 14., [true; 3]);
        assert!(banner > 340. && middle > 270. && side > 200., "{banner} {middle} {side}");
    }

    #[test]
    fn the_big_picture_leaves_room_for_what_is_under_it() {
        // In the lowest window there is the first section can still be seen.
        assert!(big_height(452.) + 100. < 452.);
        assert_eq!(big_height(2000.), 470.);
    }

    #[test]
    fn each_section_shows_as_much_as_it_did() {
        let page = Space::page(1116.);
        let usual = |section: Section| wanted(section, section.usual_shape(), page, 4);
        assert_eq!(usual(Section::JumpBackIn), 8);
        assert_eq!(usual(Section::RecentlyAdded), 12);
        assert_eq!([usual(Section::MostPlayed), usual(Section::LikedLately), usual(Section::NewTracks)], [5, 4, 30]);
        assert_eq!(usual(Section::Playlists), usize::MAX);
        // And no more than fits on a tile.
        let tile = Space { lines: Some(3), ..page };
        assert_eq!(wanted(Section::NewTracks, Shape::List, tile, 4), 3);
    }
}
