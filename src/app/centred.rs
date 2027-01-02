//! The visualiser's lyrics in the middle, over the drawing, which then is the
//! background of the whole window. Only for the styles that are not drawn
//! around the cover: over a cover no lyrics could be read.

use super::*;

/// Where the lyrics can stand, `None` being the middle. That is the last one,
/// so that it can be left off.
const PLACES: [(Option<LyricPlace>, &str); 5] = [
    (Some(LyricPlace::Left), "Left"),
    (Some(LyricPlace::Right), "Right"),
    (Some(LyricPlace::Above), "Above"),
    (Some(LyricPlace::Below), "Below"),
    (None, "Centre"),
];

/// The places there are to choose from with `style`.
pub(super) fn places(style: Visualizer) -> &'static [(Option<LyricPlace>, &'static str)] {
    if is_ring(style) { &PLACES[..4] } else { &PLACES }
}

/// Where they stand with `style`. Around the cover it is the side that was
/// chosen last, whether they are in the middle otherwise or not.
pub(super) fn place(own: &Own, layout: VisualLayout, style: Visualizer) -> Option<LyricPlace> {
    (is_ring(style) || !own.visual_lyrics_centred).then_some(layout.lyrics)
}

/// Choose one of the `places` for `style`. The side is kept while they are in
/// the middle, and a side chosen for a style around the cover leaves them in
/// the middle with the others.
fn choose(place: Option<LyricPlace>, style: Visualizer, own: &mut Own, layout: &mut VisualLayout) {
    layout.lyrics = place.unwrap_or(layout.lyrics);
    if !is_ring(style) {
        own.visual_lyrics_centred = place.is_none();
    }
}

/// What share of its size a line `long` is set in, in a room `width` wide. One
/// that is only a little too long is set smaller, rather than leave a word
/// alone in a second row.
pub(super) fn shrinks(long: f32, width: f32) -> f32 {
    let share = width * 0.97 / long.max(1.);
    if (0.82..1.).contains(&share) { share } else { 1. }
}

/// Where `style` is drawn in a window of `(width, height)`: left, top, width
/// and height. It always goes from side to side. `size` is how much of the
/// height it has: those that rise from the ground stay on it, the others in
/// the middle. A scene is never less than whole.
pub(super) fn stage((width, height): (f32, f32), style: Visualizer, size: f32) -> (f32, f32, f32, f32) {
    use Visualizer::*;
    if shapes::is_scene(style) {
        return (0., 0., width, height);
    }
    let high = height * size;
    let top = match style {
        Bars | Line | Fill | Ridges | Led | AsciiBars | AsciiWave | TextWave => height - high,
        _ => (height - high) / 2.,
    };
    // Mirror keeps a margin of its own on both sides, which is left outside.
    const MARGIN: f32 = 0.035;
    let wide = if style == Mirror { width / (1. - 2. * MARGIN) } else { width };
    ((width - wide) / 2., top, wide, high)
}

/// What is written over the drawing: how far down the track details go, where
/// the lyrics begin and end, and how much there is of these, 0.0 to 1.0, and
/// of what is in the strip at the foot: the controls, or the faint mark.
#[derive(Clone, Copy, Debug)]
pub(super) struct Written {
    /// What it stands over.
    pub style: Visualizer,
    pub info: f32,
    pub lyrics: (f32, f32),
    pub made: f32,
    pub foot: f32,
}

/// How much of a drawing is covered behind the lyrics, and elsewhere while
/// there are some. Thin lines and soft colours take less away from them, and
/// would be lost.
fn covers(style: Visualizer) -> (f32, f32) {
    use Visualizer::*;
    match style {
        Line | Wave | Ridges | AsciiWave | Strings => (0.55, 0.3),
        TextWave | Aurora | Ribbons | Fireworks => (0.62, 0.35),
        _ => (0.74, 0.4),
    }
}

impl Written {
    /// How much of the ground's colour lies over the drawing, from place to
    /// place down a window `height` high, so that it can all be read.
    fn veil(self, height: f32) -> Vec<(f32, f32)> {
        let Self { style, info, lyrics: (from, to), made, foot } = self;
        let strip = height - VISUAL_STRIP;
        // From one amount at one place to another further down.
        let slope = |y: f32, (y0, a0): (f32, f32), (y1, a1): (f32, f32)| {
            a0 + (a1 - a0) * ((y - y0) / (y1 - y0).max(1.)).clamp(0., 1.)
        };
        let soft = (height * 0.16).max(90.);
        const DETAILS: f32 = 0.62;
        let (behind, around) = covers(style);
        let at = |y: f32| {
            let details = if info > 0. { slope(y, (info * 0.8, DETAILS), (info + soft, 0.)) } else { 0. };
            let foot = slope(y, (strip - 30., 0.), (strip + 22., 0.7 * foot));
            let lyrics = match y < (from + to) / 2. {
                // It goes on from the details, or a bright band would part the two.
                true if info > 0. => slope(y, (info * 0.8, DETAILS), (from, behind)),
                true => slope(y, (from - soft, around), (from, behind)),
                false => slope(y, (to, behind), (to + soft, around)),
            };
            details.max(foot).max(lyrics * made)
        };
        let mut places = vec![0., info * 0.8, info + soft, from - soft, from, to, to + soft, strip - 30., strip + 22., height];
        places.iter_mut().for_each(|y| *y = y.clamp(0., height).round());
        places.sort_by(f32::total_cmp);
        places.dedup();
        places.into_iter().map(|y| (y, at(y))).collect()
    }

    /// The veil, over a drawing that has the whole window.
    pub(super) fn paint(self, p: Palette) -> impl IntoElement {
        let paint = move |bounds: Bounds<Pixels>, _: (), window: &mut Window, _: &mut App| {
            for pair in self.veil(bounds.size.height.into()).windows(2) {
                let ((from, above), (to, below)) = (pair[0], pair[1]);
                let place = Bounds::new(
                    bounds.origin + point(px(0.), px(from)),
                    size(bounds.size.width, px(to - from)),
                );
                let stop = |alpha: f32, at: f32| linear_color_stop(p.surface.opacity(alpha), at);
                window.paint_quad(fill(place, linear_gradient(180., stop(above, 0.), stop(below, 1.))));
            }
        };
        canvas(|_, _, _| (), paint).absolute().inset_0()
    }
}

impl Shell {
    /// The choice of a place for the lyrics. The middle is one for the
    /// drawing too, and counts also while there are no lyrics.
    pub(super) fn visual_lyric_places(&self, cx: &mut Context<Self>) -> Choice {
        let style = self.settings.visualizer;
        let chosen = place(&self.own, self.settings.visual_layout, style);
        let usable = self.settings.visual_lyrics || !is_ring(style);
        let pick = cx.listener(move |this, place: &Option<LyricPlace>, _, cx| {
            let place = *place;
            let own = &mut this.own;
            choose(place, style, own, &mut this.settings.visual_layout);
            this.save_own();
            this.set_visual(|_| (), cx);
        });
        choices("visual-lyric-place", places(style), chosen, usable, pick).close()
    }
}

#[cfg(test)]
mod tests {
    // Not `super::*`: GPUI has a `test` attribute of its own.
    use super::{LyricPlace, Own, VISUAL_STRIP, VisualLayout, Visualizer, Written, choose, place, places, shapes, shrinks, stage, styles};

    const ROUND: [Visualizer; 6] = [
        Visualizer::Ring,
        Visualizer::RingBands,
        Visualizer::Halo,
        Visualizer::Burst,
        Visualizer::Warp,
        Visualizer::Orbits,
    ];

    #[test]
    fn the_middle_is_offered_where_no_cover_is_in_it() {
        for (style, name) in styles() {
            let middle = places(style).iter().any(|(place, _)| place.is_none());
            assert_eq!(middle, !ROUND.contains(&style), "{name}");
            let sides = places(style).iter().filter(|(place, _)| place.is_some()).count();
            assert_eq!(sides, 4, "{name}");
        }
        assert_eq!(styles().filter(|(style, _)| places(*style).len() == 5).count(), 18);
    }

    #[test]
    fn nobody_finds_their_lyrics_in_the_middle_unasked() {
        for side in [LyricPlace::Left, LyricPlace::Right, LyricPlace::Above, LyricPlace::Below] {
            let layout = VisualLayout { lyrics: side, ..VisualLayout::default() };
            assert!(styles().all(|(style, _)| place(&Own::default(), layout, style) == Some(side)));
        }
    }

    #[test]
    fn around_the_cover_they_go_to_their_side_and_come_back_after() {
        let (mut own, mut layout) = (Own::default(), VisualLayout::default());
        choose(Some(LyricPlace::Left), Visualizer::Bars, &mut own, &mut layout);
        choose(None, Visualizer::Bars, &mut own, &mut layout);
        for (style, name) in styles() {
            let side = ROUND.contains(&style).then_some(LyricPlace::Left);
            assert_eq!(place(&own, layout, style), side, "{name}");
        }
        // Another side for the ring is no word on the others.
        choose(Some(LyricPlace::Below), Visualizer::Ring, &mut own, &mut layout);
        assert_eq!(place(&own, layout, Visualizer::Ring), Some(LyricPlace::Below));
        assert_eq!(place(&own, layout, Visualizer::Bars), None);
        choose(Some(LyricPlace::Above), Visualizer::Bars, &mut own, &mut layout);
        assert_eq!(place(&own, layout, Visualizer::Bars), Some(LyricPlace::Above));
    }

    #[test]
    fn the_drawing_goes_from_edge_to_edge() {
        for (width, height) in [(960., 640.), (1280., 800.), (2560., 1440.)] {
            for (style, name) in styles().filter(|(style, _)| !ROUND.contains(style)) {
                let (left, top, wide, high) = stage((width, height), style, 1.);
                assert!(left <= 0. && left + wide >= width - 0.01, "{name}");
                assert_eq!((top, high), (0., height), "{name}");
                // Smaller, it is still as wide, and keeps to its ground or the middle.
                let (_, top, as_wide, high) = stage((width, height), style, 0.5);
                assert_eq!(as_wide, wide, "{name}");
                if !shapes::is_scene(style) {
                    assert_eq!(high, height / 2., "{name}");
                    assert!(top == height / 2. || top == height / 4., "{name}");
                }
            }
        }
        assert_eq!(stage((1280., 800.), Visualizer::Bars, 0.5).1, 400., "on the window's bottom edge");
        assert_eq!(stage((1280., 800.), Visualizer::Wave, 0.5).1, 200., "around the middle");
    }

    #[test]
    fn a_line_only_a_little_too_long_stays_in_one_row() {
        assert_eq!(shrinks(600., 1000.), 1., "a short one is as large as all");
        for long in [1000., 1100., 1180.] {
            let share = shrinks(long, 1000.);
            assert!(share < 1. && share * long < 1000., "{long}");
        }
        assert_eq!(shrinks(1800., 1000.), 1., "two full rows are no smaller");
    }

    /// How much there is of the veil at `y`.
    fn covered(written: Written, y: f32) -> f32 {
        let veil = written.veil(800.);
        let next = veil.iter().position(|(place, _)| *place >= y).unwrap().max(1);
        let ((y0, a0), (y1, a1)) = (veil[next - 1], veil[next]);
        a0 + (a1 - a0) * (y - y0) / (y1 - y0)
    }

    #[test]
    fn the_drawing_is_dimmer_behind_what_is_written() {
        let all = Written { style: Visualizer::Bars, info: 170., lyrics: (300., 580.), made: 1., foot: 1. };
        for y in [300., 440., 580.] {
            assert!(covered(all, y) > 0.7, "the lyrics at {y}");
        }
        assert!(covered(all, 60.) > 0.6 && covered(all, 800. - VISUAL_STRIP / 2.) > 0.6);
        // It comes and goes with the lyrics, a little in every frame.
        let halfway = Written { made: 0.5, ..all };
        assert!((covered(halfway, 440.) - covered(all, 440.) / 2.).abs() < 1e-3);
        // A drawing with nothing over it is as bright as ever.
        let alone = Written { info: 0., made: 0., foot: 0., ..all };
        assert!([0., 100., 440., 600.].iter().all(|y| covered(alone, *y) == 0.));
        // However little room there is, it goes down the window once and has an end.
        for lyrics in [(-50., 900.), (400., 400.)] {
            let veil = Written { lyrics, ..all }.veil(800.);
            assert!(veil.windows(2).all(|pair| pair[0].0 < pair[1].0));
            assert_eq!((veil[0].0, veil[veil.len() - 1].0), (0., 800.));
        }
    }
}
