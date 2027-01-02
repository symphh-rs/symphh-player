//! Where the tabs are: down the left side in one of four ways, in the bar
//! along the top, as the title of the page, or in a bar over its foot. Which
//! there are and in what order is the user's too.

use symphh_engine::home::{TabPlace, arranged_names, placed, saved_names};

use super::*;

/// What lies between the page and the edge of the window where no tabs are.
const MARGIN: f32 = 12.;
/// How much of the page's foot the floating bar takes, with what is around it.
const DOCK: f32 = 84.;
/// How high the tabs are as the title of the page.
const TITLES: f32 = 64.;

/// How much of the window's left side the tabs take, or the margin there.
pub(super) fn beside(place: TabPlace) -> f32 {
    match place {
        TabPlace::Rail | TabPlace::Groups => 88.,
        TabPlace::Slim => 64.,
        TabPlace::Wide => 216.,
        TabPlace::Top | TabPlace::Title | TabPlace::Dock => MARGIN,
    }
}

/// How far apart `many` tabs are in a rail `high`, each `tab` high: as far as
/// looks well, and closer in a low window.
fn apart(high: f32, many: usize, tab: f32) -> f32 {
    ((high - 24. - many as f32 * tab) / many.max(1) as f32).clamp(2., 16.)
}

/// How wide a tab in the bar along the top is with its name.
fn named_width(name: &str) -> f32 {
    // The sign, its distance, the padding, and about this much for a letter.
    18. + 8. + 28. + name.chars().count() as f32 * 7.8
}

/// What the bar along the top has room for in a window `wide`, of which `else_`
/// is for other things: whether all tabs have their names, and how wide the
/// search box is.
pub(super) fn along_top(wide: f32, names: &[&str], else_: f32) -> (bool, f32) {
    const SEARCH: f32 = 200.;
    let gaps = 4. * names.len() as f32;
    let left = wide - else_ - gaps;
    let all: f32 = names.iter().map(|name| named_width(name)).sum();
    let named = all + SEARCH <= left;
    // With signs alone, the open one still has its name.
    let longest = names.iter().map(|name| named_width(name)).fold(0., f32::max);
    let tabs = if named { all } else { 40. * names.len().saturating_sub(1) as f32 + longest };
    (named, (left - tabs).clamp(140., 440.))
}

/// A tab on its way to another place, as it is under the pointer.
pub(super) struct DraggedTab(pub Tab);

impl Render for DraggedTab {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = cx.m3();
        h_flex()
            .px_4()
            .py_2()
            .gap_2()
            .rounded_full()
            .shadow_lg()
            .bg(p.secondary_container)
            .text_color(p.on_secondary_container)
            .text_sm()
            .child(Icon::new(self.0.icon()).small())
            .child(self.0.label())
    }
}

impl Tab {
    /// What it is called in the settings file.
    pub(super) fn key(self) -> &'static str {
        match self {
            Tab::Home => "home",
            Tab::Tracks => "tracks",
            Tab::Albums => "albums",
            Tab::Artists => "artists",
            Tab::Playlists => "playlists",
            Tab::Sources => "sources",
        }
    }
}

/// All tabs in the user's order, each with whether it is shown. Home always is.
pub(super) fn in_order(settings: &Settings) -> Vec<(Tab, bool)> {
    let names = Tab::ALL.map(Tab::key);
    let tab = |key: &str| Tab::ALL.into_iter().find(|tab| tab.key() == key);
    let all = arranged_names(&settings.tabs, &names, Tab::Home.key());
    all.into_iter().filter_map(|(key, on)| Some((tab(key)?, on))).collect()
}

impl Shell {
    fn shown_tabs(&self) -> Vec<Tab> {
        in_order(&self.settings).into_iter().filter(|(_, on)| *on).map(|(tab, _)| tab).collect()
    }

    /// Change the order of the tabs, or which are shown, and keep it.
    pub(super) fn arrange_tabs(&mut self, change: impl FnOnce(&[(Tab, bool)]) -> Vec<(Tab, bool)>, cx: &mut Context<Self>) {
        let tabs: Vec<(&str, bool)> = change(&in_order(&self.settings)).into_iter().map(|(tab, on)| (tab.key(), on)).collect();
        self.settings.tabs = saved_names(&tabs);
        self.save_settings();
        cx.notify();
    }

    /// Whether the tabs float over the foot of the page now. In the
    /// now-playing page nothing does.
    pub(super) fn floats(&self) -> bool {
        self.settings.tab_place == TabPlace::Dock && !self.was_immersive
    }

    /// How much room a page leaves below the last of what is on it.
    pub(super) fn foot(&self) -> Pixels {
        px(if self.floats() { DOCK } else { 0. })
    }

    /// How high the tabs over the page are, if they are there.
    pub(super) fn titles_high(&self, immersive: bool) -> f32 {
        if self.settings.tab_place == TabPlace::Title && !immersive { TITLES } else { 0. }
    }

    /// The name of a tab's page over it, unless the tabs say it there.
    pub(super) fn page_title(&self, name: &'static str) -> Option<Div> {
        (self.settings.tab_place != TabPlace::Title).then(|| headline(name))
    }

    /// The tab whose page is open. None is while there is something searched for.
    fn open_tab(&self, cx: &App) -> Option<Tab> {
        self.view.tab().filter(|_| self.search.read(cx).value().trim().is_empty())
    }

    /// What every tab does wherever it is: it opens its page, and is dragged
    /// to another place while Home is being arranged. `across`: the tabs stand
    /// beside each other.
    fn tab(&self, drawn: Stateful<Div>, tab: Tab, across: bool, p: Palette, cx: &mut Context<Self>) -> Stateful<Div> {
        let drawn = drawn.cursor_pointer().on_click(cx.listener(move |this, _, window, cx| this.go(tab.view(), window, cx)));
        if !self.arranging {
            return drawn;
        }
        let order: Vec<Tab> = in_order(&self.settings).into_iter().map(|(tab, _)| tab).collect();
        let at = |tab: Tab| order.iter().position(|one| *one == tab);
        let here = at(tab);
        let places: Vec<(Tab, Option<usize>)> = order.iter().map(|&tab| (tab, at(tab))).collect();
        drawn
            .on_drag(DraggedTab(tab), |dragged, _, _, cx| {
                let tab = dragged.0;
                cx.new(|_| DraggedTab(tab))
            })
            // A line on the side it will be at.
            .drag_over::<DraggedTab>(move |drawn, dragged, _, _| {
                let from = places.iter().find(|(tab, _)| *tab == dragged.0).and_then(|(_, at)| *at);
                let drawn = drawn.border_color(p.primary);
                match (from.cmp(&here), across) {
                    (std::cmp::Ordering::Less, true) => drawn.border_r_2(),
                    (std::cmp::Ordering::Less, false) => drawn.border_b_2(),
                    (std::cmp::Ordering::Greater, true) => drawn.border_l_2(),
                    (std::cmp::Ordering::Greater, false) => drawn.border_t_2(),
                    _ => drawn,
                }
            })
            .on_drop(cx.listener(move |this, dragged: &DraggedTab, _, cx| {
                let dragged = dragged.0;
                this.arrange_tabs(|tabs| placed(tabs, dragged, tab), cx)
            }))
    }

    // ---- Down the left side

    /// The tabs down the left side of the window, `None` where they are
    /// somewhere else.
    pub(super) fn nav_rail(&self, p: Palette, cx: &mut Context<Self>) -> AnyElement {
        let open = self.open_tab(cx);
        let tabs = self.shown_tabs();
        // As high as the page beside it.
        let high = self.pane.1;
        let side = v_flex().w(px(beside(self.settings.tab_place))).h_full().flex_none().items_center().pt_3();
        match self.settings.tab_place {
            TabPlace::Rail => {
                let gap = apart(high, tabs.len(), 52.);
                side.gap(px(gap)).children(tabs.into_iter().map(|tab| self.rail_tab(tab, open, p, cx))).into_any_element()
            }
            TabPlace::Groups => {
                // What is not for browsing stands at the foot.
                let (foot, tabs): (Vec<Tab>, Vec<Tab>) = tabs.into_iter().partition(|tab| *tab == Tab::Sources);
                let gap = apart(high - 34., tabs.len() + foot.len() + 1, 52.);
                let line = || div().flex_none().w(px(32.)).h(px(1.)).bg(p.outline_variant);
                let mut tabs = tabs.into_iter().map(|tab| self.rail_tab(tab, open, p, cx)).collect::<Vec<_>>().into_iter();
                let first = tabs.next();
                let foot: Vec<AnyElement> = foot.into_iter().map(|tab| self.rail_tab(tab, open, p, cx)).collect();
                let lit = self.view == View::Settings && self.search.read(cx).value().trim().is_empty();
                let settings = rail_sign("rail-settings", IconName::Settings, "Settings", lit, p)
                    .cursor_pointer()
                    .on_click(cx.listener(|this, _, window, cx| this.go(View::Settings, window, cx)));
                let rest: Vec<AnyElement> = tabs.collect();
                let lined = !rest.is_empty();
                side.pb_3()
                    .gap(px(gap))
                    .children(first)
                    .children(lined.then(line))
                    .children(rest)
                    .child(div().flex_1())
                    .child(line())
                    .children(foot)
                    .child(settings)
                    .into_any_element()
            }
            TabPlace::Slim => {
                let gap = apart(high, tabs.len(), 48.).min(8.);
                let tabs = tabs.into_iter().map(|tab| {
                    let lit = Some(tab) == open;
                    let sign = div()
                        .id(tab.label())
                        .flex_none()
                        .size(px(48.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(px(16.))
                        .map(|sign| lit_or_plain(sign, lit, p))
                        .tooltip(says(tab.label()))
                        .child(Icon::new(tab.icon()).with_size(px(22.)).text_color(on_tab(lit, p)));
                    self.tab(sign, tab, false, p, cx)
                });
                let tabs: Vec<_> = tabs.collect();
                side.gap(px(gap)).children(tabs).into_any_element()
            }
            TabPlace::Wide => {
                let tabs: Vec<_> = tabs.into_iter().map(|tab| {
                    let lit = Some(tab) == open;
                    let row = self.named_tab(tab, lit, p).w_full().h(px(44.)).px_4().gap_3();
                    self.tab(row, tab, false, p, cx)
                }).collect();
                side.items_start()
                    .px_2()
                    .child(v_flex().flex_none().w_full().gap_1().children(tabs))
                    .child(self.side_playlists(p, cx))
                    .into_any_element()
            }
            TabPlace::Top | TabPlace::Title | TabPlace::Dock => div().w(px(MARGIN)).h_full().flex_none().into_any_element(),
        }
    }

    /// A sign with its name under it.
    fn rail_tab(&self, tab: Tab, open: Option<Tab>, p: Palette, cx: &mut Context<Self>) -> AnyElement {
        let sign = rail_sign(tab.label(), Icon::new(tab.icon()), tab.label(), Some(tab) == open, p);
        self.tab(sign, tab, false, p, cx).into_any_element()
    }

    /// A sign with its name beside it.
    fn named_tab(&self, tab: Tab, lit: bool, p: Palette) -> Stateful<Div> {
        h_flex()
            .id(tab.label())
            .flex_none()
            .items_center()
            .rounded_full()
            .map(|drawn| lit_or_plain(drawn, lit, p))
            .text_sm()
            .font_weight(if lit { FontWeight::SEMIBOLD } else { FontWeight::MEDIUM })
            .text_color(on_tab(lit, p))
            .child(Icon::new(tab.icon()).with_size(px(20.)))
            .child(tab.label())
    }

    /// The user's playlists under the wide list of tabs.
    fn side_playlists(&self, p: Palette, cx: &mut Context<Self>) -> Div {
        let lists: Vec<AnyElement> = self
            .all_playlists()
            .into_iter()
            .enumerate()
            .map(|(n, list)| {
                let open = self.view == list.view && self.search.read(cx).value().trim().is_empty();
                let view = list.view.clone();
                let cover_of = list.tracks.iter().find_map(|&track| self.library.cover_of(track));
                let row = h_flex()
                    .id(("side-playlist", n))
                    .w_full()
                    .flex_none()
                    .h(px(48.))
                    .px_2()
                    .gap_3()
                    .items_center()
                    .rounded(px(12.))
                    .cursor_pointer()
                    .map(|row| lit_or_plain(row, open, p))
                    .on_click(cx.listener(move |this, _, window, cx| this.go(view.clone(), window, cx)))
                    .child(cover(cover_of, &list.name, px(36.), px(8.)))
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .child(div().text_sm().font_weight(FontWeight::MEDIUM).truncate().child(list.name.clone()))
                            .child(div().text_xs().text_color(p.on_surface_variant).truncate().child(list.said.clone())),
                    );
                match &list.own {
                    Some(id) => self.playlist_menu(row, id, cx),
                    None => row.into_any_element(),
                }
            })
            .collect();
        let new = icon_button("side-new-playlist", IconName::Plus, "New playlist").on_click(cx.listener(|this, _, window, cx| {
            this.go(View::Playlists, window, cx);
            this.ask(Asking::NewName, window, cx);
        }));
        v_flex()
            .flex_1()
            .min_h_0()
            .w_full()
            .mt_3()
            .child(div().flex_none().mx_2().h(px(1.)).bg(p.outline_variant))
            .child(
                h_flex()
                    .flex_none()
                    .pl_2()
                    .py_1()
                    .justify_between()
                    .items_center()
                    .text_sm()
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(p.on_surface_variant)
                    .child("Your playlists")
                    .child(new),
            )
            .child(
                v_flex().id("side-playlists").flex_1().min_h_0().w_full().pb_3().overflow_y_scroll().children(lists),
            )
    }

    // ---- In the bar along the top

    /// The tabs in the title bar. `named`: each has its name.
    pub(super) fn top_tabs(&self, named: bool, p: Palette, cx: &mut Context<Self>) -> Div {
        self.tabs_across(named, px(36.), p, cx).ml_4()
    }

    fn tabs_across(&self, named: bool, high: Pixels, p: Palette, cx: &mut Context<Self>) -> Div {
        let open = self.open_tab(cx);
        let tabs: Vec<_> = self
            .shown_tabs()
            .into_iter()
            .map(|tab| {
                let lit = Some(tab) == open;
                let drawn = if named || lit {
                    self.named_tab(tab, lit, p).h(high).px(px(14.)).gap_2()
                } else {
                    div()
                        .id(tab.label())
                        .flex_none()
                        .size(high)
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded_full()
                        .hover(|s| s.bg(p.hover()))
                        .tooltip(says(tab.label()))
                        .child(Icon::new(tab.icon()).with_size(px(20.)).text_color(p.on_surface_variant))
                };
                self.tab(drawn, tab, true, p, cx).occlude()
            })
            .collect();
        h_flex().flex_none().gap_1().items_center().children(tabs)
    }

    /// The names the top bar's room is counted with.
    pub(super) fn tab_names(&self) -> Vec<&'static str> {
        self.shown_tabs().into_iter().map(Tab::label).collect()
    }

    // ---- As the title of the page

    /// The tabs as large words over the page, the open one the largest.
    pub(super) fn title_tabs(&self, p: Palette, cx: &mut Context<Self>) -> Div {
        let open = self.open_tab(cx);
        let tabs: Vec<_> = self
            .shown_tabs()
            .into_iter()
            .map(|tab| {
                let lit = Some(tab) == open;
                let word = div()
                    .id(tab.label())
                    .flex_none()
                    .px_1()
                    .font_family(DISPLAY_FONT)
                    .line_height(px(40.))
                    .text_size(px(if lit { 32. } else { 21. }))
                    .text_color(if lit { p.on_surface } else { p.on_surface_variant.opacity(0.75) })
                    .when(!lit, |word| word.hover(|s| s.text_color(p.on_surface)))
                    .child(tab.label());
                self.tab(word, tab, true, p, cx)
            })
            .collect();
        h_flex().flex_none().h(px(TITLES)).w_full().px(px(28.)).pt_4().gap_4().items_end().overflow_hidden().children(tabs)
    }

    // ---- Over the foot of the page

    /// The tabs in a bar that floats over the foot of the page.
    pub(super) fn dock(&self, p: Palette, cx: &mut Context<Self>) -> Div {
        let bar = self
            .tabs_across(false, px(44.), p, cx)
            .occlude()
            .p_1p5()
            .rounded_full()
            .bg(p.surface_container_high)
            .border_1()
            .border_color(p.outline_variant)
            .shadow_lg();
        div().absolute().left_0().right_0().bottom(px(16.)).flex().justify_center().child(bar)
    }
}

/// A sign on a pill, and its name under it.
fn rail_sign(id: &'static str, icon: impl Into<Icon>, name: &'static str, lit: bool, p: Palette) -> Stateful<Div> {
    v_flex()
        .id(id)
        .flex_none()
        .items_center()
        .gap_1()
        .child(
            div()
                .w(px(56.))
                .h(px(32.))
                .flex()
                .items_center()
                .justify_center()
                .rounded_full()
                .map(|pill| if lit { pill.bg(p.secondary_container) } else { pill.hover(|s| s.bg(p.hover())) })
                .child(icon.into().with_size(px(22.)).text_color(on_tab(lit, p))),
        )
        .child(
            div()
                .text_xs()
                .font_weight(if lit { FontWeight::SEMIBOLD } else { FontWeight::MEDIUM })
                .text_color(if lit { p.on_surface } else { p.on_surface_variant })
                .child(name),
        )
}

fn lit_or_plain(drawn: Stateful<Div>, lit: bool, p: Palette) -> Stateful<Div> {
    if lit { drawn.bg(p.secondary_container) } else { drawn.hover(|s| s.bg(p.hover())) }
}

fn on_tab(lit: bool, p: Palette) -> Hsla {
    if lit { p.on_secondary_container } else { p.on_surface_variant }
}

/// A tooltip that says `text`.
fn says(text: &'static str) -> impl Fn(&mut Window, &mut App) -> AnyView {
    move |window, cx| gpui_kit::component::tooltip::Tooltip::new(text).build(window, cx)
}

#[cfg(test)]
mod tests {
    use symphh_engine::home::{Saved, TabPlace};

    use super::{MARGIN, Settings, Tab, along_top, apart, beside, in_order};

    const NAMES: [&str; 6] = ["Home", "Tracks", "Albums", "Artists", "Playlists", "Sources"];

    #[test]
    fn all_tabs_are_there_until_somebody_says_otherwise() {
        let tabs = in_order(&Settings::default());
        assert!(tabs.iter().zip(Tab::ALL).all(|((tab, on), usual)| *tab == usual && *on));
        assert_eq!(tabs.len(), Tab::ALL.len());
    }

    #[test]
    fn home_cannot_be_switched_off() {
        let item = |key: &str, on: bool| Saved { section: key.into(), on };
        let tabs = vec![item("sources", true), item("home", false), item("albums", false)];
        let tabs = in_order(&Settings { tabs, ..Default::default() });
        assert!(tabs[0] == (Tab::Sources, true) && tabs[1] == (Tab::Home, true) && tabs[2] == (Tab::Albums, false));
        assert_eq!(tabs.len(), Tab::ALL.len(), "the others follow");
    }

    #[test]
    fn the_rail_takes_what_it_always_took() {
        assert_eq!(beside(TabPlace::default()), 88.);
        for place in [TabPlace::Top, TabPlace::Title, TabPlace::Dock] {
            assert_eq!(beside(place), MARGIN, "the page goes to the edge");
        }
    }

    #[test]
    fn tabs_stand_closer_in_a_low_window() {
        // As today in a window of the usual size.
        assert_eq!(apart(650., 6, 52.), 16.);
        // The lowest window there is: 600 less the title bar and the player bar.
        for many in [6, 7] {
            let gap = apart(452., many, 52.);
            assert!(gap >= 2. && 24. + many as f32 * (52. + gap) <= 452.5, "{many}: {gap}");
        }
    }

    #[test]
    fn names_are_left_out_of_the_top_bar_before_anything_is_pushed_out() {
        assert!(along_top(1600., &NAMES, 330.).0);
        let (named, search) = along_top(960., &NAMES, 330.);
        assert!(!named);
        let signs = 5. * 40. + super::named_width("Playlists") + 24.;
        assert!(330. + signs + search <= 960., "{search}");
        // No wider than it is elsewhere.
        assert_eq!(along_top(2560., &NAMES, 330.).1, 440.);
        assert!(along_top(960., &["Home"], 330.).0, "few tabs have room for their names");
    }
}
