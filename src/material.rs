//! Material 3 colour. The scheme is generated from a source colour: the
//! playing album's cover when "Colour from cover art" is on, otherwise the
//! baseline purple. Light/dark follows the Theme setting.

use std::path::Path;
use std::rc::Rc;

use gpui_kit::component::{Theme, ThemeConfig, ThemeMode};
use gpui_kit::*;
use material_colors::color::Rgb;
use material_colors::theme::ThemeBuilder;

use crate::config::{ColorStyle, ThemeChoice};

/// Source colours offered as palettes: the Material baseline purple first,
/// then the seeds Material apps commonly ship.
pub const PALETTES: [(&str, u32); 8] = [
    ("Purple", 0x6750A4),
    ("Blue", 0x0B57D0),
    ("Teal", 0x006A6A),
    ("Green", 0x386A20),
    ("Yellow", 0x7C5800),
    ("Orange", 0x9C4323),
    ("Red", 0xB3261E),
    ("Pink", 0x984061),
];

pub const DISPLAY_FONT: &str = "Gabarito";
pub const TEXT_FONT: &str = "Rubik";

/// The colour roles our own views paint with.
#[derive(Clone, Copy)]
pub struct Palette {
    pub primary: Hsla,
    pub secondary_container: Hsla,
    pub on_secondary_container: Hsla,
    pub surface: Hsla,
    pub surface_container_low: Hsla,
    pub surface_container: Hsla,
    pub surface_container_high: Hsla,
    pub on_surface: Hsla,
    pub on_surface_variant: Hsla,
    pub outline: Hsla,
    pub outline_variant: Hsla,
    pub error: Hsla,
}

impl Palette {
    fn from(s: &material_colors::scheme::Scheme) -> Self {
        let c = |v: Rgb| -> Hsla { rgb(hex(v)).into() };
        Self {
            primary: c(s.primary),
            secondary_container: c(s.secondary_container),
            on_secondary_container: c(s.on_secondary_container),
            surface: c(s.surface),
            surface_container_low: c(s.surface_container_low),
            surface_container: c(s.surface_container),
            surface_container_high: c(s.surface_container_high),
            on_surface: c(s.on_surface),
            on_surface_variant: c(s.on_surface_variant),
            outline: c(s.outline),
            outline_variant: c(s.outline_variant),
            error: c(s.error),
        }
    }

    /// M3 hover "state layer": the content colour at 8% over the container.
    pub fn hover(&self) -> Hsla {
        self.on_surface.opacity(0.08)
    }
}

fn hex(c: Rgb) -> u32 {
    (c.red as u32) << 16 | (c.green as u32) << 8 | c.blue as u32
}

type Scheme = material_colors::scheme::Scheme;

struct State {
    source: u32,
    style: ColorStyle,
    black: bool,
    /// The (light, dark) schemes on screen right now.
    shown: (Scheme, Scheme),
    /// A colour change in progress: where it started, where it is going, and when it began.
    fade: Option<((Scheme, Scheme), (Scheme, Scheme), std::time::Instant)>,
    light: Palette,
    dark: Palette,
}

/// How long a colour scheme change takes to fade in.
const FADE: std::time::Duration = std::time::Duration::from_millis(600);

/// `from` moved `t` (0..=1) of the way to `to`, for every colour role we use.
fn mix(from: &Scheme, to: &Scheme, t: f32) -> Scheme {
    let channel = |a: u8, b: u8| (a as f32 + (b as f32 - a as f32) * t).round() as u8;
    let blend = |a: Rgb, b: Rgb| Rgb::new(channel(a.red, b.red), channel(a.green, b.green), channel(a.blue, b.blue));
    let mut out = *to;
    out.primary = blend(from.primary, to.primary);
    out.on_primary = blend(from.on_primary, to.on_primary);
    out.secondary_container = blend(from.secondary_container, to.secondary_container);
    out.on_secondary_container = blend(from.on_secondary_container, to.on_secondary_container);
    out.surface = blend(from.surface, to.surface);
    out.surface_container_low = blend(from.surface_container_low, to.surface_container_low);
    out.surface_container = blend(from.surface_container, to.surface_container);
    out.surface_container_high = blend(from.surface_container_high, to.surface_container_high);
    out.surface_container_highest = blend(from.surface_container_highest, to.surface_container_highest);
    out.on_surface = blend(from.on_surface, to.on_surface);
    out.on_surface_variant = blend(from.on_surface_variant, to.on_surface_variant);
    out.outline = blend(from.outline, to.outline);
    out.outline_variant = blend(from.outline_variant, to.outline_variant);
    out.error = blend(from.error, to.error);
    out.on_error = blend(from.on_error, to.on_error);
    out
}

/// Put a (light, dark) pair of schemes on screen: our palette and the stock components' theme.
fn show(light: Scheme, dark: Scheme, cx: &mut App) {
    if cx.has_global::<State>() {
        let state = cx.global_mut::<State>();
        state.shown = (light, dark);
        state.light = Palette::from(&light);
        state.dark = Palette::from(&dark);
    }
    let light = Rc::new(theme_config("symphh Light", "light", &light));
    let dark = Rc::new(theme_config("symphh Dark", "dark", &dark));
    let theme = Theme::global_mut(cx);
    theme.light_theme = light;
    theme.dark_theme = dark;
    let mode = theme.mode;
    Theme::change(mode, None, cx);
}

/// Advance a colour fade by one frame. Returns true while more frames are needed.
pub fn animate(cx: &mut App) -> bool {
    let Some((from, to, started)) = cx.try_global::<State>().and_then(|s| s.fade) else { return false };
    let t = (started.elapsed().as_secs_f32() / FADE.as_secs_f32()).min(1.);
    // Ease in and out, so the change starts and lands gently.
    let eased = t * t * (3. - 2. * t);
    show(mix(&from.0, &to.0, eased), mix(&from.1, &to.1, eased), cx);
    if t >= 1. {
        cx.global_mut::<State>().fade = None;
    }
    t < 1.
}

impl Global for State {}

/// `cx.m3()` gives the palette for the current scheme and light/dark mode.
pub trait Material {
    fn m3(&self) -> Palette;
}

impl Material for App {
    fn m3(&self) -> Palette {
        let state = self.global::<State>();
        if Theme::global(self).is_dark() { state.dark } else { state.light }
    }
}

/// Map M3 roles onto GPUI Kit's theme keys so stock components (buttons,
/// sliders, switches, inputs, scrollbars, tooltips) match our own views.
fn theme_config(name: &str, mode: &str, s: &material_colors::scheme::Scheme) -> ThemeConfig {
    let h = |v: Rgb| format!("#{:06x}", hex(v));
    let ha = |v: Rgb, a: u8| format!("#{:06x}{a:02x}", hex(v));
    let json = serde_json::json!({
        "name": name, "mode": mode,
        "font.family": TEXT_FONT,
        "radius": 12, "radius.lg": 16, "window.radius": 12, "shadow": false,
        "colors": {
            "background": h(s.surface),
            "foreground": h(s.on_surface),
            "border": h(s.outline_variant),
            "input.border": h(s.outline),
            "ring": h(s.primary),
            "caret": h(s.primary),
            "selection.background": ha(s.primary, 0x40),
            "primary.background": h(s.primary),
            "primary.foreground": h(s.on_primary),
            "primary.hover.background": ha(s.primary, 0xE6),
            "primary.active.background": ha(s.primary, 0xCC),
            "secondary.background": h(s.secondary_container),
            "secondary.foreground": h(s.on_secondary_container),
            "secondary.hover.background": ha(s.secondary_container, 0xE6),
            "secondary.active.background": ha(s.secondary_container, 0xCC),
            "accent.background": h(s.surface_container_high),
            "accent.foreground": h(s.on_surface),
            "muted.background": h(s.surface_container_high),
            "muted.foreground": h(s.on_surface_variant),
            "popover.background": h(s.surface_container),
            "popover.foreground": h(s.on_surface),
            "title_bar.background": h(s.surface_container),
            "title_bar.border": h(s.surface_container),
            "window.border": h(s.outline_variant),
            "slider.background": h(s.primary),
            "slider.thumb.background": h(s.primary),
            "progress.bar.background": h(s.primary),
            "switch.background": h(s.surface_container_highest),
            "scrollbar.background": "#00000000",
            "scrollbar.thumb.background": ha(s.on_surface_variant, 0x80),
            "scrollbar.thumb.hover.background": h(s.on_surface_variant),
            "list.background": h(s.surface),
            "list.hover.background": h(s.surface_container_high),
            "list.active.background": h(s.secondary_container),
            "list.active.border": h(s.secondary_container),
            "danger.background": h(s.error),
            "danger.foreground": h(s.on_error),
        }
    });
    serde_json::from_value(json).expect("built-in theme matches the theme schema")
}

/// Generate the scheme for `source` (0xRRGGBB) in `style` and apply it everywhere.
pub fn set_source(source: u32, style: ColorStyle, choice: ThemeChoice, window: Option<&Window>, cx: &mut App) {
    let black = choice == ThemeChoice::Black;
    let unchanged =
        cx.try_global::<State>().is_some_and(|s| s.source == source && s.style == style && s.black == black);
    if !unchanged {
        use material_colors::dynamic_color::Variant;
        let variant = match style {
            ColorStyle::Tonal => Variant::TonalSpot,
            ColorStyle::Vibrant => Variant::Vibrant,
            ColorStyle::Expressive => Variant::Expressive,
            ColorStyle::Faithful => Variant::Fidelity,
            ColorStyle::Mono => Variant::Monochrome,
        };
        let theme = ThemeBuilder::with_source(Rgb::from_u32(source)).variant(variant).build();
        let (light, mut dark) = (theme.schemes.light, theme.schemes.dark);
        if style == ColorStyle::Faithful {
            // Material lightens a dark theme's accent to a pastel, which turns
            // a cover's red into salmon. Faithful keeps the colour itself:
            // same hue, as strong as it comes, light enough to read on dark.
            use material_colors::hct::Hct;
            let from = Hct::new(Rgb::from_u32(source));
            if from.get_chroma() >= 40. {
                dark.primary = Hct::from(from.get_hue(), from.get_chroma().max(80.), 58.).into();
                dark.on_primary = Hct::from(from.get_hue(), 30., 6.).into();
            }
        }
        if black {
            // True black behind everything; raised surfaces stay barely lifted.
            dark.surface = Rgb::new(0, 0, 0);
            dark.surface_container = Rgb::new(0, 0, 0);
            dark.surface_container_low = Rgb::new(12, 12, 12);
            dark.surface_container_high = Rgb::new(22, 22, 22);
            dark.surface_container_highest = Rgb::new(30, 30, 30);
        }
        match cx.try_global::<State>().map(|s| s.shown) {
            // Something is already on screen: fade from it to the new colours.
            Some(shown) => {
                let state = cx.global_mut::<State>();
                (state.source, state.style, state.black) = (source, style, black);
                state.fade = Some((shown, (light, dark), std::time::Instant::now()));
                cx.refresh_windows();
            }
            // First colours of the session: nothing to fade from.
            None => {
                cx.set_global(State {
                    source,
                    style,
                    black,
                    shown: (light, dark),
                    fade: None,
                    light: Palette::from(&light),
                    dark: Palette::from(&dark),
                });
                show(light, dark, cx);
            }
        }
    }
    apply_mode(choice, window, cx);
}

/// Apply the Theme setting: follow the system, or force light or dark.
/// Also reloads the scheme set by `set_source`.
pub fn apply_mode(choice: ThemeChoice, window: Option<&Window>, cx: &mut App) {
    let mode = match choice {
        ThemeChoice::Light => ThemeMode::Light,
        ThemeChoice::Dark | ThemeChoice::Black => ThemeMode::Dark,
        ThemeChoice::System => {
            let appearance = window.map(|w| w.appearance()).unwrap_or_else(|| cx.window_appearance());
            appearance.into()
        }
    };
    Theme::change(mode, None, cx);
}

/// The colour of an image file to build a theme from, as 0xRRGGBB. Blocking.
pub fn source_from_image(path: &Path) -> Option<u32> {
    let image = image::ImageReader::open(path).ok()?.with_guessed_format().ok()?.decode().ok()?;
    let pixels: Vec<Rgb> = image
        .resize(128, 128, image::imageops::FilterType::Nearest)
        .into_rgb8()
        .pixels()
        .map(|p| Rgb::new(p.0[0], p.0[1], p.0[2]))
        .collect();
    source_from_pixels(&pixels).map(hex)
}

/// The usual pick is the colour that fills much of the picture. A cover
/// that is mostly black, white or grey has no such colour, though its small
/// accent (red lettering on black, say) is what gives it its look. So when
/// the usual pick comes out grey, the vivid pixels alone decide.
fn source_from_pixels(pixels: &[Rgb]) -> Option<Rgb> {
    use material_colors::hct::Hct;
    if pixels.is_empty() {
        return None;
    }
    let usual = material_colors::image::extract_color(pixels);
    let is_vivid = |c: &Rgb| {
        let hct = Hct::new(*c);
        hct.get_chroma() >= 36. && (12.0..=92.).contains(&hct.get_tone())
    };
    if Hct::new(usual).get_chroma() >= 20. {
        return Some(usual);
    }
    let vivid: Vec<Rgb> = pixels.iter().filter(|c| is_vivid(c)).copied().collect();
    // A handful of stray pixels is noise, not an accent.
    if vivid.len() * 400 < pixels.len() {
        return Some(usual);
    }
    Some(material_colors::image::extract_color(&vivid))
}

/// Placeholder album art: a tonal gradient from a hue (0.0..1.0).
pub fn art(hue: f32, size: Pixels, radius: Pixels) -> Div {
    div()
        .flex_none()
        .size(size)
        .rounded(radius)
        .bg(linear_gradient(
            135.,
            linear_color_stop(hsla(hue, 0.45, 0.52, 1.), 0.),
            linear_color_stop(hsla((hue + 0.08) % 1., 0.50, 0.30, 1.), 1.),
        ))
}

#[cfg(test)]
mod source_tests {
    // Not `super::*`: that brings in GPUI's own `test` attribute.
    use super::{Rgb, source_from_pixels};
    use material_colors::hct::Hct;

    #[test]
    fn a_small_vivid_accent_colours_a_grey_cover() {
        // Black with 2% red lettering.
        let mut pixels = vec![Rgb::new(8, 8, 8); 4900];
        pixels.extend(vec![Rgb::new(225, 20, 30); 100]);
        let hct = Hct::new(source_from_pixels(&pixels).unwrap());
        assert!(hct.get_chroma() > 40., "chroma {}", hct.get_chroma());
        assert!(hct.get_hue() < 40. || hct.get_hue() > 340., "hue {}", hct.get_hue());
    }

    #[test]
    fn a_colourful_cover_keeps_its_main_colour() {
        // Mostly blue with a little red: blue stays.
        let mut pixels = vec![Rgb::new(30, 90, 200); 4900];
        pixels.extend(vec![Rgb::new(225, 20, 30); 100]);
        let hue = Hct::new(source_from_pixels(&pixels).unwrap()).get_hue();
        assert!((230.0..300.).contains(&hue), "hue {hue}");
    }

    #[test]
    fn a_few_stray_pixels_are_not_an_accent() {
        let mut pixels = vec![Rgb::new(120, 120, 120); 5000];
        pixels.extend(vec![Rgb::new(225, 20, 30); 3]);
        // Whatever a plain grey cover gets, three red pixels don't make it red.
        let hue = Hct::new(source_from_pixels(&pixels).unwrap()).get_hue();
        assert!((40.0..340.).contains(&hue), "hue {hue}");
    }
}
