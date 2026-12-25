//! The visualiser's backdrop: the album cover, blurred until only its colours
//! are left, and dark (or light) enough for text to stand on.
//!
//! It is made once per cover, away from the interface's thread. Its darkness
//! is part of the picture, with a little noise, because a dark layer over a
//! smooth picture shows bands.

use std::path::Path;
use std::sync::Arc;

use gpui_kit::RenderImage;

type Colour = [f32; 3];

/// What the backdrop is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Mood {
    /// Light text goes on it.
    pub dark: bool,
    /// No colour at all, only light and shade.
    pub grey: bool,
}

/// Width and height of the picture; it is stretched over the window.
const SIZE: (u32, u32) = (960, 540);
/// The cover is brought down to this many pixels a side before blurring.
const SMALL: usize = 48;

/// The brightest the dark backdrop gets, as luminance: white text on it has a
/// contrast of over 9 to 1.
const BRIGHTEST: f32 = 0.058;

/// Make the backdrop for the cover at `path`. Blocking.
pub fn make(path: &Path, mood: Mood) -> Option<Arc<RenderImage>> {
    let image = image::ImageReader::open(path).ok()?.with_guessed_format().ok()?.decode().ok()?;
    let small = image.resize_exact(SMALL as u32, SMALL as u32, image::imageops::FilterType::Triangle).into_rgb8();
    let pixels: Vec<Colour> = small.pixels().map(|p| p.0.map(|c| f32::from(c) / 255.)).collect();
    let picture = paint(&pixels, SIZE, mood);
    Some(Arc::new(RenderImage::new(vec![image::Frame::new(picture)])))
}

/// The picture itself, in the order GPUI wants its colours: blue first.
fn paint(cover: &[Colour], (width, height): (u32, u32), mood: Mood) -> image::RgbaImage {
    let soft = blurred(cover, 3.6);
    image::RgbaImage::from_fn(width, height, |x, y| {
        let (u, v) = (x as f32 / width as f32, y as f32 / height as f32);
        // Bent a little, so that it reads as light and not as the cover again.
        let (bu, bv) = (u + 0.16 * (v * 4.1 + 0.6).sin(), v + 0.14 * (u * 3.7 + 2.1).sin());
        let colour = toned(sample(&soft, bu, bv), mood);
        // Calmer towards the edges, where the text is.
        let out = ((u - 0.5).powi(2) + (v - 0.5).powi(2)) * 2.;
        let shade = if mood.dark { 1. - 0.38 * out } else { 1. };
        let noise = (scatter(x, y) - 0.5) * 1.6;
        let [r, g, b] = colour.map(|c| (c * shade * 255. + noise).round().clamp(0., 255.) as u8);
        image::Rgba([b, g, r, 255])
    })
}

/// Blur a square picture. `spread` is in pixels; the edges go on outwards.
fn blurred(pixels: &[Colour], spread: f32) -> Vec<Colour> {
    let reach = (spread * 2.5).ceil() as i32;
    let weights: Vec<f32> = (-reach..=reach).map(|d| (-(d * d) as f32 / (2. * spread * spread)).exp()).collect();
    let total: f32 = weights.iter().sum();
    let pass = |from: &[Colour], across: bool| -> Vec<Colour> {
        (0..SMALL * SMALL)
            .map(|i| {
                let (x, y) = ((i % SMALL) as i32, (i / SMALL) as i32);
                let mut sum = [0f32; 3];
                for (d, weight) in (-reach..=reach).zip(&weights) {
                    let inside = |at: i32| at.clamp(0, SMALL as i32 - 1) as usize;
                    let from = from[if across { inside(y) * SMALL + inside(x + d) } else { inside(y + d) * SMALL + inside(x) }];
                    (0..3).for_each(|c| sum[c] += from[c] * weight);
                }
                sum.map(|c| c / total)
            })
            .collect()
    };
    pass(&pass(pixels, true), false)
}

/// The colour at `u`, `v` (0.0 to 1.0), between the pixels around it. Past
/// an edge the picture comes back mirrored.
fn sample(pixels: &[Colour], u: f32, v: f32) -> Colour {
    let place = |at: f32| {
        let at = at.rem_euclid(2.);
        (if at > 1. { 2. - at } else { at }) * (SMALL - 1) as f32
    };
    let (x, y) = (place(u), place(v));
    let (x0, y0) = (x as usize, y as usize);
    let (x1, y1) = ((x0 + 1).min(SMALL - 1), (y0 + 1).min(SMALL - 1));
    // Eased, or the grid of the small picture shows as creases.
    let ease = |t: f32| t * t * (3. - 2. * t);
    let (fx, fy) = (ease(x.fract()), ease(y.fract()));
    std::array::from_fn(|c| {
        let row = |y: usize| pixels[y * SMALL + x0][c] * (1. - fx) + pixels[y * SMALL + x1][c] * fx;
        row(y0) * (1. - fy) + row(y1) * fy
    })
}

/// How bright a colour is to the eye, 0.0 to 1.0.
fn luminance(colour: Colour) -> f32 {
    let [r, g, b] = colour.map(|c| if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) });
    0.2126 * r + 0.7152 * g + 0.0722 * b
}

/// Richer in colour, and brought to where text can stand on it.
fn toned(colour: Colour, mood: Mood) -> Colour {
    let grey = colour[0] * 0.299 + colour[1] * 0.587 + colour[2] * 0.114;
    let strength = if mood.grey { 0. } else { 1.7 };
    let mut rich = colour.map(|c| (grey + (c - grey) * strength).clamp(0., 1.));
    if !mood.dark {
        return rich.map(|c| 0.98 - (1. - c) * 0.2);
    }
    // Orange and yellow go brown when they get dark; nearer to red they glow.
    let [r, g, b] = rich;
    if r > b && g > b {
        let warm = ((1.15 * r - g) / (0.3 * r)).clamp(0., 1.);
        rich[1] = g - 0.45 * warm * (g - b);
    }
    // Bright colours level off below the limit instead of all ending on it.
    let light = luminance(rich);
    let wanted = BRIGHTEST * (1. - (-light / (BRIGHTEST * 2.6)).exp());
    // Dark covers keep a trace of light, so that the page isn't just black.
    let floor = [0.045, 0.045, 0.055];
    let scale = if light > 0. { (wanted / light).min(1.) } else { 0. };
    let mut toned = rich.map(|c| c * scale.powf(1. / 2.4));
    while luminance(toned) > BRIGHTEST {
        toned = toned.map(|c| c * 0.97);
    }
    std::array::from_fn(|c| toned[c].max(floor[c]))
}

/// A number from 0.0 to 1.0 for every pixel, without a pattern to it.
fn scatter(x: u32, y: u32) -> f32 {
    let mut h = x.wrapping_mul(0x9E37_79B1) ^ y.wrapping_mul(0x85EB_CA77);
    h = (h ^ (h >> 15)).wrapping_mul(0x2C1B_3C6D);
    h = (h ^ (h >> 13)).wrapping_mul(0x297A_2D39);
    ((h ^ (h >> 16)) & 0xFFFF) as f32 / 65535.
}

#[cfg(test)]
mod tests {
    use super::*;

    fn flat(colour: Colour) -> Vec<Colour> {
        vec![colour; SMALL * SMALL]
    }

    fn contrast(a: f32, b: f32) -> f32 {
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }

    fn brightness(picture: &image::RgbaImage) -> (f32, f32) {
        picture.pixels().fold((1f32, 0f32), |(low, high), p| {
            let light = luminance([p.0[2], p.0[1], p.0[0]].map(|c| f32::from(c) / 255.));
            (low.min(light), high.max(light))
        })
    }

    #[test]
    fn text_can_be_read_on_every_cover() {
        for colour in [[1., 1., 1.], [1., 0.9, 0.], [0., 1., 0.4], [1., 0., 0.], [0.02, 0.02, 0.02], [0.5, 0.5, 0.5]] {
            let dark = paint(&flat(colour), (64, 36), Mood { dark: true, grey: false });
            assert!(contrast(1., brightness(&dark).1) > 8.5, "white on {colour:?}");
            let light = paint(&flat(colour), (64, 36), Mood { dark: false, grey: false });
            assert!(contrast(0.012, brightness(&light).0) > 7., "black on {colour:?}");
        }
    }

    #[test]
    fn it_keeps_the_covers_colour_unless_told_not_to() {
        let red = flat([0.8, 0.2, 0.2]);
        let shown = paint(&red, (64, 36), Mood { dark: true, grey: false });
        let [b, g, r, a] = shown.get_pixel(32, 18).0;
        assert!(r > g.saturating_mul(2) && r > b.saturating_mul(2), "red stays red: {r} {g} {b}");
        assert_eq!(a, 255);
        let [b, _, r, _] = paint(&red, (64, 36), Mood { dark: true, grey: true }).get_pixel(32, 18).0;
        assert!(r.abs_diff(b) < 6);
    }

    #[test]
    fn neighbouring_pixels_differ_only_slightly() {
        // Half black, half white: the hardest edge a cover can have.
        let cover: Vec<Colour> = (0..SMALL * SMALL).map(|i| if i % SMALL < SMALL / 2 { [0.; 3] } else { [1.; 3] }).collect();
        let picture = paint(&cover, SIZE, Mood { dark: true, grey: false });
        for x in 1..SIZE.0 {
            let (a, b) = (picture.get_pixel(x - 1, 270).0, picture.get_pixel(x, 270).0);
            assert!(a[1].abs_diff(b[1]) <= 4, "an edge at {x}");
        }
    }
}
