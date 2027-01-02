//! The visualiser styles that are more than one shape: how each is painted,
//! from numbers that `visualizer` works out.

use gpui_kit::*;
use symphh_engine::shapes::{self, Moment};

use crate::app::Ink;
use crate::config::Visualizer;
use crate::material::Palette;
use crate::visualizer::{Beats, CellGrid, ascii_bars, ascii_wave, curve, halo, ridge};

/// How many layers the Halo style has behind each other, and how many frames
/// each is later than the one in front of it.
pub const HALO_LAYERS: usize = 6;
pub const HALO_LAG: usize = 3;
/// How many ridges the Ridges style shows, and how often a new one starts.
pub const RIDGES: usize = 38;
pub const RIDGE_EVERY: f32 = 0.06;

/// What a style needs to know besides the levels of this moment.
#[derive(Clone)]
pub enum Motion {
    None,
    /// The levels of the last moments, newest first.
    Halo(Vec<Vec<f32>>),
    /// The same, with how far the newest has moved on, 0.0 to 1.0, and its number.
    Ridges { past: Vec<Vec<f32>>, part: f32, number: usize },
    /// How many seconds ago the last beats were.
    Beats(Vec<f32>),
    /// The recent high of each column.
    Peaks(Vec<f32>),
    /// What the styles go by that the engine's `shapes` works out.
    Shapes(Moment),
}

impl Motion {
    /// Something for the style menu's small pictures to show.
    pub fn sample(style: Visualizer) -> Self {
        let past = |every: f32, count: usize| (0..count).map(|n| sample_levels(n as f32 * every)).collect();
        match style {
            Visualizer::Halo => Motion::Halo(past(0.12, HALO_LAYERS * HALO_LAG)),
            Visualizer::Ridges => Motion::Ridges { past: past(0.5, RIDGES), part: 0.5, number: RIDGES },
            Visualizer::Dots => Motion::Beats(vec![0.45]),
            Visualizer::Led => {
                Motion::Peaks(crate::visualizer::pairs(&sample_levels(0.)).iter().map(|l| (l + 0.12).min(1.)).collect())
            }
            _ if shapes::drawn(style).is_some() => Motion::Shapes(Moment::sample(&sample_levels(0.))),
            _ => Motion::None,
        }
    }
}

/// Levels that look like music, the same for the same `moment`.
pub fn sample_levels(moment: f32) -> Vec<f32> {
    (0..48)
        .map(|i| {
            let at = i as f32;
            let hills = (at * 0.42 + moment).sin() * (at * 0.17 - moment * 0.7).cos();
            ((0.42 + 0.5 * hills) * (1. - at / 80.) + 0.18 * (-at / 5.).exp()).clamp(0.05, 1.)
        })
        .collect()
}

fn at(x: f32, y: f32) -> Point<Pixels> {
    point(px(x), px(y))
}

/// Left, top, width and height as plain numbers.
fn plain(bounds: Bounds<Pixels>) -> (f32, f32, f32, f32) {
    (bounds.origin.x.into(), bounds.origin.y.into(), bounds.size.width.into(), bounds.size.height.into())
}

/// The direction, in radians, of point `i` of `total` set evenly around a
/// circle: the first straight up, the rest clockwise, all of them `turn`
/// further round.
pub fn angle_at(i: usize, total: usize, turn: f32) -> f32 {
    std::f32::consts::TAU * i as f32 / total.max(1) as f32 - std::f32::consts::FRAC_PI_2 + turn
}

/// Closed shapes behind the cover, each showing the sound a moment later than
/// the one in front of it, so that a beat bursts out in colours. `turn` is
/// how far round they have turned, in radians.
pub fn paint_halo(
    past: &[Vec<f32>],
    bounds: Bounds<Pixels>,
    radius: f32,
    turn: f32,
    ink: &Ink,
    p: Palette,
    window: &mut Window,
) {
    // How far each layer looks to its sides; the later ones are rounder.
    const SOFT: [usize; HALO_LAYERS] = [1, 2, 2, 3, 4, 5];
    let (left, top, width, height) = plain(bounds);
    let (cx, cy) = (left + width / 2., top + height / 2.);
    let rim = (radius * 0.035).max(2.);
    let reach = (width.min(height) / 2. - radius - rim).max(8.);
    for layer in (0..HALO_LAYERS).rev() {
        let k = layer as f32;
        let Some(levels) = past.get(layer * HALO_LAG).or(past.last()) else { return };
        let around = halo(levels, SOFT[layer]);
        let mut shape = PathBuilder::fill();
        for (i, level) in around.iter().enumerate() {
            // A sliver of every colour shows even when the sound stands still.
            let rise = (0.035 * k + (0.62 + 0.075 * k) * level.powf(1.1)).min(1.);
            let r = radius + rim + reach * rise;
            let angle = angle_at(i, around.len(), turn);
            let to = at(cx + r * angle.cos(), cy + r * angle.sin());
            if i == 0 { shape.move_to(to) } else { shape.line_to(to) }
        }
        shape.close();
        let colour = if layer == 0 { p.on_surface } else { ink.layer(k / HALO_LAYERS as f32) };
        if let Ok(path) = shape.build() {
            window.paint_path(path, colour);
        }
    }
}

/// Lines behind lines, like a mountain range seen from the front: the nearest
/// is the sound now, and each one behind it a moment longer ago. Where they
/// are to fill the window (`fills`) they go from side to side.
pub fn paint_ridges(
    levels: &[f32],
    (past, part, number): (&[Vec<f32>], f32, usize),
    bounds: Bounds<Pixels>,
    ink: &Ink,
    fills: bool,
    p: Palette,
    window: &mut Window,
) {
    const POINTS: usize = 121;
    /// How many gaps between lines the tallest hill is high.
    const TALL: f32 = 8.;
    let (left, top, width, height) = plain(bounds);
    let wide = if fills { width } else { (width * 0.94).min(height * 1.7) };
    let x0 = left + (width - wide) / 2.;
    let gap = height / (RIDGES as f32 + TALL * 0.8);
    let stroke = (height * 0.0032).clamp(1.2, 5.);
    let x_of = |i: f32| x0 + wide * i / (POINTS - 1) as f32;
    // The lowest free place at every point. What is behind a nearer hill is
    // left out, not painted over, so that anything can be behind the lines.
    let mut free = [f32::MAX; POINTS];
    let now = std::iter::once((levels, 0., number + 1));
    let before = past.iter().take(RIDGES).enumerate().map(|(n, levels)| {
        (levels.as_slice(), n as f32 + part, number.saturating_sub(n))
    });
    for (levels, back, number) in now.chain(before) {
        let base = top + height - stroke - back * gap;
        let line: Vec<f32> = ridge(levels, number, POINTS).into_iter().map(|h| base - h * TALL * gap).collect();
        let mut path = PathBuilder::stroke(px(stroke));
        let mut drawing = false;
        let mut any = false;
        for i in 0..POINTS {
            let above = |i: usize| free[i].min(1e6) - line[i];
            let seen = above(i) > 0.;
            if i > 0 && seen != (above(i - 1) > 0.) {
                // Where it comes out from behind a hill, or goes behind one.
                let (a, b) = (above(i - 1), above(i));
                let t = a / (a - b);
                let edge = at(x_of(i as f32 - 1. + t), line[i - 1] + (line[i] - line[i - 1]) * t);
                if seen { path.move_to(edge) } else { path.line_to(edge) }
                (drawing, any) = (seen, true);
            }
            if seen {
                let to = at(x_of(i as f32), line[i]);
                if drawing { path.line_to(to) } else { path.move_to(to) }
                (drawing, any) = (true, true);
            }
        }
        for (free, y) in free.iter_mut().zip(&line) {
            *free = free.min(*y);
        }
        // Fainter with distance, and gone at the far end before they are dropped.
        let far = back / RIDGES as f32;
        let alpha = (1. - 0.6 * far) * ((1. - far) * 8.).clamp(0., 1.);
        if any && let Ok(path) = path.build() {
            // Thin lines need more light than their colour alone has.
            let colour = ink.layer(far * 0.7).blend(p.on_surface.opacity(0.4));
            window.paint_path(path, colour.opacity(alpha));
        }
    }
}

/// A field of dots that swell from the middle row with the sound, and a ring
/// that runs outwards from the centre with every beat. Where it is to fill the
/// window (`fills`) it has as many rows as that takes.
pub fn paint_dots(
    levels: &[f32],
    beats: &[f32],
    bounds: Bounds<Pixels>,
    ink: &Ink,
    fills: bool,
    p: Palette,
    window: &mut Window,
) {
    let (left, top, width, height) = plain(bounds);
    let columns = levels.len().max(1);
    let pitch = width / columns as f32;
    // An odd number, so that one row is the middle.
    let rows = match fills {
        true => dot_rows(height, pitch),
        false => {
            let rows = ((height / pitch) as usize).clamp(3, 35);
            rows - (1 - rows % 2)
        }
    };
    let half = (rows / 2) as f32;
    let (cx, cy) = (left + width / 2., top + height / 2.);
    let idle = p.on_surface.opacity(0.13);
    for (column, level) in levels.iter().enumerate() {
        let x = left + (column as f32 + 0.5) * pitch;
        let colour = ink.at(column as f32 / columns as f32);
        for row in 0..rows {
            let off = row as f32 - half;
            let lit = (level * (half + 1.) * 1.15 - off.abs() + 0.15).clamp(0., 1.);
            let y = cy + off * pitch;
            let away = (x - cx).hypot(y - cy);
            let wave: f32 = beats
                .iter()
                .map(|age| {
                    let near = 1. - ((away - age * width * 0.62).abs() / (pitch * 2.4)).min(1.);
                    near * (1. - age / Beats::LAST).max(0.)
                })
                .fold(0., f32::max);
            let r = pitch * (0.1 + 0.32 * lit + 0.13 * wave * (1. - lit));
            let dot = Bounds::new(at(x - r, y - r), size(px(2. * r), px(2. * r)));
            let ink = if lit > 0. { idle.blend(colour.opacity(0.25 + 0.75 * lit)) } else { idle };
            let ink = if wave > 0. { ink.blend(colour.opacity(0.55 * wave * (1. - lit))) } else { ink };
            window.paint_quad(fill(dot, ink).corner_radii(px(r)));
        }
    }
}

/// How many rows of dots `pitch` apart reach over `height`, the outermost cut
/// by its edges at most. An odd number, so that one is the middle.
fn dot_rows(height: f32, pitch: f32) -> usize {
    let rows = ((height / pitch.max(1.)).ceil() as usize).clamp(3, 99);
    rows + (1 - rows % 2)
}

/// How many rows of the meter's lights fill a window `height` high, with
/// columns `across` wide: so many that a light keeps its shape.
fn led_rows(height: f32, across: f32) -> usize {
    ((height * 1.9 / across.max(1.)).round() as usize).clamp(10, 70)
}

/// The lights of a hi-fi's level meter, with the recent high of each column.
/// Where they are to fill the window (`fills`) they go from side to side.
pub fn paint_led(
    levels: &[f32],
    peaks: &[f32],
    bounds: Bounds<Pixels>,
    ink: &Ink,
    fills: bool,
    p: Palette,
    window: &mut Window,
) {
    let (left, top, width, height) = plain(bounds);
    let columns = crate::visualizer::pairs(levels);
    // Lights are wide and low; a very wide window doesn't stretch them.
    let wide = if fills { width } else { width.min(height * 2.3) };
    let across = wide / columns.len().max(1) as f32;
    let rows = if fills { led_rows(height, across) } else { 28 };
    let down = height / rows as f32;
    let (w, h) = (across * 0.82, down * 0.62);
    let x0 = left + (width - wide) / 2. + (across - w) / 2.;
    let unlit = p.on_surface.opacity(0.07);
    for (column, level) in columns.iter().enumerate() {
        let lit = (level * rows as f32).round() as usize;
        let peak = peaks.get(column).map_or(0, |peak| (peak * rows as f32).round() as usize);
        for row in 0..rows {
            let spot = at(x0 + column as f32 * across, top + height - (row + 1) as f32 * down);
            let light = ink.layer(row as f32 / rows as f32 * 0.75);
            let colour = if row < lit {
                light
            } else if row + 1 == peak {
                light.blend(p.on_surface.opacity(0.35))
            } else {
                unlit
            };
            window.paint_quad(fill(Bounds::new(spot, size(px(w), px(h))), colour).corner_radii(px(h * 0.3)));
        }
    }
}

/// A grid of cells in the shape of type that covers `width` by `height` screen
/// pixels from edge to edge, standing on the lower one, with its columns and
/// rows. They are about as wide as `columns` of them would need to be.
fn covering(width: f32, height: f32, columns: usize) -> (CellGrid, usize, usize) {
    let wide = (width / columns.max(1) as f32).round().max(5.);
    let high = (wide / 0.6).round();
    let (columns, rows) = ((width / wide).ceil().max(1.), (height / high).ceil().max(1.));
    let origin = (((width - wide * columns) / 2.).round() as i32, (height - high * rows).round() as i32);
    (CellGrid { cell: (wide as i32, high as i32), origin }, columns as usize, rows as usize)
}

/// The same run of `values` in `count` steps.
fn spread(values: &[f32], count: usize) -> Vec<f32> {
    if count == values.len() || values.is_empty() {
        return values.to_vec();
    }
    let last = values.len() - 1;
    (0..count)
        .map(|n| {
            let at = n as f32 * last as f32 / (count - 1).max(1) as f32;
            let low = (at as usize).min(last);
            values[low] + (values[(low + 1).min(last)] - values[low]) * (at - low as f32)
        })
        .collect()
}

/// Draw one of the ASCII visualiser styles into `bounds`: characters as shapes,
/// in cells of whole screen pixels. Where they are to fill the window (`fills`)
/// there are as many cells as that takes, and the sound is spread over them.
pub fn paint_ascii(
    style: Visualizer,
    levels: &[f32],
    bounds: Bounds<Pixels>,
    ink: Hsla,
    fills: bool,
    window: &mut Window,
) {
    let scale = window.scale_factor();
    let (left, top) = (f32::from(bounds.origin.x), f32::from(bounds.origin.y));
    let (width, height) = (f32::from(bounds.size.width) * scale, f32::from(bounds.size.height) * scale);
    // Everything below counts in screen pixels, from the grid's first cell.
    let place = |grid: &CellGrid| {
        ((left * scale).round() + grid.origin.0 as f32, (top * scale).round() + grid.origin.1 as f32)
    };
    if style == Visualizer::AsciiBars {
        // Bars two characters wide, with one character between them.
        let cells = (levels.len() * 3).saturating_sub(1);
        let (grid, rows, bars) = match fills {
            true => {
                let (grid, columns, rows) = covering(width, height, cells);
                // As many whole bars as there is width for.
                let bars = ((columns + 1) / 3).max(1);
                let spare = width - ((bars * 3 - 1) as i32 * grid.cell.0) as f32;
                (CellGrid { origin: ((spare / 2.).round() as i32, grid.origin.1), ..grid }, rows, bars)
            }
            false => {
                let (grid, rows) = CellGrid::fill(width, height, cells, 24..=40);
                (grid, rows, levels.len())
            }
        };
        let levels = &spread(levels, bars);
        let (x0, y0) = place(&grid);
        let (wide, high) = grid.cell;
        // A hair between the rows, which is what makes them characters.
        let gap = if high >= 6 { (high / 12).max(1) } else { 0 };
        for (n, eighths) in ascii_bars(levels, rows).into_iter().enumerate() {
            let x = x0 + (n as i32 * 3 * wide) as f32;
            for row in 0..eighths.div_ceil(8) {
                let filled = (eighths - row * 8).min(8) as f32 / 8.;
                let tall = ((high - gap) as f32 * filled).round().max(1.);
                let foot = y0 + ((rows - row) as i32 * high) as f32;
                let block = Bounds::new(
                    point(px(x / scale), px((foot - tall) / scale)),
                    size(px((2 * wide) as f32 / scale), px(tall / scale)),
                );
                window.paint_quad(fill(block, ink));
            }
        }
        return;
    }
    // The same smooth curve the Line style draws, in characters: steady from
    // frame to frame, unlike a raw waveform.
    let centred: Vec<f32> = curve(levels, 2, false).iter().map(|level| level * 2. - 1.).collect();
    let (grid, rows, columns) = match fills {
        true => {
            let (grid, columns, rows) = covering(width, height, centred.len());
            (grid, rows, columns)
        }
        false => {
            let (grid, rows) = CellGrid::fill(width, height, centred.len(), 24..=40);
            (grid, rows, centred.len())
        }
    };
    let centred = spread(&centred, columns);
    let (x0, y0) = place(&grid);
    let (wide, high) = (grid.cell.0 as f32, grid.cell.1 as f32);
    let thick = (high * 0.11).round().max(1.);
    for (row, line) in ascii_wave(&centred, rows).iter().enumerate() {
        for (column, character) in line.chars().enumerate() {
            let (x, y) = (x0 + column as f32 * wide, y0 + row as f32 * high);
            let mut block = |x: f32, y: f32, w: f32, h: f32| {
                let at = Bounds::new(point(px(x / scale), px(y / scale)), size(px(w / scale), px(h / scale)));
                window.paint_quad(fill(at, ink));
            };
            match character {
                '-' => block(x + (wide * 0.1).round(), y + ((high - thick) / 2.).round(), (wide * 0.8).round().max(1.), thick),
                '|' => block(x + ((wide - thick) / 2.).round(), y, thick, high),
                '/' | '\\' => {
                    let (from, to) = if character == '/' { (high, 0.) } else { (0., high) };
                    let mut slash = PathBuilder::stroke(px(thick / scale));
                    slash.move_to(point(px(x / scale), px((y + from) / scale)));
                    slash.line_to(point(px((x + wide) / scale), px((y + to) / scale)));
                    if let Ok(path) = slash.build() {
                        window.paint_path(path, ink);
                    }
                }
                _ => {}
            }
        }
    }
}

#[cfg(test)]
mod tests {
    // Not `super::*`: GPUI has a `test` attribute of its own.
    use super::{angle_at, covering, dot_rows, led_rows, spread};

    #[test]
    fn a_ring_starts_at_the_top_and_turns_by_what_it_is_given() {
        use std::f32::consts::{FRAC_PI_2, TAU};
        assert_eq!(angle_at(0, 8, 0.), -FRAC_PI_2, "straight up");
        assert!(angle_at(2, 8, 0.).abs() < 1e-6, "a quarter of the way round points right");
        assert!((angle_at(0, 8, 0.5) - (0.5 - FRAC_PI_2)).abs() < 1e-6);
        assert!((angle_at(8, 8, 0.) - angle_at(0, 8, 0.) - TAU).abs() < 1e-5, "once round");
    }

    const WINDOWS: [(f32, f32); 5] = [(960., 640.), (960., 1400.), (1280., 800.), (2560., 1440.), (3440., 1440.)];

    #[test]
    fn what_fills_the_window_leaves_no_edge_free() {
        for (width, height) in WINDOWS {
            let pitch = width / 48.;
            let rows = dot_rows(height, pitch);
            assert!(rows % 2 == 1 && rows as f32 * pitch >= height, "{rows} rows in {height}");
            assert!((rows - 2) as f32 * pitch < height, "none is out of sight");
            for columns in [95, 143] {
                let (grid, across, down) = covering(width, height, columns);
                let ((wide, high), (left, top)) = (grid.cell, grid.origin);
                assert!(left <= 0 && left + across as i32 * wide >= width as i32);
                assert!(top <= 0 && top + down as i32 * high == height as i32, "on the lower edge");
                assert!((wide as f32 / high as f32 - 0.6).abs() < 0.05, "in the shape of type");
                assert!(across * down < 20_000, "{across} by {down} cells");
            }
        }
    }

    #[test]
    fn a_light_of_the_meter_keeps_its_shape() {
        for (width, height) in WINDOWS {
            let across = width / 24.;
            let down = height / led_rows(height, across) as f32;
            assert!((1.7..2.1).contains(&(across / down)), "{across} by {down}");
        }
    }

    #[test]
    fn spread_wider_the_sound_is_the_same() {
        let levels = [0., 1., 0.5];
        assert_eq!(spread(&levels, 3), levels);
        assert_eq!(spread(&levels, 5), [0., 0.5, 1., 0.75, 0.5]);
        assert_eq!((spread(&levels, 1), spread(&[], 4)), (vec![0.], vec![]));
    }
}
