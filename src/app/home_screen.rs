//! Settings, Appearance, Home screen: where the tabs are and which there are,
//! how Home is laid out, how wide it gets and what is on it, with a small
//! window that shows what comes of it.

use symphh_engine::home::{self, Layout, Section, Shape, TabPlace, placed};

use super::tabs::{beside, in_order};
use super::*;

/// The layouts of Home, as they are called.
pub(super) const LAYOUTS: [(Layout, &str); 5] = [
    (Layout::Banner, "Banner"),
    (Layout::Big, "Big picture"),
    (Layout::Columns, "Two columns"),
    (Layout::Tiles, "Tiles"),
    (Layout::Compact, "Compact"),
];

const PLACES: [(TabPlace, &str); 7] = [
    (TabPlace::Rail, "Rail"),
    (TabPlace::Groups, "Groups"),
    (TabPlace::Slim, "Slim"),
    (TabPlace::Wide, "Wide list"),
    (TabPlace::Top, "Top"),
    (TabPlace::Title, "Title"),
    (TabPlace::Dock, "Dock"),
];

/// How wide the small window is.
const PREVIEW: f32 = 440.;

/// What a part of a drawing is filled with.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Tint {
    /// The window behind everything.
    Around,
    Page,
    Accent,
    Chosen,
    Strong,
    Dim,
    /// The so manieth cover there is.
    Cover(usize),
    /// Words, so large. Drawn as a line where they would be too small.
    Text(&'static str),
    Sign(Lucide, bool),
}

/// A part of a drawing: where it is, how large, how round, and what it is.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Block {
    x: f32,
    y: f32,
    wide: f32,
    high: f32,
    round: f32,
    fill: Tint,
}

fn block(x: f32, y: f32, wide: f32, high: f32, round: f32, fill: Tint) -> Block {
    Block { x, y, wide, high, round, fill }
}

/// `blocks` drawn `scale` times as large as they say.
fn drawing(blocks: &[Block], scale: f32, covers: &[PathBuf], p: Palette) -> Vec<AnyElement> {
    let drawn = |b: &Block| {
        let at = || div().absolute().left(px(b.x * scale)).top(px(b.y * scale));
        let (wide, high, round) = (px(b.wide * scale), px(b.high * scale), px(b.round * scale));
        let of = |colour: Hsla| at().w(wide).h(high).rounded(round).bg(colour);
        match b.fill {
            Tint::Around => of(p.surface_container).into_any_element(),
            Tint::Page => of(p.surface).into_any_element(),
            Tint::Accent => of(p.primary).into_any_element(),
            Tint::Chosen => of(p.secondary_container).into_any_element(),
            Tint::Strong => of(p.on_surface_variant).into_any_element(),
            Tint::Dim => of(p.surface_container_high).into_any_element(),
            Tint::Cover(n) => {
                let at = at().w(wide).h(high).rounded(round).overflow_hidden();
                match covers.get(n % covers.len().max(1)) {
                    Some(path) => at.child(img(path.clone()).size_full().rounded(round).object_fit(ObjectFit::Cover)).into_any_element(),
                    None => at.bg(hsla(n as f32 * 0.37 % 1., 0.4, 0.45, 1.)).into_any_element(),
                }
            }
            Tint::Text(text) if b.high * scale >= 6.5 => at()
                .max_w(wide)
                .truncate()
                .font_family(DISPLAY_FONT)
                .text_size(high)
                .line_height(px(b.high * scale * 1.2))
                .text_color(p.on_surface)
                .child(text)
                .into_any_element(),
            Tint::Text(text) => {
                let long = (text.len() as f32 * b.high * 0.5).min(b.wide) * scale;
                at().w(px(long)).h(px((b.high * scale * 0.5).max(1.5))).rounded_full().bg(p.on_surface_variant).into_any_element()
            }
            Tint::Sign(icon, lit) => {
                let colour = if lit { p.on_secondary_container } else { p.on_surface_variant };
                at().child(Icon::new(icon).with_size(high).text_color(colour)).into_any_element()
            }
        }
    };
    blocks.iter().map(drawn).collect()
}

/// A place of the tabs as a small drawing, 92 by 58.
fn place_sign(place: TabPlace) -> Vec<Block> {
    let (left, top) = match place {
        TabPlace::Rail | TabPlace::Groups => (16., 4.),
        TabPlace::Slim => (11., 4.),
        TabPlace::Wide => (28., 4.),
        TabPlace::Top => (4., 12.),
        TabPlace::Title | TabPlace::Dock => (4., 4.),
    };
    let wide = 88. - left;
    let mut all = vec![block(0., 0., 92., 58., 8., Tint::Around), block(left, top, wide, 54. - top, 5., Tint::Page)];
    let tab = |n: usize| if n == 0 { Tint::Accent } else { Tint::Strong };
    match place {
        TabPlace::Rail => all.extend((0..6).map(|n| block(5., 8. + n as f32 * 7., 7., 4., 2., tab(n)))),
        TabPlace::Groups => {
            let at = [8., 18., 25., 32., 42., 49.];
            all.extend(at.iter().enumerate().map(|(n, y)| block(5., *y, 7., 4., 2., tab(n))));
        }
        TabPlace::Slim => all.extend((0..6).map(|n| block(4., 8. + n as f32 * 7., 4., 4., 1.5, tab(n)))),
        TabPlace::Wide => all.extend((0..6).map(|n| block(4., 7. + n as f32 * 7.5, 20., 5., 2.5, tab(n)))),
        TabPlace::Top => all.extend((0..5).map(|n| block(20. + n as f32 * 11., 4., 9., 4., 2., tab(n)))),
        TabPlace::Title => all.extend((0..4).map(|n| {
            let (x, wide, high) = if n == 0 { (10., 18., 7.) } else { (21. + n as f32 * 13., 10., 4.) };
            block(x, 17. - high, wide, high, 2., tab(n))
        })),
        TabPlace::Dock => {}
    }
    let (x, room) = (left + 6., wide - 12.);
    let mut y = top + if place == TabPlace::Title { 17. } else { 5. };
    all.push(block(x, y, room, 13., 3., Tint::Dim));
    y += 17.;
    let many = (room / 13.).floor();
    all.extend((0..many as usize).map(|n| block(x + n as f32 * 13., y, 10., 10., 2., Tint::Dim)));
    y += 14.;
    if y + 6. < 54. {
        all.push(block(x, y, room, (50. - y).min(10.), 2., Tint::Dim));
    }
    if place == TabPlace::Dock {
        all.push(block(23., 42., 46., 9., 4.5, Tint::Around));
        all.extend((0..5).map(|n| block(27. + n as f32 * 8., 44.5, 6., 4., 2., tab(n))));
    }
    all
}

/// A layout of Home as a small drawing, 92 by 58.
fn layout_sign(layout: Layout) -> Vec<Block> {
    use Tint::{Accent, Dim, Strong};
    let mut all = vec![block(0., 0., 92., 58., 8., Tint::Page)];
    let mut row = |from: f32, y: f32, many: usize, wide: f32, high: f32, fill: Tint| {
        all.extend((0..many).map(|n| block(from + n as f32 * (wide + 3.), y, wide, high, 2., fill)));
    };
    match layout {
        Layout::Banner => {
            row(7., 7., 1, 78., 17., Accent);
            row(7., 28., 4, 17.25, 10., Strong);
            row(7., 42., 4, 17.25, 10., Dim);
        }
        Layout::Big => {
            row(0., 0., 1, 92., 36., Accent);
            row(7., 28., 4, 17.25, 14., Strong);
            row(7., 46., 4, 17.25, 8., Dim);
        }
        Layout::Columns => {
            row(7., 7., 1, 52., 17., Accent);
            row(7., 28., 3, 15.33, 10., Strong);
            row(7., 42., 3, 15.33, 10., Dim);
            row(63., 7., 1, 22., 45., Dim);
            for n in 0..5 {
                row(66., 12. + n as f32 * 8., 1, 16., 3., Strong);
            }
        }
        Layout::Tiles => {
            row(7., 7., 1, 33., 27., Accent);
            row(43., 7., 1, 22., 12., Strong);
            row(43., 22., 1, 22., 12., Strong);
            row(68., 7., 1, 17., 27., Dim);
            row(7., 37., 1, 78., 15., Dim);
        }
        Layout::Compact => {
            row(7., 7., 1, 78., 7., Accent);
            for n in 0..3 {
                row(7., 18. + n as f32 * 12., 7, 8.57, 8.57, if n == 1 { Dim } else { Strong });
            }
        }
    }
    all
}

/// What the small window shows.
struct Shown<'a> {
    window: (f32, f32),
    place: TabPlace,
    tabs: &'a [Tab],
    layout: Layout,
    /// Those with something to show, in their order.
    sections: &'a [(Section, Shape)],
    width: Option<u32>,
}

/// The parts of the small window, in the pixels of the real one.
fn window_blocks(shown: &Shown) -> Vec<Block> {
    use Tint::*;
    let (wide, high) = shown.window;
    let left = beside(shown.place);
    let page = (left, 52., wide - left - 12., high - 52. - 96.);
    let mut all = vec![
        block(0., 0., wide, high, 0., Around),
        block(page.0, page.1, page.2, page.3, 28., Page),
        block(14., 13., 26., 26., 8., Accent),
    ];
    // The bar at the foot of the window.
    let foot = high - 96.;
    all.extend([
        block(20., foot + 20., 56., 56., 12., Cover(0)),
        block(90., foot + 32., 120., 12., 6., Strong),
        block(90., foot + 54., 80., 9., 5., Dim),
        block(wide / 2. - 36., foot + 16., 72., 38., 19., Accent),
        block(wide / 2. - 220., foot + 70., 440., 5., 3., Chosen),
        block(wide / 2. - 220., foot + 70., 160., 5., 3., Accent),
    ]);
    // What is on the page, which the page cuts off at its foot.
    let mut inside = Vec::new();
    let room = home::room_beside(wide, left, home::widest(shown.width));
    let x = page.0 + (page.2 - room) / 2.;
    let titles = if shown.place == TabPlace::Title { 64. } else { 0. };
    home_blocks(shown, (x, page.1 + titles), room, page, &mut inside);
    let bottom = page.1 + page.3;
    all.extend(inside.into_iter().filter(|b| b.y < bottom).map(|b| Block { high: b.high.min(bottom - b.y), ..b }));
    tab_blocks(shown, page, &mut all);
    all
}

fn tab_blocks(shown: &Shown, page: (f32, f32, f32, f32), all: &mut Vec<Block>) {
    use Tint::*;
    let signs = |all: &mut Vec<Block>, tab: Tab, x: f32, y: f32, pill: (f32, f32, f32)| {
        let lit = tab == Tab::Home;
        if lit {
            all.push(block(x, y, pill.0, pill.1, pill.2, Chosen));
        }
        all.push(block(x + pill.0 / 2. - 11., y + pill.1 / 2. - 11., 22., 22., 0., Sign(tab.icon(), lit)));
    };
    let mut across = |from: f32, y: f32, high: f32, named: bool| {
        let mut x = from;
        for &tab in shown.tabs {
            let lit = tab == Tab::Home;
            let long = if named || lit { 54. + tab.label().len() as f32 * 8. } else { high };
            if lit {
                all.push(block(x, y, long, high, high / 2., Chosen));
            }
            all.push(block(x + if long > high { 14. } else { high / 2. - 10. }, y + high / 2. - 10., 20., 20., 0., Sign(tab.icon(), lit)));
            if long > high {
                all.push(block(x + 42., y + high / 2. - 9., long, 15., 0., Text(tab.label())));
            }
            x += long + 4.;
        }
        x
    };
    let centre = page.0 + page.2 / 2.;
    match shown.place {
        TabPlace::Top => {
            let end = across(140., 8., 36., true);
            let wide = shown.window.0;
            all.push(block(end.max(wide - 400.), 8., (wide - 120. - end.max(wide - 400.)).max(0.), 36., 18., Dim));
            return;
        }
        TabPlace::Dock => {
            let long: f32 = shown.tabs.iter().map(|tab| if *tab == Tab::Home { 90. } else { 48. }).sum();
            let y = page.1 + page.3 - 72.;
            let mut bar = vec![block(centre - long / 2. - 6., y, long + 8., 56., 28., Dim)];
            std::mem::swap(all, &mut bar);
            // Under the tabs, over the page.
            let under = std::mem::take(all);
            *all = bar;
            all.extend(under);
            let mut x = centre - long / 2.;
            for &tab in shown.tabs {
                let pill = if tab == Tab::Home { 86. } else { 44. };
                signs(all, tab, x, y + 6., (pill, 44., 22.));
                x += pill + 4.;
            }
        }
        TabPlace::Title => {
            let mut x = page.0 + 32.;
            for &tab in shown.tabs {
                let size = if tab == Tab::Home { 32. } else { 21. };
                let long = tab.label().len() as f32 * size * 0.56;
                all.push(block(x, page.1 + 56. - size, long + 20., size, 0., Text(tab.label())));
                x += long + 24.;
            }
        }
        TabPlace::Wide => {
            for (n, &tab) in shown.tabs.iter().enumerate() {
                let (y, lit) = (64. + n as f32 * 48., tab == Tab::Home);
                if lit {
                    all.push(block(8., y, 200., 44., 22., Chosen));
                }
                all.push(block(24., y + 12., 20., 20., 0., Sign(tab.icon(), lit)));
                all.push(block(56., y + 13., 120., 15., 0., Text(tab.label())));
            }
            let from = 64. + shown.tabs.len() as f32 * 48. + 24.;
            for n in 0..3 {
                all.push(block(16., from + n as f32 * 48., 36., 36., 8., Cover(n + 3)));
                all.push(block(64., from + n as f32 * 48. + 12., 100., 10., 5., Dim));
            }
        }
        TabPlace::Slim => {
            for (n, &tab) in shown.tabs.iter().enumerate() {
                signs(all, tab, 8., 64. + n as f32 * 56., (48., 48., 16.));
            }
        }
        TabPlace::Rail => {
            for (n, &tab) in shown.tabs.iter().enumerate() {
                signs(all, tab, 16., 64. + n as f32 * 68., (56., 32., 16.));
            }
        }
        TabPlace::Groups => {
            let (foot, tabs): (Vec<Tab>, Vec<Tab>) = shown.tabs.iter().partition(|tab| **tab == Tab::Sources);
            for (n, tab) in tabs.into_iter().enumerate() {
                signs(all, tab, 16., 64. + n as f32 * 68. + if n > 0 { 18. } else { 0. }, (56., 32., 16.));
            }
            if shown.tabs.len() > 1 {
                all.push(block(28., 124., 32., 2., 0., Dim));
            }
            let bottom = page.1 + page.3 - 60.;
            for tab in foot {
                signs(all, tab, 16., bottom - 68., (56., 32., 16.));
            }
            all.push(block(33., bottom + 5., 22., 22., 0., Sign(Lucide::Settings, false)));
        }
    }
    all.push(block(shown.window.0 / 2. - 220., 8., 440., 36., 18., Dim));
}

/// Home in the small window, from `at` on.
fn home_blocks(shown: &Shown, at: (f32, f32), room: f32, page: (f32, f32, f32, f32), all: &mut Vec<Block>) {
    use Tint::*;
    let (x, mut y) = (at.0, at.1 + 32.);
    let banner = shown.sections.iter().any(|(section, _)| *section == Section::Featured);
    let rest: Vec<(Section, Shape)> = shown.sections.iter().copied().filter(|(section, _)| section.moves()).collect();
    let beside = room >= 880.;
    let head = |all: &mut Vec<Block>, y: &mut f32| {
        if shown.place != TabPlace::Title {
            all.push(block(x, *y, 300., 32., 0., Text("Home")));
            *y += 44.;
        }
        all.push(block(x, *y, 210., 10., 5., Dim));
        *y += 40.;
    };
    let wide_banner = |all: &mut Vec<Block>, y: f32, wide: f32, high: f32| {
        all.push(block(x, y, wide, high, 24., Chosen));
        let cover = high - 64.;
        all.push(block(x + 32., y + 32., cover, cover, 20., Cover(0)));
        let words = x + 60. + cover;
        all.push(block(words, y + high * 0.32, wide * 0.34, 30., 8., Strong));
        all.push(block(words, y + high * 0.62, 96., 38., 19., Accent));
    };
    match shown.layout {
        Layout::Banner => {
            head(all, &mut y);
            if banner {
                wide_banner(all, y, room, 252.);
                y += 284.;
            }
            below(&rest, x, y, room, 184., 32., all);
        }
        Layout::Big if banner => {
            let high = (page.3 * 0.64).clamp(300., 470.);
            let top = at.1;
            all.push(block(page.0, top, page.2, high, 28., Chosen));
            let cover = (high - 130.).clamp(170., 320.);
            all.push(block(x + room - cover, top + (high - 76. - cover) / 2., cover, cover, 20., Cover(0)));
            all.push(block(x, top + high * 0.3, room * 0.36, 46., 12., Strong));
            all.push(block(x, top + high * 0.52, 110., 40., 20., Accent));
            below(&rest, x, top + high - 76., room, 184., 32., all);
        }
        Layout::Big => {
            head(all, &mut y);
            below(&rest, x, y, room, 184., 32., all);
        }
        Layout::Compact => {
            if banner {
                all.push(block(x, y, room, 120., 24., Chosen));
                all.push(block(x + 16., y + 16., 88., 88., 14., Cover(0)));
                all.push(block(x + 124., y + 40., room * 0.3, 24., 8., Strong));
                all.push(block(x + room - 76., y + 34., 52., 52., 26., Accent));
                y += 142.;
            }
            below(&rest, x, y, room, 120., 22., all);
        }
        Layout::Columns => {
            head(all, &mut y);
            let (main, lists) = home::in_columns(shown.sections, beside);
            let side = if lists.is_empty() { 0. } else { (room * 0.27).clamp(300., 420.) };
            let gap = if side > 0. { 24. } else { 0. };
            if side > 0. {
                let high = lists.len().min(3) as f32 * 300.;
                all.push(block(x + room - side, y, side, high, 24., Dim));
                let lists: Vec<(Section, Shape)> = lists.into_iter().map(|section| (section, Shape::List)).collect();
                below(&lists, x + room - side + 18., y + 18., side - 36., 184., 24., all);
            }
            let main: Vec<(Section, Shape)> = rest.iter().copied().filter(|(section, _)| main.contains(section)).collect();
            if banner {
                wide_banner(all, y, room - side - gap, 252.);
                y += 284.;
            }
            below(&main, x, y, room - side - gap, 184., 32., all);
        }
        Layout::Tiles => {
            head(all, &mut y);
            let tiled = home::tiled(shown.sections, beside);
            let shape = |section: Section| rest.iter().find(|(one, _)| *one == section).map_or(Shape::Row, |(_, shape)| *shape);
            let tile = |all: &mut Vec<Block>, section: Section, at: (f32, f32), wide: f32, high: f32| {
                all.push(block(at.0, at.1, wide, high, 24., Dim));
                let mut inside = Vec::new();
                let card = (high - 104.).clamp(72., 184.);
                below(&[(section, shape(section))], at.0 + 18., at.1 + 18., wide - 36., card, 0., &mut inside);
                // What does not fit on it is not seen.
                let (right, bottom) = (at.0 + wide - 18., at.1 + high - 10.);
                all.extend(inside.into_iter().filter(|b| b.x < right && b.y < bottom).map(|b| Block { wide: b.wide.min(right - b.x), high: b.high.min(bottom - b.y), ..b }));
            };
            if beside {
                let there = [banner, !tiled.middle.is_empty(), tiled.side.is_some()];
                let wide = super::home_page::tile_widths(room, 14., there);
                let mut from = x;
                if banner {
                    all.push(block(from, y, wide[0], 416., 24., Chosen));
                    all.push(block(from + 24., y + 24., 190., 190., 20., Cover(0)));
                    all.push(block(from + 24., y + 326., wide[0] * 0.5, 28., 8., Strong));
                    all.push(block(from + wide[0] - 76., y + 340., 52., 52., 26., Accent));
                    from += wide[0] + 14.;
                }
                let many = tiled.middle.len() as f32;
                let high = (416. - 14. * (many - 1.)) / many.max(1.);
                for (n, section) in tiled.middle.iter().enumerate() {
                    tile(all, *section, (from, y + n as f32 * (high + 14.)), wide[1], high);
                }
                if many > 0. {
                    from += wide[1] + 14.;
                }
                if let Some(section) = tiled.side {
                    tile(all, section, (from, y), wide[2], 416.);
                }
                if there.contains(&true) {
                    y += 430.;
                }
            } else if banner {
                wide_banner(all, y, room, 252.);
                y += 266.;
            }
            for line in &tiled.lines {
                let wide = (room - 14. * (line.len() as f32 - 1.)) / line.len() as f32;
                for (n, section) in line.iter().enumerate() {
                    tile(all, *section, (x + n as f32 * (wide + 14.), y), wide, 290.);
                }
                y += 304.;
            }
        }
    }
}

/// `sections` one below the other.
fn below(sections: &[(Section, Shape)], x: f32, mut y: f32, room: f32, card: f32, gap: f32, all: &mut Vec<Block>) {
    use Tint::*;
    for (n, (section, shape)) in sections.iter().enumerate() {
        all.push(block(x, y, room, 18., 0., Text(section.name())));
        y += 36.;
        let round = if *section == Section::Artists { (card - 16.) / 2. } else { 16. };
        let cards = |all: &mut Vec<Block>, y: f32, many: usize, from: usize, wide: f32| {
            for at in 0..many {
                let left = x + at as f32 * (wide + 8.);
                // The last one is cut off where the page ends.
                let seen = (wide - 16.).min(x + room - left);
                all.push(block(left, y, seen, wide - 16., round.min((wide - 16.) / 2.), Cover(from + at + n)));
                all.push(block(left, y + wide - 4., seen * 0.7, 10., 5., Strong));
            }
        };
        match shape {
            Shape::Row => {
                cards(all, y, (room / (card + 8.)).ceil() as usize, 0, card);
                y += card + 28.;
            }
            Shape::Grid if *section == Section::JumpBackIn => {
                let (many, wide) = home::tiles_in_a_row(room);
                for at in 0..many * 2 {
                    let (left, top) = (x + (at % many) as f32 * (wide + 12.), y + (at / many) as f32 * 68.);
                    all.push(block(left, top, wide, 56., 12., Dim));
                    all.push(block(left, top, 56., 56., 12., Cover(at + n + 1)));
                    all.push(block(left + 68., top + 22., wide * 0.35, 11., 5., Strong));
                }
                y += 124.;
            }
            Shape::Grid if !section.is_songs() => {
                let (many, wide) = home::columns_in(room, card, 8.);
                for row in 0..2 {
                    cards(all, y, many, row * many, wide);
                    y += wide + 36.;
                }
            }
            Shape::Grid | Shape::List => {
                let columns = if *shape == Shape::Grid { home::columns_in(room, 400., 16.).0.min(3) } else { 1 };
                let wide = (room - 16. * (columns - 1) as f32) / columns as f32;
                for at in 0..4 * columns {
                    let (left, top) = (x + (at % columns) as f32 * (wide + 16.), y + (at / columns) as f32 * 56.);
                    all.push(block(left, top + 8., 40., 40., 8., Cover(at + n + 2)));
                    all.push(block(left + 56., top + 16., wide * 0.3, 10., 5., Strong));
                    all.push(block(left + 56., top + 32., wide * 0.2, 8., 4., Chosen));
                }
                y += 224.;
            }
        }
        y += gap;
    }
}

impl Shell {
    /// Put all of the Home screen section back to how it comes.
    pub(super) fn reset_home_screen(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let usual = Settings::default();
        let settings = &mut self.settings;
        (settings.tab_place, settings.tabs) = (usual.tab_place, usual.tabs);
        (settings.home_layout, settings.home_width) = (usual.home_layout, usual.home_width);
        (settings.home, settings.home_shapes) = (usual.home, usual.home_shapes);
        let at = width_place(self.settings.home_width);
        self.home_width_slider.update(cx, |slider, cx| slider.set_value(at, window, cx));
        self.save_settings();
        cx.notify();
    }

    /// How wide Home may get: in words, and a slider.
    pub(super) fn home_width_control(&self, p: Palette) -> Div {
        let says = match self.settings.home_width {
            Some(wide) => format!("{wide} px"),
            None => "Window width".to_string(),
        };
        h_flex()
            .flex_none()
            .gap_3()
            .items_center()
            .child(div().w(px(100.)).text_sm().text_right().text_color(p.on_surface).child(says))
            .child(div().w(px(220.)).child(Slider::new(&self.home_width_slider).accessibility_label("Maximum width of Home")))
    }

    pub(super) fn home_screen_settings(&self, p: Palette, cx: &mut Context<Self>) -> SettingsCard {
        const LOOK: &str = "A small picture of your window. It changes as you choose.";
        const EDIT: &str = "Advanced edit opens Home itself, where you drag the sections and the tabs to where you want them.";
        const SECTIONS: &str = "A section with nothing to show yet is left out of the page until it has something.";
        let preview = h_flex()
            .gap_6()
            .items_center()
            .child(self.home_preview(p))
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .gap_3()
                    .items_start()
                    .child(heading("How it will look"))
                    .child(div().text_sm().text_color(p.on_surface_variant).child(LOOK))
                    .child(div().text_sm().text_color(p.on_surface_variant).child(EDIT))
                    .child(
                        Button::new("home-edit")
                            .primary()
                            .rounded(ButtonRounded::Size(px(20.)))
                            .icon(Icon::new(Lucide::Pencil))
                            .label("Advanced edit")
                            .on_click(cx.listener(|this, _, window, cx| this.start_arranging(window, cx))),
                    )
                    .child(
                        Button::new("home-reset")
                            .outline()
                            .rounded(ButtonRounded::Size(px(20.)))
                            .label("Reset")
                            .tooltip("Put all of this section back to how it comes")
                            .on_click(cx.listener(|this, _, window, cx| this.reset_home_screen(window, cx))),
                    ),
            );
        let places: Vec<AnyElement> = PLACES
            .iter()
            .enumerate()
            .map(|(n, &(place, name))| {
                let lit = self.settings.tab_place == place;
                self.pick(("tab-place", n), name, &place_sign(place), lit, p)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.settings.tab_place = place;
                        this.save_settings();
                        cx.notify();
                    }))
                    .into_any_element()
            })
            .collect();
        let layouts: Vec<AnyElement> = LAYOUTS
            .iter()
            .enumerate()
            .map(|(n, &(layout, name))| {
                let lit = self.settings.home_layout == layout;
                self.pick(("home-layout", n), name, &layout_sign(layout), lit, p)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.settings.home_layout = layout;
                        this.save_settings();
                        cx.notify();
                    }))
                    .into_any_element()
            })
            .collect();
        let picks = |picks: Vec<AnyElement>| h_flex().flex_wrap().gap(px(10.)).children(picks);
        let names = |all: &[&str]| all.join(" ");
        let tabs = in_order(&self.settings);
        let bars: Vec<Setting> = tabs.iter().enumerate().map(|(n, (tab, on))| self.tab_bar(*tab, *on, n, tabs.len(), p, cx)).collect();
        let sections: Vec<Setting> =
            home::arranged(&self.settings.home).into_iter().map(|(section, on)| self.section_bar(section, on, p, cx)).collect();
        SettingsCard::new("Appearance", "Home screen")
            .child(Setting::new(&["How it will look", LOOK, EDIT, "Advanced edit visual edit arrange drag Reset"], preview))
            .child(Setting::new(
                &["Where the tabs are", &names(&PLACES.map(|(_, name)| name)), "navigation bar sidebar"],
                v_flex().gap_3().child(heading("Where the tabs are")).child(picks(places)),
            ))
            .child(Setting::new(&["Which tabs, in this order"], v_flex().child(heading("Which tabs, in this order"))))
            .children(bars)
            .child(Setting::new(
                &["How Home is laid out", &names(&LAYOUTS.map(|(_, name)| name)), "layout"],
                v_flex().gap_3().child(heading("How Home is laid out")).child(picks(layouts)),
            ))
            .child(setting_row(
                "Maximum width",
                "How wide Home may get in a large window. The far right is as wide as the window.",
                self.home_width_control(p),
                p,
            ))
            .child(Setting::new(
                &["What is on Home, in this order", SECTIONS],
                v_flex()
                    .gap_1()
                    .child(heading("What is on Home, in this order"))
                    .child(div().text_sm().text_color(p.on_surface_variant).child(SECTIONS)),
            ))
            .children(sections)
    }

    /// A small drawing to click, with its name under it.
    fn pick(&self, id: impl Into<ElementId>, name: &'static str, blocks: &[Block], lit: bool, p: Palette) -> Stateful<Div> {
        v_flex()
            .id(id)
            .role(Role::RadioButton)
            .aria_label(name)
            .p(px(8.))
            .gap(px(6.))
            .items_center()
            .rounded(px(14.))
            .border_2()
            .border_color(if lit { p.primary } else { p.outline_variant })
            .cursor_pointer()
            .map(|pick| if lit { pick.bg(p.secondary_container) } else { pick.hover(|s| s.bg(p.hover())) })
            .child(div().relative().w(px(92.)).h(px(58.)).rounded(px(8.)).overflow_hidden().children(drawing(blocks, 1., &[], p)))
            .child(
                div()
                    .text_xs()
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(if lit { p.on_secondary_container } else { p.on_surface })
                    .child(name),
            )
    }

    /// The window as it is with what is chosen, small.
    fn home_preview(&self, p: Palette) -> Div {
        let (wide, high) = self.window;
        // As it would be with the music there is. With none all of it is shown.
        let sections = self.home_sections();
        let some = self.with_something(&sections);
        let sections = if some.is_empty() { sections } else { some };
        let tabs: Vec<Tab> = in_order(&self.settings).into_iter().filter(|(_, on)| *on).map(|(tab, _)| tab).collect();
        let blocks = window_blocks(&Shown {
            window: (wide, high),
            place: self.settings.tab_place,
            tabs: &tabs,
            layout: self.settings.home_layout,
            sections: &sections,
            width: self.settings.home_width,
        });
        let first = self.featured().into_iter().chain(self.library.recent_albums.iter().copied());
        let mut covers: Vec<PathBuf> = Vec::new();
        for path in first.filter_map(|album| self.library.albums.get(album)?.cover.clone()) {
            if covers.len() < 14 && !covers.contains(&path) {
                covers.push(path);
            }
        }
        let scale = PREVIEW / wide;
        div()
            .relative()
            .flex_none()
            .w(px(PREVIEW))
            .h(px(high * scale))
            .rounded(px(14.))
            .overflow_hidden()
            .border_1()
            .border_color(p.outline_variant)
            .children(drawing(&blocks, scale, &covers, p))
    }

    /// One tab in the list they are arranged in: its sign and name, arrows to
    /// move it, and a switch. Home stays, so it has none.
    fn tab_bar(&self, tab: Tab, on: bool, at: usize, many: usize, p: Palette, cx: &mut Context<Self>) -> Setting {
        let order: Vec<Tab> = in_order(&self.settings).into_iter().map(|(tab, _)| tab).collect();
        // There it has a place of its own.
        let fixed = tab == Tab::Sources && self.settings.tab_place == TabPlace::Groups;
        let arrow = |id: &'static str, icon: IconName, tip: &'static str, onto: Option<Tab>| {
            Button::new((id, tab as usize))
                .ghost()
                .size(px(32.))
                .rounded(ButtonRounded::Size(px(16.)))
                .icon(Icon::new(icon))
                .tooltip(tip)
                .disabled(onto.is_none())
                .on_click(cx.listener(move |this, _, _, cx| {
                    if let Some(onto) = onto {
                        this.arrange_tabs(|tabs| placed(tabs, tab, onto), cx);
                    }
                }))
        };
        let up = at.checked_sub(1).map(|n| order[n]);
        let down = (at + 1 < many).then(|| order[at + 1]);
        let says = |text: &'static str| div().flex_none().text_xs().text_color(p.on_surface_variant).child(text);
        let bar = bar(on, p)
            .h(px(48.))
            .child(Icon::new(tab.icon()).with_size(px(20.)).text_color(p.on_surface_variant))
            .child(div().flex_1().min_w_0().font_weight(FontWeight::MEDIUM).when(!on, |name| name.text_color(p.on_surface_variant)).child(tab.label()))
            .children(fixed.then(|| says("At the foot")))
            .when(!fixed, |bar| {
                bar.child(arrow("tab-up", IconName::ChevronUp, "Move up", up)).child(arrow("tab-down", IconName::ChevronDown, "Move down", down))
            })
            .child(if tab == Tab::Home {
                says("Stays").w(px(44.)).text_center().into_any_element()
            } else {
                Switch::new(("tab-on", tab as usize))
                    .checked(on)
                    .accessibility_label(tab.label())
                    .on_click(cx.listener(move |this, on: &bool, _, cx| {
                        let on = *on;
                        this.arrange_tabs(|tabs| tabs.iter().map(|(one, was)| (*one, if *one == tab { on } else { *was })).collect(), cx)
                    }))
                    .into_any_element()
            });
        Setting::new(&[tab.label(), "tab"], bar).apart(px(8.))
    }

    /// One section in the list they are arranged in: its name and what it
    /// shows, as what, arrows to move it, and a switch.
    fn section_bar(&self, section: Section, on: bool, p: Palette, cx: &mut Context<Self>) -> Setting {
        let words = v_flex()
            .flex_1()
            .min_w_0()
            .child(
                div()
                    .font_family(DISPLAY_FONT)
                    .font_weight(FontWeight::MEDIUM)
                    .truncate()
                    .when(!on, |name| name.text_color(p.on_surface_variant))
                    .child(section.name()),
            )
            .child(div().text_xs().text_color(p.on_surface_variant).truncate().child(section.what()));
        let bar = bar(on, p)
            .h(px(60.))
            .child(words)
            // The banner stays at the top: it has a switch, and no more.
            .children((!section.moves()).then(|| div().flex_none().text_xs().text_color(p.on_surface_variant).child("Always first")))
            .children(section.moves().then(|| self.shape_buttons(section, on, p, cx)))
            .children(self.section_arrows(section, cx))
            .child(Switch::new(("home-on", section as usize)).checked(on).accessibility_label(section.name()).on_click(cx.listener(
                move |this, on: &bool, _, cx| {
                    let on = *on;
                    this.arrange_home(|sections| home::switched(sections, section, on), cx)
                },
            )));
        Setting::new(&[section.name(), section.what(), "Row Grid List"], bar).apart(px(8.))
    }
}

/// Where the slider stands for a width. Its last stop is as wide as the window.
pub(super) fn width_place(width: Option<u32>) -> f32 {
    let (_, most, step) = home::WIDTHS;
    width.unwrap_or(most + step) as f32
}

/// The width the slider stands for.
pub(super) fn width_at(place: f32) -> Option<u32> {
    let (least, most, step) = home::WIDTHS;
    let steps = ((place - least as f32) / step as f32).round().max(0.) as u32;
    Some(least + steps * step).filter(|wide| *wide <= most)
}

fn bar(on: bool, p: Palette) -> Div {
    h_flex()
        .pl_4()
        .pr_3()
        .gap_3()
        .items_center()
        .rounded(px(16.))
        .border_1()
        .border_color(if on { p.surface_container } else { p.outline_variant })
        .when(on, |bar| bar.bg(p.surface_container))
}

fn heading(text: &'static str) -> Div {
    div().font_family(DISPLAY_FONT).font_weight(FontWeight::MEDIUM).child(text)
}

#[cfg(test)]
mod tests {
    use symphh_engine::home::{Layout, Section, TabPlace, WIDTHS};

    use super::{Tint, LAYOUTS, PLACES, Shown, Tab, layout_sign, place_sign, width_at, width_place, window_blocks};

    #[test]
    fn the_slider_stops_at_every_width_and_at_none() {
        let (least, most, step) = WIDTHS;
        for wide in (least..=most).step_by(step as usize) {
            assert_eq!(width_at(width_place(Some(wide))), Some(wide));
        }
        assert_eq!(width_at(width_place(None)), None);
        assert_eq!(width_at(0.), Some(least));
    }

    #[test]
    fn the_small_drawings_stay_in_their_frames() {
        let all = PLACES.iter().map(|(place, _)| place_sign(*place)).chain(LAYOUTS.iter().map(|(layout, _)| layout_sign(*layout)));
        for blocks in all {
            for b in &blocks {
                assert!(b.x >= 0. && b.y >= 0. && b.x + b.wide <= 92.1 && b.y + b.high <= 58.1, "{b:?}");
            }
            assert!(blocks.iter().any(|b| b.fill == Tint::Accent), "one is chosen in each");
        }
    }

    #[test]
    fn the_small_window_shows_every_choice() {
        let usual: Vec<_> = Section::ALL.iter().map(|section| (*section, section.usual_shape())).collect();
        let mut seen: Vec<Vec<super::Block>> = Vec::new();
        for window in [(960., 600.), (1280., 800.), (2560., 1400.)] {
            for (place, _) in PLACES {
                for (layout, _) in LAYOUTS {
                    let shown = Shown { window, place, tabs: &Tab::ALL, layout, sections: &usual, width: Some(1320) };
                    let blocks = window_blocks(&shown);
                    for b in &blocks {
                        assert!(b.x >= -0.1 && b.wide >= 0. && b.high >= 0., "{place:?} {layout:?}: {b:?}");
                        assert!(b.y + b.high <= window.1 + 0.1, "{place:?} {layout:?}: {b:?}");
                    }
                    // In a small window two columns have no room, and are one.
                    if layout != Layout::Columns || window.0 > 960. {
                        assert!(!seen.contains(&blocks), "{place:?} {layout:?} looks like another");
                    }
                    seen.push(blocks);
                }
            }
        }
    }

    #[test]
    fn a_tab_that_is_off_is_not_in_the_small_window() {
        let signs = |tabs: &[Tab]| {
            let shown = Shown { window: (1280., 800.), place: TabPlace::Rail, tabs, layout: Layout::Banner, sections: &[], width: None };
            window_blocks(&shown).iter().filter(|b| matches!(b.fill, Tint::Sign(..))).count()
        };
        assert_eq!(signs(&Tab::ALL), 6);
        assert_eq!(signs(&Tab::ALL[..4]), 4);
    }
}
