//! An album's page, and what it shares with the pages of artists and
//! playlists: the buttons that take all of their songs.

use super::*;

/// What an album's page lists.
#[derive(Debug, PartialEq)]
enum Line {
    /// The heading of a disc.
    Disc(u32),
    /// The song at this place on the album.
    Song(usize),
}

/// The songs of an album, given the disc each is on. With several discs each
/// has a heading. A song that does not say is on the first.
fn lines(discs: &[u32]) -> Vec<Line> {
    let disc = |n: usize| discs[n].max(1);
    let several = (1..discs.len()).any(|n| disc(n) != disc(0));
    let mut lines = Vec::new();
    for n in 0..discs.len() {
        if several && (n == 0 || disc(n) != disc(n - 1)) {
            lines.push(Line::Disc(disc(n)));
        }
        lines.push(Line::Song(n));
    }
    lines
}

/// What an album's line says after the artist.
fn detail(year: Option<u32>, songs: usize, secs: u32) -> String {
    let year = year.map(|year| format!("{year} · ")).unwrap_or_default();
    format!("{year}{} · {}", plural(songs, "track"), format_time(secs))
}

impl Shell {
    /// Play, Shuffle and Add to queue, for all songs of a page. With none
    /// they are dimmed.
    pub(super) fn song_buttons(&self, page: &'static str, songs: Vec<usize>, cx: &mut Context<Self>) -> Div {
        let none = songs.is_empty();
        let songs = Rc::new(songs);
        let (play, shuffle, queue) = (songs.clone(), songs.clone(), songs);
        let pill = |n: usize| Button::new((page, n)).flex_none().rounded(ButtonRounded::Size(px(20.))).disabled(none);
        h_flex()
            .flex_wrap()
            .gap_2()
            .child(pill(0).primary().icon(Icon::new(IconName::Play)).label("Play").on_click(cx.listener(
                move |this, _, window, cx| {
                    this.in_their_order();
                    this.play(play.to_vec(), 0, window, cx)
                },
            )))
            .child(pill(1).icon(Icon::new(Lucide::Shuffle)).label("Shuffle").on_click(
                cx.listener(move |this, _, window, cx| this.shuffle_all(shuffle.to_vec(), window, cx)),
            ))
            .child(pill(2).outline().icon(Icon::new(Lucide::ListPlus)).label("Add to queue").on_click(
                cx.listener(move |this, _, window, cx| this.enqueue(queue.to_vec(), false, window, cx)),
            ))
    }

    /// The top of a list of songs: the way back, its name with `change`
    /// beside it, and the buttons for all of them.
    pub(super) fn song_list_head(
        &self,
        name: String,
        detail: String,
        change: Vec<Button>,
        songs: Vec<usize>,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Div {
        v_flex()
            .flex_none()
            .px_8()
            .pt_6()
            .pb_4()
            .gap_3()
            .child(back_button(self.back_label(), cx.listener(|this, _, window, cx| this.step_back(window, cx))))
            .child(
                h_flex()
                    .gap_4()
                    .items_end()
                    .justify_between()
                    .child(
                        v_flex()
                            .gap_1()
                            .min_w_0()
                            .child(headline_text(name))
                            .child(div().text_sm().text_color(p.on_surface_variant).child(detail)),
                    )
                    .child(h_flex().gap_2().flex_none().children(change)),
            )
            .child(self.song_buttons("list-songs", songs, cx))
    }

    pub(super) fn album_page(&self, artist: &str, title: &str, p: Palette, cx: &mut Context<Self>) -> AnyElement {
        let Some(place) = self.library.albums.iter().position(|a| a.artist == artist && a.title == title) else {
            return empty_state(Lucide::Disc3, "Album not found", "It may have been removed from its source.", p)
                .into_any_element();
        };
        let album = &self.library.albums[place];
        let tracks = Rc::new(album.tracks.clone());
        let songs = || tracks.iter().map(|&i| &self.library.tracks[i]);
        let total: u32 = songs().map(|track| track.secs).sum();
        let detail = detail(album.year, tracks.len(), total);
        let discs: Vec<u32> = songs().map(|track| track.disc).collect();
        let rows: Vec<_> = lines(&discs)
            .into_iter()
            .map(|line| match line {
                Line::Disc(disc) => div()
                    .px_3()
                    .when(disc != discs[0].max(1), |heading| heading.pt_4())
                    .pb_1()
                    .text_sm()
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(p.on_surface_variant)
                    .child(format!("Disc {disc}"))
                    .into_any_element(),
                Line::Song(n) => {
                    let (i, queue) = (tracks[n], tracks.clone());
                    let row = self
                        .track_row(("album-track", n), i, Some(self.library.tracks[i].number), p)
                        .on_click(cx.listener(move |this, event: &ClickEvent, window, cx| this.clicked(queue.to_vec(), n, event.click_count(), window, cx)));
                    self.track_menu(row, i, cx)
                }
            })
            .collect();
        // By the album and not by name: artists are one whatever the case of
        // their letters. An album that only playlists show has none.
        let page = self.library.artists.iter().find(|artist| artist.albums.contains(&place));
        let artist = div().id("album-artist").min_w_0().truncate().child(album.artist.clone()).when_some(page, |name, page| {
            let page = View::Artist(page.name.clone());
            name.cursor_pointer()
                .hover(|name| name.underline())
                .on_click(cx.listener(move |this, _, window, cx| this.go(page.clone(), window, cx)))
        });
        scroll_page("album", &self.page_scroll).above(self.foot())
            .child(back_button(self.back_label(), cx.listener(|this, _, window, cx| this.step_back(window, cx))))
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
                            .child(
                                h_flex()
                                    .text_sm()
                                    .text_color(p.on_surface_variant)
                                    .child(artist)
                                    .child(div().flex_none().whitespace_nowrap().child(format!("\u{a0}· {detail}"))),
                            )
                            .child(self.song_buttons("album-songs", tracks.to_vec(), cx).pt_2()),
                    ),
            )
            .child(v_flex().children(rows))
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::{Line, detail, lines};

    #[test]
    fn an_album_of_several_discs_has_a_heading_for_each() {
        use Line::{Disc, Song};
        assert_eq!(lines(&[1, 1, 2]), [Disc(1), Song(0), Song(1), Disc(2), Song(2)]);
        assert_eq!(lines(&[1, 3, 3]), [Disc(1), Song(0), Disc(3), Song(1), Song(2)], "one that is not here");
        assert_eq!(lines(&[0, 0, 1, 2]), [Disc(1), Song(0), Song(1), Song(2), Disc(2), Song(3)], "without a number it is the first");
        for one in [&[1, 1][..], &[0, 0], &[0, 1], &[2, 2]] {
            assert_eq!(lines(one), [Song(0), Song(1)]);
        }
        assert_eq!(lines(&[]), []);
    }

    /// A click on a row plays the album from that song on.
    #[test]
    fn songs_keep_their_places_between_the_headings() {
        let discs: Vec<u32> = (0..40).map(|n| n / 9).collect();
        let songs: Vec<usize> = lines(&discs).into_iter().filter_map(|line| if let Line::Song(n) = line { Some(n) } else { None }).collect();
        assert_eq!(songs, (0..40).collect::<Vec<_>>());
    }

    #[test]
    fn an_albums_line_names_its_year_where_it_has_one() {
        assert_eq!(detail(Some(1999), 12, 2700), "1999 · 12 tracks · 45:00");
        assert_eq!(detail(None, 1, 60), "1 track · 1:00");
    }
}
