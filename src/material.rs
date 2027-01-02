//! Material 3 colour. The scheme is generated from a source colour: the
//! playing album's cover when "Colour from cover art" is on, otherwise the
//! baseline purple. Light/dark follows the Theme setting.

use std::path::Path;
use std::rc::Rc;

use gpui_kit::component::{Theme, ThemeConfig, ThemeMode};
use gpui_kit::*;
pub use material_colors::color::Rgb;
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

/// Shades of a picture that are one colour, shown by the strongest of them.
struct Group {
    colour: Rgb,
    /// Where it sits: across the colour wheel, and how light it is.
    place: [f64; 3],
    chroma: f64,
    /// How much of the picture it fills, 0..=1.
    share: f64,
}

impl Group {
    /// What catches the eye: a lot of the picture, or vivid.
    fn weight(&self) -> f64 {
        self.share * (self.chroma + 6.)
    }

    fn apart(&self, other: &Group) -> f64 {
        self.place.iter().zip(other.place).map(|(a, b)| (a - b).powi(2)).sum::<f64>().sqrt()
    }

    fn is_grey(&self) -> bool {
        self.chroma < GREY
    }

    /// How well it stands for the whole picture. A vivid part says more about
    /// it than a large dull one, and what is almost black is hardly seen as a
    /// colour.
    fn stands_out(&self) -> f64 {
        let seen = (self.place[2] / TONE / 40.).clamp(0.3, 1.);
        self.share.sqrt() * self.chroma * seen
    }
}

// Skin and beige are muted, but they are colours.
const GREY: f64 = 10.;
/// Lighter or darker makes less of a difference than another hue.
const TONE: f64 = 0.7;

/// The main colours of a picture, at most five that are clearly different.
/// Shades of one colour count once. Greys only count when there is little else.
fn main_colours(pixels: &[Rgb]) -> Vec<Group> {
    use material_colors::hct::Hct;
    use material_colors::quantize::{Quantizer as _, QuantizerCelebi};
    const MOST: usize = 5;
    // Darker than this, no one sees a colour.
    const BLACK: f64 = 12.;
    // Closer than this, two shades are one colour.
    const ALIKE: f64 = 22.;
    let mut shades: Vec<Group> = QuantizerCelebi::quantize(pixels, 128)
        .color_to_count
        .into_iter()
        .filter_map(|(colour, count)| {
            let hct = Hct::new(colour);
            let (hue, chroma, tone) = (hct.get_hue().to_radians(), hct.get_chroma(), hct.get_tone());
            let place = [chroma * hue.cos(), chroma * hue.sin(), tone * TONE];
            (tone >= BLACK).then(|| Group { colour, place, chroma, share: count as f64 / pixels.len() as f64 })
        })
        .collect();
    shades.sort_by(|a, b| b.weight().total_cmp(&a.weight()));
    let mut groups: Vec<Group> = Vec::new();
    for shade in shades {
        let nearest = groups
            .iter_mut()
            // A grey must not swallow the muted colours next to it.
            .filter(|g| g.is_grey() == shade.is_grey())
            .min_by(|a, b| a.apart(&shade).total_cmp(&b.apart(&shade)));
        match nearest {
            Some(group) if group.apart(&shade) < ALIKE => group.share += shade.share,
            _ => groups.push(shade),
        }
    }
    // Stray pixels are noise; a vivid detail shows sooner than a dull one.
    // On an almost black cover, a little lettering is all there is.
    groups.sort_by(|a, b| b.weight().total_cmp(&a.weight()));
    let counts = |g: &Group| g.share >= if g.chroma >= 30. { 0.01 } else { 0.03 };
    if groups.iter().any(counts) {
        groups.retain(counts);
    } else {
        groups.truncate(1);
    }
    let (mut greys, mut groups): (Vec<Group>, Vec<Group>) = groups.into_iter().partition(Group::is_grey);
    greys.sort_by(|a, b| b.share.total_cmp(&a.share));
    greys.truncate(match groups.len() {
        0 => MOST,
        1 => 1,
        _ => 0,
    });
    // The strongest first, then whichever adds most to those already picked:
    // a third red matters less than the only blue.
    let mut top: Vec<Group> = Vec::new();
    while top.len() < MOST && !groups.is_empty() {
        let adds = |g: &Group| {
            let nearest = top.iter().map(|t| t.apart(g)).fold(60., f64::min);
            g.weight() * nearest
        };
        let best = (0..groups.len()).max_by(|&a, &b| adds(&groups[a]).total_cmp(&adds(&groups[b])));
        top.extend(best.map(|i| groups.swap_remove(i)));
    }
    top.extend(greys);
    top
}

fn top_colours(pixels: &[Rgb]) -> Vec<Rgb> {
    let found: Vec<Rgb> = main_colours(pixels).iter().map(|group| group.colour).collect();
    if found.is_empty() { vec![Rgb::new(128, 128, 128)] } else { found }
}

/// What the visualiser flows through when there is no cover to take colours
/// from: the theme's colour and its neighbours on the colour wheel.
pub fn theme_colours(primary: Hsla) -> Vec<Rgb> {
    [-50. / 360., 0., 50. / 360.].map(|turn| to_rgb(Hsla { h: (primary.h + turn).rem_euclid(1.), ..primary })).to_vec()
}

fn to_rgb(colour: Hsla) -> Rgb {
    let c = Rgba::from(colour);
    let channel = |v: f32| (v.clamp(0., 1.) * 255.).round() as u8;
    Rgb::new(channel(c.r), channel(c.g), channel(c.b))
}

/// A cover's colour, to draw with on a dark or a light theme.
pub fn as_seen(colour: Rgb, dark: bool) -> Hsla {
    rgb(hex(Rgb::from(readable(colour, dark)))).into()
}

/// Lightened if it is too dark for a dark theme, darkened if it is too light
/// for a light one. Otherwise left alone.
fn readable(colour: Rgb, dark: bool) -> material_colors::hct::Hct {
    let (darkest, lightest) = tones(dark);
    let c = material_colors::hct::Hct::new(colour);
    material_colors::hct::Hct::from(c.get_hue(), c.get_chroma(), c.get_tone().clamp(darkest, lightest))
}

/// How dark and how light a cover's colours may be drawn.
fn tones(dark: bool) -> (f64, f64) {
    if dark { (56., 92.) } else { (28., 55.) }
}

/// A loop of colours that passes through each of `colours` and comes back to
/// the first. Neighbours blend straight into each other, so nothing shows that
/// isn't in `colours`. Dark ones are lightened to show on a dark theme, and
/// light ones darkened on a light theme.
pub fn flow_through(colours: &[Rgb], dark: bool) -> Vec<Hsla> {
    use material_colors::color::Lab;
    use material_colors::hct::Hct;
    const STEPS: usize = 256;
    let (darkest, lightest) = tones(dark);
    let mut stops: Vec<Hct> = colours.iter().map(|c| readable(*c, dark)).collect();
    // Around the colour wheel, so that each blends into a near one.
    stops.sort_by(|a, b| a.get_hue().total_cmp(&b.get_hue()));
    if let [only] = stops[..] {
        // One colour moves between a darker and a lighter shade of itself.
        let away = if only.get_tone() > (darkest + lightest) / 2. { -24. } else { 24. };
        stops.push(Hct::from(only.get_hue(), only.get_chroma(), only.get_tone() + away));
    }
    let stops: Vec<Lab> = stops.into_iter().map(|c| Lab::from(Rgb::from(c))).collect();
    if stops.is_empty() {
        return Vec::new();
    }
    (0..STEPS)
        .map(|i| {
            let place = i as f64 / STEPS as f64 * stops.len() as f64;
            let (a, b) = (stops[place as usize], stops[(place as usize + 1) % stops.len()]);
            // Lingers on each colour and passes quickly between them.
            let t = place.fract();
            let t = t * t * (3. - 2. * t);
            let mix = |a: f64, b: f64| a + (b - a) * t;
            rgb(hex(Rgb::from(Lab { l: mix(a.l, b.l), a: mix(a.a, b.a), b: mix(a.b, b.b) }))).into()
        })
        .collect()
}

/// The visualiser's colours. New ones fade in over the old.
pub struct Flow {
    from: Vec<Hsla>,
    to: Vec<Hsla>,
    shown: Rc<[Hsla]>,
    /// How much of the fade is done, 0..=1.
    done: f32,
}

impl Default for Flow {
    fn default() -> Self {
        Self { from: Vec::new(), to: Vec::new(), shown: Rc::from([]), done: 1. }
    }
}

impl Flow {
    /// Change to `colours`, which are as many as before.
    pub fn aim(&mut self, colours: Vec<Hsla>) {
        if self.shown.is_empty() {
            self.shown = colours.clone().into();
        } else {
            self.done = 0.;
        }
        self.from = self.shown.to_vec();
        self.to = colours;
    }

    /// Move the fade on by `passed`.
    pub fn step(&mut self, passed: std::time::Duration) {
        const TAKES: f32 = 1.2;
        if self.done >= 1. {
            return;
        }
        self.done = (self.done + passed.as_secs_f32() / TAKES).min(1.);
        let t = self.done * self.done * (3. - 2. * self.done);
        self.shown = self.from.iter().zip(&self.to).map(|(a, b)| between(*a, *b, t)).collect();
    }

    /// Whether new colours are still coming in.
    pub fn fading(&self) -> bool {
        self.done < 1.
    }

    pub fn shown(&self) -> &Rc<[Hsla]> {
        &self.shown
    }
}

/// The colour `t` (0..=1) of the way from `a` to `b`.
fn between(a: Hsla, b: Hsla, t: f32) -> Hsla {
    let (a, b) = (Rgba::from(a), Rgba::from(b));
    let mix = |a: f32, b: f32| a + (b - a) * t;
    Rgba { r: mix(a.r, b.r), g: mix(a.g, b.g), b: mix(a.b, b.b), a: mix(a.a, b.a) }.into()
}

/// The colour `at` turns along `colours`, which join up end to end.
pub fn colour_along(colours: &[Hsla], at: f32) -> Hsla {
    let place = at.rem_euclid(1.) * colours.len() as f32;
    let step = place as usize;
    between(colours[step % colours.len()], colours[(step + 1) % colours.len()], place.fract())
}

fn hex(c: Rgb) -> u32 {
    (c.red as u32) << 16 | (c.green as u32) << 8 | c.blue as u32
}

type Scheme = material_colors::scheme::Scheme;

struct State {
    source: Source,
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

/// Where the colour of the app comes from, as 0xRRGGBB.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Source {
    /// Chosen in the settings.
    Palette(u32),
    /// Taken from a cover.
    Cover(u32),
}

/// The light and the dark scheme of a colour.
fn schemes(source: Source, style: ColorStyle) -> (Scheme, Scheme) {
    use material_colors::dynamic_color::Variant;
    use material_colors::hct::Hct;
    let (Source::Palette(colour) | Source::Cover(colour)) = source;
    let from = Hct::new(Rgb::from_u32(colour));
    let covers = matches!(source, Source::Cover(_));
    let variant = match style {
        // Any hue Material gave to a grey would be made up.
        _ if covers && from.get_chroma() < GREY => Variant::Monochrome,
        ColorStyle::Tonal => Variant::TonalSpot,
        ColorStyle::Vibrant => Variant::Vibrant,
        ColorStyle::Expressive => Variant::Expressive,
        ColorStyle::Faithful => Variant::Fidelity,
        ColorStyle::Mono => Variant::Monochrome,
    };
    let theme = ThemeBuilder::with_source(Rgb::from_u32(colour)).variant(variant).build();
    let (mut light, mut dark) = (theme.schemes.light, theme.schemes.dark);
    let strong = from.get_chroma() >= 40.;
    match style {
        _ if variant == Variant::Monochrome => {}
        // Material lightens a dark theme's accent to a pastel, which turns
        // a cover's red into salmon. Faithful keeps the colour itself:
        // same hue, as strong as it comes, light enough to read on dark.
        ColorStyle::Faithful if strong => {
            dark.primary = Hct::from(from.get_hue(), from.get_chroma().max(80.), 58.).into();
            dark.on_primary = Hct::from(from.get_hue(), 30., 6.).into();
        }
        // Nor is the pastel the cover's own: it is the same for all covers of
        // about that hue. So the accent is as strong as it is there, like the
        // seek bar beside it, and with Vibrant stronger.
        ColorStyle::Tonal | ColorStyle::Vibrant if covers => {
            let (hue, chroma) = (from.get_hue(), from.get_chroma());
            let chroma = if style == ColorStyle::Vibrant { (chroma * 1.5).max(64.) } else { chroma.max(28.) };
            let (darkest, lightest) = tones(true);
            dark.primary = Hct::from(hue, chroma, from.get_tone().clamp(darkest + 8., lightest - 8.)).into();
            dark.on_primary = Hct::from(hue, chroma.min(30.), 8.).into();
            let (darkest, lightest) = tones(false);
            light.primary = Hct::from(hue, chroma, from.get_tone().clamp(darkest, lightest - 8.)).into();
            light.on_primary = Rgb::new(255, 255, 255);
        }
        _ => {}
    }
    (light, dark)
}

/// Generate the scheme for `source` in `style` and apply it everywhere.
pub fn set_source(source: Source, style: ColorStyle, choice: ThemeChoice, window: Option<&Window>, cx: &mut App) {
    let black = choice == ThemeChoice::Black;
    let unchanged =
        cx.try_global::<State>().is_some_and(|s| s.source == source && s.style == style && s.black == black);
    if !unchanged {
        let (light, mut dark) = schemes(source, style);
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

/// The colour of an image file to build a theme from, as 0xRRGGBB, and the
/// image's main colours. Blocking.
pub fn colours_from_image(path: &Path) -> Option<(u32, Vec<Rgb>)> {
    let image = image::ImageReader::open(path).ok()?.with_guessed_format().ok()?.decode().ok()?;
    let pixels: Vec<Rgb> = image
        .resize(128, 128, image::imageops::FilterType::Nearest)
        .into_rgb8()
        .pixels()
        .map(|p| Rgb::new(p.0[0], p.0[1], p.0[2]))
        .collect();
    Some((hex(source_from_pixels(&pixels)?), top_colours(&pixels)))
}

/// The one of a picture's main colours that stands for it. A picture in black
/// and white has none, and gets a grey: what Material picks for it is a blue
/// of its own that is nowhere to be seen.
fn source_from_pixels(pixels: &[Rgb]) -> Option<Rgb> {
    if pixels.is_empty() {
        return None;
    }
    let all = main_colours(pixels);
    let colours = all.iter().filter(|group| !group.is_grey());
    let best = colours.max_by(|a, b| a.stands_out().total_cmp(&b.stands_out())).or(all.first());
    Some(best.map_or(Rgb::new(128, 128, 128), |group| group.colour))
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
    use super::{ColorStyle, Rgb, Source, schemes, source_from_pixels};
    use material_colors::dynamic_color::Variant;
    use material_colors::hct::Hct;
    use material_colors::theme::ThemeBuilder;

    /// How well `a` is read on `b`: 4.5 is enough for text.
    fn contrast(a: Rgb, b: Rgb) -> f64 {
        let bright = |c: Rgb| {
            let part = |v: u8| {
                let v = v as f64 / 255.;
                if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
            };
            0.2126 * part(c.red) + 0.7152 * part(c.green) + 0.0722 * part(c.blue)
        };
        let (a, b) = (bright(a), bright(b));
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }

    #[test]
    fn a_vivid_part_stands_for_a_dark_cover() {
        // Night blue for the most part, which is hardly seen, and red lights.
        let mut pixels = vec![Rgb::new(12, 38, 90); 4000];
        pixels.extend(vec![Rgb::new(199, 17, 63); 400]);
        let hct = Hct::new(source_from_pixels(&pixels).unwrap());
        assert!(hct.get_hue() < 40. || hct.get_hue() > 340., "hue {}", hct.get_hue());
    }

    #[test]
    fn a_cover_in_greys_gets_no_colour_that_is_not_on_it() {
        let mut pixels = vec![Rgb::new(3, 3, 3); 4000];
        pixels.extend(vec![Rgb::new(235, 235, 235); 900]);
        let found = source_from_pixels(&pixels).unwrap();
        assert!(Hct::new(found).get_chroma() < 10., "{found:?}");
        for style in [ColorStyle::Tonal, ColorStyle::Vibrant, ColorStyle::Expressive, ColorStyle::Faithful] {
            let (light, dark) = schemes(Source::Cover(super::hex(found)), style);
            for colour in [light.primary, dark.primary, dark.secondary_container, dark.surface] {
                assert!(Hct::new(colour).get_chroma() < 8., "{style:?}: {colour:?}");
            }
        }
    }

    #[test]
    fn a_covers_theme_has_the_covers_colour_and_can_be_read() {
        // Of many hues, dark and light, dull and vivid.
        for colour in [0x0C265A, 0xC7113F, 0x1CCC9A, 0x19614D, 0x7C5185, 0xDCB93E, 0x5A7DA5, 0xE9AD9E, 0xCDDDB9, 0xFCFCBB, 0x2D2B5A] {
            let own = Hct::new(Rgb::from_u32(colour));
            for style in [ColorStyle::Tonal, ColorStyle::Vibrant] {
                let (light, dark) = schemes(Source::Cover(colour), style);
                for scheme in [light, dark] {
                    let apart = (Hct::new(scheme.primary).get_hue() - own.get_hue()).abs();
                    assert!(apart.min(360. - apart) < 12., "{colour:06x} {style:?}: {:?}", scheme.primary);
                    assert!(contrast(scheme.primary, scheme.on_primary) >= 4.5, "{colour:06x} {style:?}: a button's words");
                    assert!(contrast(scheme.primary, scheme.surface) >= 3., "{colour:06x} {style:?}: on the page");
                }
            }
        }
        // As strong as on the cover, where Material makes every one of them a pastel.
        let (_, dark) = schemes(Source::Cover(0xC7113F), ColorStyle::Tonal);
        assert!(Hct::new(dark.primary).get_chroma() > 55., "{:?}", dark.primary);
    }

    #[test]
    fn a_chosen_palette_looks_as_it_did() {
        for (_, colour) in super::PALETTES {
            let material = ThemeBuilder::with_source(Rgb::from_u32(colour)).variant(Variant::TonalSpot).build().schemes;
            let (light, dark) = schemes(Source::Palette(colour), ColorStyle::Tonal);
            assert_eq!((light.primary, dark.primary), (material.light.primary, material.dark.primary));
        }
    }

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

#[cfg(test)]
mod flow_tests {
    // Not `super::*`: that brings in GPUI's own `test` attribute.
    use super::{Flow, Hsla, Rgb, Rgba, as_seen, colour_along, flow_through, rgb, theme_colours, top_colours};
    use material_colors::hct::Hct;

    const CYAN: u32 = 0x18A8D8;
    const BROWN: u32 = 0x8A4B32;
    const RED: u32 = 0xD02030;

    /// A picture made of so many pixels of each colour.
    fn picture(parts: &[(u32, usize)]) -> Vec<Rgb> {
        parts.iter().flat_map(|&(colour, count)| vec![Rgb::from_u32(colour); count]).collect()
    }

    fn hct(colour: Hsla) -> Hct {
        let c = Rgba::from(colour);
        Hct::new(Rgb::new((c.r * 255.).round() as u8, (c.g * 255.).round() as u8, (c.b * 255.).round() as u8))
    }

    /// Whether two hues are within `degrees` of each other.
    fn near(a: f64, b: f64, degrees: f64) -> bool {
        let apart = (a - b).rem_euclid(360.);
        apart.min(360. - apart) <= degrees
    }

    fn hue(colour: u32) -> f64 {
        Hct::new(Rgb::from_u32(colour)).get_hue()
    }

    /// How far apart two colours are, 0..=1, in the channel that differs most.
    fn apart(a: Hsla, b: Hsla) -> f32 {
        let (a, b) = (Rgba::from(a), Rgba::from(b));
        (a.r - b.r).abs().max((a.g - b.g).abs()).max((a.b - b.b).abs())
    }

    #[test]
    fn finds_the_main_colours_of_a_cover() {
        let top = top_colours(&picture(&[(0x050508, 6000), (CYAN, 2500), (BROWN, 1200), (RED, 600)]));
        for colour in [CYAN, BROWN, RED] {
            assert!(top.iter().any(|c| near(Hct::new(*c).get_hue(), hue(colour), 12.)), "{colour:06x} missing from {top:?}");
        }
        assert_eq!(top.len(), 3, "black can't be seen, so it isn't one of them: {top:?}");
    }

    #[test]
    fn a_covers_colour_is_drawn_as_it_is() {
        // Easy to see on black, so nothing about it changes.
        assert!(apart(as_seen(Rgb::from_u32(CYAN), true), rgb(CYAN).into()) < 0.02);
        // Too dark there: lighter, but still the same colour.
        let brown = hct(as_seen(Rgb::from_u32(BROWN), true));
        assert!(near(brown.get_hue(), hue(BROWN), 6.), "{brown:?}");
        assert!(brown.get_tone() >= 55., "{brown:?}");
        // And the other way around on white.
        let cyan = hct(as_seen(Rgb::from_u32(CYAN), false));
        assert!(near(cyan.get_hue(), hue(CYAN), 6.) && cyan.get_tone() <= 56., "{cyan:?}");
    }

    #[test]
    fn shades_of_one_colour_count_once() {
        let top = top_colours(&picture(&[(0x18A8D8, 3000), (0x149CCB, 2000), (0x22B2E0, 2000), (RED, 1500)]));
        assert_eq!(top.len(), 2, "{top:?}");
    }

    #[test]
    fn muted_browns_and_skin_tones_count_beside_a_vivid_colour() {
        // Shades from a drawn cover: two girls with brown hair and beige vests
        // before a cyan glow. Most of it is muted, and much is black or white.
        let top = top_colours(&picture(&[
            (0xEAC7BB, 480), (0xD7C3BC, 470), (0xE9CBC1, 470), (0x050202, 1400), (0xEBEBEC, 700), (0x7A7280, 230),
            (0xA57461, 310), (0xBD7C75, 280), (0x76473D, 140), (0x9F8B87, 160), (0x199ECB, 400), (0xB1C2CF, 210),
        ]));
        let tones: Vec<Hct> = top.iter().map(|c| Hct::new(*c)).collect();
        assert!(tones.iter().any(|c| near(c.get_hue(), hue(0x199ECB), 10.)), "the glow: {top:?}");
        assert!(tones.iter().any(|c| near(c.get_hue(), 35., 15.) && c.get_chroma() > 18.), "the hair: {top:?}");
        assert!(tones.iter().any(|c| near(c.get_hue(), 40., 10.) && c.get_tone() > 75.), "the skin: {top:?}");
    }

    #[test]
    fn a_few_stray_pixels_are_not_a_main_colour() {
        let top = top_colours(&picture(&[(CYAN, 9990), (RED, 10)]));
        assert_eq!(top.len(), 1, "{top:?}");
    }

    #[test]
    fn an_almost_black_cover_still_has_a_colour() {
        // White lettering, too little of it to count beside other colours.
        let top = top_colours(&picture(&[(0x030305, 9900), (0xE8E8EA, 100)]));
        assert_eq!(top.len(), 1, "{top:?}");
        assert!(Hct::new(top[0]).get_tone() > 80., "{top:?}");
        // And nothing but black is shown in greys, not in colours of its own.
        let top = top_colours(&picture(&[(0x030303, 10000)]));
        assert!(!top.is_empty());
        assert!(flow_through(&top, true).iter().all(|c| hct(*c).get_chroma() < 6.));
    }

    #[test]
    fn only_the_covers_own_colours_flow() {
        let colours = flow_through(&[Rgb::from_u32(CYAN), Rgb::from_u32(BROWN)], true);
        for colour in &colours {
            let shown = hct(*colour);
            // Between two colours the blend may pass through a dull grey, never through a third colour.
            let own = [CYAN, BROWN].iter().any(|c| near(shown.get_hue(), hue(*c), 30.));
            assert!(own || shown.get_chroma() < 22., "{:?} is not on the cover", Rgba::from(*colour));
        }
        for own in [CYAN, BROWN] {
            assert!(colours.iter().any(|c| near(hct(*c).get_hue(), hue(own), 8.)), "{own:06x} is never shown");
        }
    }

    #[test]
    fn dark_and_light_colours_stay_visible() {
        let cover = [Rgb::from_u32(0x102A60), Rgb::from_u32(0xF4F0C0), Rgb::from_u32(0x400808)];
        assert!(flow_through(&cover, true).iter().all(|c| hct(*c).get_tone() > 45.), "on a dark theme");
        assert!(flow_through(&cover, false).iter().all(|c| hct(*c).get_tone() < 62.), "on a light theme");
    }

    #[test]
    fn one_colour_still_moves() {
        let colours = flow_through(&[Rgb::from_u32(CYAN)], true);
        let most = colours.iter().map(|c| apart(*c, colours[0])).fold(0f32, f32::max);
        assert!(most > 0.12, "only {most}");
        assert!(colours.iter().all(|c| near(hct(*c).get_hue(), hue(CYAN), 15.)));
    }

    #[test]
    fn the_flow_has_no_seam() {
        for cover in [vec![CYAN, BROWN, RED], vec![0xFFFFFF, 0xD00000], vec![CYAN]] {
            let cover: Vec<Rgb> = cover.into_iter().map(Rgb::from_u32).collect();
            let colours = flow_through(&cover, true);
            for (i, colour) in colours.iter().enumerate() {
                assert!(apart(*colour, colours[(i + 1) % colours.len()]) < 0.04, "{cover:?}: a jump after {i}");
            }
        }
    }

    #[test]
    fn a_black_and_white_cover_flows_in_greys() {
        let top = top_colours(&picture(&[(0x080808, 5000), (0xF0F0F0, 3000), (0x808080, 2000)]));
        assert!(!top.is_empty());
        assert!(flow_through(&top, true).iter().all(|c| hct(*c).get_chroma() < 6.));
    }

    #[test]
    fn a_grey_theme_without_a_cover_stays_grey() {
        assert!(flow_through(&theme_colours(rgb(0xC6C6C6).into()), true).iter().all(|c| hct(*c).get_chroma() < 6.));
    }

    #[test]
    fn a_new_cover_fades_in() {
        use std::time::Duration;
        let (first, second): (Hsla, Hsla) = (rgb(0xFF0000).into(), rgb(0x0000FF).into());
        let mut flow = Flow::default();
        flow.aim(vec![first; 4]);
        flow.step(Duration::ZERO);
        assert!(apart(flow.shown()[0], first) < 0.01, "nothing to fade from yet");
        assert!(!flow.fading());
        flow.aim(vec![second; 4]);
        flow.step(Duration::from_millis(16));
        assert!(apart(flow.shown()[0], first) < 0.2, "it starts from the old colours");
        assert!(flow.fading(), "so it has to be drawn again");
        flow.step(Duration::from_secs(5));
        assert!(apart(flow.shown()[0], second) < 0.01, "and arrives at the new ones");
        assert!(!flow.fading(), "and can rest");
    }

    #[test]
    fn colours_blend_between_steps_and_wrap_around() {
        let (red, blue): (Hsla, Hsla) = (rgb(0xFF0000).into(), rgb(0x0000FF).into());
        let colours = [red, blue];
        assert!(apart(colour_along(&colours, 0.), red) < 0.01);
        assert!(apart(colour_along(&colours, 0.5), blue) < 0.01);
        assert!(apart(colour_along(&colours, 0.25), rgb(0x800080).into()) < 0.01, "half way there");
        assert!(apart(colour_along(&colours, 0.75), rgb(0x800080).into()) < 0.01, "and half way back");
        assert!(apart(colour_along(&colours, 3.5), blue) < 0.01, "after several turns");
    }
}
