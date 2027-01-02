//! Paints the shapes that the engine's `shapes` works out. Both apps have
//! this, so that a style looks the same on both: a change here belongs there
//! too.

use gpui_kit::*;
use symphh_engine::shapes::{Fill, Paint, Shape, Spot, Tone};

use crate::app::Ink;
use crate::material::Palette;

/// The colour that is meant, in this theme and with this ink.
fn colour(paint: Paint, ink: &Ink, p: Palette) -> Hsla {
    let plain = match paint.tone {
        Tone::Along(at) => ink.at(at),
        Tone::Layer(back) => ink.layer(back),
        Tone::Front => p.on_surface,
        Tone::Ground => p.surface,
    };
    let shining = if paint.shine > 0. {
        // Blending is for what lies over something, and this has to stay as clear as it is.
        plain.opacity(1. / plain.a.max(0.001)).blend(p.on_surface.opacity(paint.shine)).opacity(plain.a)
    } else {
        plain
    };
    shining.opacity(paint.alpha)
}

fn background(fill: Fill, ink: &Ink, p: Palette) -> Background {
    let between = |angle: f32, from: Paint, to: Paint| {
        linear_gradient(
            angle,
            linear_color_stop(colour(from, ink, p), 0.),
            linear_color_stop(colour(to, ink, p), 1.),
        )
    };
    match fill {
        Fill::Plain(paint) => colour(paint, ink, p).into(),
        Fill::Down(from, to) => between(180., from, to),
        Fill::Right(from, to) => between(90., from, to),
    }
}

/// Paint them one after another, on a stage that begins where `bounds` do.
/// What reaches over its edge is cut off, or else may be seen beside it.
pub fn paint_shapes(shapes: &[Shape], bounds: Bounds<Pixels>, cut: bool, ink: &Ink, p: Palette, window: &mut Window) {
    let place = |(x, y): Spot| bounds.origin + point(px(x), px(y));
    let trace = |mut path: PathBuilder, runs: &[Vec<Spot>], closed: bool| {
        for run in runs {
            for (n, spot) in run.iter().enumerate() {
                if n == 0 { path.move_to(place(*spot)) } else { path.line_to(place(*spot)) }
            }
            if closed {
                path.close();
            }
        }
        path.build().ok()
    };
    window.with_content_mask(cut.then_some(ContentMask { bounds }), |window| {
        for shape in shapes {
            match shape {
                Shape::Box { at, size: (width, height), round, fill: paint } => {
                    let place = Bounds::new(place(*at), size(px(*width), px(*height)));
                    window.paint_quad(fill(place, background(*paint, ink, p)).corner_radii(px(*round)));
                }
                Shape::Area { runs, fill } => {
                    if let Some(path) = trace(PathBuilder::fill(), runs, true) {
                        window.paint_path(path, background(*fill, ink, p));
                    }
                }
                Shape::Line { runs, width, fill } => {
                    let options = StrokeOptions {
                        line_width: *width,
                        line_cap: LineCap::Round,
                        line_join: LineJoin::Round,
                        ..Default::default()
                    };
                    let path = PathBuilder::default().with_style(PathStyle::Stroke(options));
                    if let Some(path) = trace(path, runs, false) {
                        window.paint_path(path, background(*fill, ink, p));
                    }
                }
            }
        }
    });
}
