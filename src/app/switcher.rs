//! One source at a time, or several together: picking the one that is shown,
//! the pill in the title bar and the panel under it that do so, and the
//! setting between the two.
//!
//! What is shown and what may play are two things. Nothing here but switching
//! to several touches the queue, and that only for a source switched off.

use gpui_kit::component::window_paddings;

use super::*;

/// The setting, what it does, and more words to find it by.
const SEVERAL: [&str; 3] = [
    "Multiple sources",
    "See the music of all your sources together",
    "switch between sources, one server at a time, single source, all servers",
];

/// What the search field says while it is empty.
pub(super) fn search_hint(several: bool) -> &'static str {
    if several { "Search all sources" } else { "Search" }
}

impl Shell {
    /// Whether one source is shown while there are others to pick.
    pub(super) fn picks_source(&self) -> bool {
        !self.settings.several_sources && self.sources.len() > 1
    }

    /// Show this source in place of the one that is shown, where it is one at
    /// a time.
    pub(super) fn show_source(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        if self.picks_source() && self.source(id).is_some() && !self.shows(id) {
            self.turn_to(id, window, cx);
        }
    }

    /// Have this source be the one that is shown, and keep that.
    pub(super) fn turn_to(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.settings.shown_source = Some(id.to_string());
        self.save_settings();
        // Its lists are other ones, so they are seen from their top.
        for list in [&self.tracks_scroll, &self.albums_scroll, &self.artists_scroll, &self.playlist_scroll] {
            list.scroll_to_item(0, ScrollStrategy::Top);
        }
        self.results.list.scroll_to(ListOffset::default());
        if matches!(self.view, View::Home | View::Playlists) {
            self.page_scroll.set_offset(Point::default());
            self.recent_scroll.set_offset(Point::default());
        }
        self.show_anew(window, cx);
    }

    /// Show the sources that are on together, or one at a time.
    fn show_several(&mut self, several: bool, window: &mut Window, cx: &mut Context<Self>) {
        // What one is looking at is not to vanish.
        let off = self.settings.one_source(&self.sources).filter(|source| several && !source.enabled);
        if let Some(id) = off.map(|source| source.id.clone())
            && !self.save_enabled(&id, true, cx)
        {
            return;
        }
        self.settings.several_sources = several;
        self.save_settings();
        self.search.update(cx, |input, cx| input.set_placeholder(search_hint(several), window, cx));
        self.drop_hidden_songs(window, cx);
        self.show_anew(window, cx);
    }

    /// Others are shown than before: the library is of those, pages of what is
    /// out of sight now are left, and what was not read yet is read.
    pub(super) fn show_anew(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.rebuild(cx);
        // What another source said of an artist is not for these, and the page
        // of one may stay open.
        self.biographies = Biographies::default();
        self.leave_gone_pages(window, cx);
        if let View::Artist(name) = self.view.clone() {
            self.ask_biography(&name, cx);
        }
        for source in self.shown_sources().cloned().collect::<Vec<_>>() {
            self.bring_in(source, window, cx);
        }
    }

    /// Whether a page is of something that is not shown any more.
    pub(super) fn is_gone(&self, view: &View) -> bool {
        match view {
            View::Playlist(id) => !self.own_playlists().any(|list| list.id == *id),
            View::ServerPlaylist { source, .. } => !self.shows(source),
            view => !in_library(&self.library, view),
        }
    }

    /// From a page that is gone, go to the one it hangs under. Back leads to
    /// none of them either.
    fn leave_gone_pages(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let here = self.place(cx);
        if let Some(parent) = here.view.parent().filter(|_| self.is_gone(&here.view)) {
            // A search over it goes on, in what is shown now.
            let query = here.query.clone();
            let place = self.trail.leave(here, parent);
            self.show(Place { query, ..place }, window, cx);
            return;
        }
        let mut trail = std::mem::take(&mut self.trail);
        trail.forget(&here.view, |view| self.is_gone(view));
        self.trail = trail;
    }

    // ---- What is seen of it ----------------------------------------------

    /// The setting, on the Sources page and among the settings.
    pub(super) fn several_sources_row(&self, p: Palette, cx: &mut Context<Self>) -> Setting {
        let [name, what, words] = SEVERAL;
        let switch = Switch::new("several-sources")
            .checked(self.settings.several_sources)
            .accessibility_label(name)
            .on_click(cx.listener(|this, on: &bool, window, cx| this.show_several(*on, window, cx)));
        setting_row(name, what, switch, p).also(words)
    }

    /// The name of the source that is shown, which opens the list of them. Only
    /// where there is another to pick. In a narrow window its name is cut.
    pub(super) fn source_pill(&self, p: Palette, cx: &mut Context<Self>) -> Option<AnyElement> {
        let shown = self.settings.one_source(&self.sources).filter(|_| self.picks_source())?;
        let left = self.source_pill_left.clone();
        let look = ButtonCustomVariant::new(cx)
            .foreground(p.on_surface_variant)
            .hover(p.secondary_container)
            .active(p.secondary_container);
        let name = shown.name_among(&self.sources);
        let pill = Button::new("source-pill")
            .custom(look)
            .small()
            .bg(p.surface_container_high)
            .rounded(ButtonRounded::Size(px(16.)))
            .w_full()
            .h(px(32.))
            .pl_3()
            .pr_2()
            .selected(self.picking_source)
            .aria_expanded(self.picking_source)
            .accessibility_label(format!("Source shown: {name}"))
            .tooltip("Show another source")
            .label(name)
            .child(Icon::new(IconName::ChevronDown).with_size(px(14.)).flex_none())
            .on_click(cx.listener(|this, _, _, cx| {
                this.picking_source = !this.picking_source;
                cx.notify();
            }));
        Some(
            div()
                .relative()
                .min_w_0()
                .max_w(px(220.))
                .ml_1()
                .occlude()
                .child(
                    // Some Linux desktops leave the window's frame to the app,
                    // and the shell is set in by it.
                    canvas(
                        move |area, window, _| left.set(area.origin.x - window_paddings(window).left),
                        |_, _, _, _| (),
                    )
                    .absolute()
                    .inset_0(),
                )
                .child(pill)
                .into_any_element(),
        )
    }

    /// The sources to pick the shown one from, under the pill. A click beside
    /// it closes it.
    pub(super) fn source_panel(&self, p: Palette, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !self.picking_source || !self.picks_source() {
            return None;
        }
        let rows: Vec<_> = self.sources.iter().enumerate().map(|(n, source)| self.source_row(n, source, p, cx)).collect();
        let manage = h_flex()
            .id("manage-sources")
            .flex_none()
            .h(px(40.))
            .px_3()
            .items_center()
            .rounded(px(12.))
            .text_sm()
            .text_color(p.on_surface_variant)
            .cursor_pointer()
            .hover(|s| s.bg(p.hover()))
            .on_click(cx.listener(|this, _, window, cx| {
                this.picking_source = false;
                this.go(View::Sources, window, cx);
            }))
            .child("Manage sources");
        Some(
            div()
                .id("source-scrim")
                .absolute()
                .inset_0()
                .occlude()
                .on_click(cx.listener(|this, _, _, cx| {
                    this.picking_source = false;
                    cx.notify();
                }))
                .child(
                    v_flex()
                        .id("source-panel")
                        .absolute()
                        .top(px(52.))
                        .left(self.source_pill_left.get())
                        .w(px(340.))
                        .max_h(relative(0.7))
                        .p_2()
                        .gap_1()
                        .rounded(px(20.))
                        .bg(p.surface_container_high)
                        .shadow_lg()
                        .on_click(|_, _, cx| cx.stop_propagation())
                        .child(
                            div()
                                .flex_none()
                                .px_3()
                                .pt_2()
                                .pb_1()
                                .font_family(DISPLAY_FONT)
                                .font_weight(FontWeight::MEDIUM)
                                .child("Your sources"),
                        )
                        .child(v_flex().id("source-list").flex_1().min_h_0().overflow_y_scrollbar().children(rows))
                        .child(manage),
                )
                .into_any_element(),
        )
    }

    fn source_row(&self, n: usize, source: &SourceConfig, p: Palette, cx: &mut Context<Self>) -> Stateful<Div> {
        let (id, shown) = (source.id.clone(), self.shows(&source.id));
        h_flex()
            .id(("source-row", n))
            .h(ROW)
            .flex_none()
            .px_3()
            .gap_3()
            .items_center()
            .rounded(px(12.))
            .cursor_pointer()
            .hover(|s| s.bg(p.hover()))
            .on_click(cx.listener(move |this, _, window, cx| {
                this.picking_source = false;
                this.show_source(&id, window, cx);
                cx.notify();
            }))
            .child(source_sign(source, p))
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .child(div().text_sm().font_weight(FontWeight::MEDIUM).truncate().child(source.name_among(&self.sources)))
                    .child(div().text_xs().text_color(p.on_surface_variant).truncate().child(source.location())),
            )
            .children(shown.then(|| Icon::new(IconName::Check).small().flex_none().text_color(p.primary)))
    }
}

#[cfg(test)]
mod tests {
    // Not `super::*`: GPUI has a `test` attribute of its own.
    use super::{SEVERAL, Words, search_hint};

    #[test]
    fn the_setting_is_found_by_what_one_would_call_it() {
        let words = Words::new(&SEVERAL);
        for query in ["multiple sources", "one server at a time", "switch source", "single", "all servers", "together"] {
            assert!(words.found_by(query), "{query}");
        }
        assert!(!words.found_by("lyrics"));
    }

    #[test]
    fn the_search_field_says_where_it_looks() {
        assert_eq!((search_hint(true), search_hint(false)), ("Search all sources", "Search"));
    }
}
