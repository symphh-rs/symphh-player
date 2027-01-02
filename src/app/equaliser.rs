//! The Equaliser tab of the Settings page: ten sliders or bands that stand
//! anywhere, the curves that are kept, and an equaliser for each output.

use gpui_kit::component::input;
use symphh_engine::equaliser::{Band, GAIN, MOST, Shape};

use super::headphones::Finder;
use super::*;
use crate::equal::{self, Curve, Tuned};
use crate::graph::{self, Grasp, Touch};
use crate::outputs::{Heard, Place};
use crate::player::Effects;

/// What the pre-amp can be set to: profiles for headphones go a long way down.
const PREAMP: (f32, f32) = (-24., 12.);

/// How wide the chosen band's controls are, beside the curve.
const PANEL: f32 = 282.;

/// What the tab keeps from one frame to the next.
pub(super) struct Equaliser {
    grasp: Grasp,
    /// The chosen band, by its place among all.
    band: usize,
    /// The band that its controls show, to know when they have to be moved.
    shown: Option<(usize, Band)>,
    hz: Number,
    gain: Number,
    width: Number,
    /// Asking for a name to save the curve under.
    naming: bool,
    name: Entity<InputState>,
    /// The dialog that finds headphones, while it is open.
    pub finder: Option<Finder>,
    pub find: Entity<InputState>,
    /// Which output the sound goes to, where that can be known.
    pub place: Option<Place>,
}

/// A slider with a box above it that says its number and takes a typed one.
struct Number {
    slider: Entity<SliderState>,
    field: Entity<InputState>,
    /// What was last written into the box from here: anything else was typed.
    said: SharedString,
}

/// Which of a band's numbers.
#[derive(Clone, Copy)]
enum What {
    Hz,
    Gain,
    Width,
}

impl What {
    const ALL: [Self; 3] = [Self::Hz, Self::Gain, Self::Width];

    /// Where its slider stands. A wider peak and a steeper shelf are to the right.
    fn place(self, band: &Band) -> f32 {
        match (self, band.shape) {
            (Self::Hz, _) => equal::part_of(band.hz),
            (Self::Gain, _) => band.gain,
            (Self::Width, Shape::Peak) => 1. - band.q.log10(),
            (Self::Width, _) => 1. + band.q.log10(),
        }
    }

    /// The band with its slider there.
    fn put(self, band: Band, place: f32) -> Band {
        match (self, band.shape) {
            (Self::Hz, _) => Band { hz: equal::hz_at(place), ..band },
            (Self::Gain, _) => Band { gain: equal::tenth(place), ..band },
            (Self::Width, Shape::Peak) => Band { q: equal::q_of(1. - place), ..band },
            (Self::Width, _) => Band { q: equal::q_of(place - 1.), ..band },
        }
    }

    fn said(self, band: &Band) -> String {
        match self {
            Self::Hz => equal::said_hz(band.hz),
            Self::Gain => equal::said_db(band.gain),
            Self::Width => equal::said_width(band),
        }
    }

    /// The band with what was typed, if that can be understood.
    fn typed(self, band: Band, text: &str) -> Option<Band> {
        Some(match self {
            Self::Hz => Band { hz: equal::typed_hz(text)?, ..band },
            Self::Gain => Band { gain: equal::typed_db(text)?.clamp(GAIN.0, GAIN.1), ..band },
            Self::Width => Band { q: equal::typed_width(text, band.shape)?, ..band },
        })
    }
}

impl Equaliser {
    pub fn new(window: &mut Window, cx: &mut Context<Shell>) -> Self {
        let number = |range: (f32, f32), step: f32, cx: &mut Context<Shell>, window: &mut Window| Number {
            slider: cx.new(|_| SliderState::new().min(range.0).max(range.1).step(step)),
            field: cx.new(|cx| InputState::new(window, cx)),
            said: SharedString::default(),
        };
        Self {
            grasp: Grasp::default(),
            band: 0,
            shown: None,
            hz: number((0., 1.), 0.002, cx, window),
            gain: number(GAIN, 0.1, cx, window),
            // Tenfold with each whole step.
            width: number((0., 2.), 0.02, cx, window),
            naming: false,
            name: cx.new(|cx| InputState::new(window, cx).placeholder("Name of this curve")),
            finder: None,
            find: cx.new(|cx| InputState::new(window, cx).placeholder("Search headphones")),
            place: None,
        }
    }

    pub fn preamp_slider(preamp: f32, cx: &mut Context<Shell>) -> Entity<SliderState> {
        cx.new(|_| SliderState::new().min(PREAMP.0).max(PREAMP.1).step(0.5).default_value(preamp))
    }

    fn number(&mut self, what: What) -> &mut Number {
        match what {
            What::Hz => &mut self.hz,
            What::Gain => &mut self.gain,
            What::Width => &mut self.width,
        }
    }
}

impl Shell {
    /// Follow what is done to the tab's sliders and boxes.
    pub(super) fn watch_equaliser(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let mut watching = Vec::new();
        for what in What::ALL {
            let Number { slider, field, .. } = self.equaliser.number(what);
            let (slider, field) = (slider.clone(), field.clone());
            watching.push(cx.subscribe(&slider, move |this, _, event: &SliderEvent, cx| {
                let (place, done) = match event {
                    SliderEvent::Change(place) => (single(*place), false),
                    SliderEvent::Release(place) => (single(*place), true),
                };
                let n = this.chosen_band();
                if let Some(&band) = this.settings.playback.effects.bands.get(n) {
                    this.set_band(n, what.put(band, place), done, cx);
                }
            }));
            watching.push(cx.subscribe_in(&field, window, move |this, _, event: &InputEvent, window, cx| match event {
                InputEvent::PressEnter { .. } => {
                    this.take_typed(what, window, cx);
                    this.focus.focus(window, cx);
                }
                InputEvent::Blur => this.take_typed(what, window, cx),
                InputEvent::Focus => window.dispatch_action(Box::new(input::SelectAll), cx),
                InputEvent::Change => {}
            }));
        }
        watching.push(cx.subscribe_in(&self.equaliser.name.clone(), window, |this, _, event: &InputEvent, window, cx| {
            if matches!(event, InputEvent::PressEnter { .. }) {
                this.save_curve(window, cx);
            }
        }));
        watching.push(cx.subscribe_in(&self.equaliser.find.clone(), window, |this, _, event: &InputEvent, window, cx| {
            match event {
                InputEvent::Change => this.search_headphones(cx),
                InputEvent::PressEnter { .. } => this.pick_first_headphones(window, cx),
                InputEvent::Focus | InputEvent::Blur => {}
            }
        }));
        self._subscriptions.extend(watching);
    }

    fn chosen_band(&self) -> usize {
        self.equaliser.band.min(self.settings.playback.effects.bands.len().saturating_sub(1))
    }

    /// Take the number that was typed into a box. What cannot be understood
    /// is put back to what it was.
    fn take_typed(&mut self, what: What, window: &mut Window, cx: &mut Context<Self>) {
        let number = self.equaliser.number(what);
        let text = number.field.read(cx).value();
        if text == number.said {
            return;
        }
        let said = number.said.clone();
        number.field.update(cx, |field, cx| field.set_value(said, window, cx));
        // It was typed for the band that the boxes showed.
        let Some((n, _)) = self.equaliser.shown else { return };
        let band = self.settings.playback.effects.bands.get(n).copied();
        if let Some(to) = band.and_then(|band| what.typed(band, &text)) {
            self.set_band(n, to, true, cx);
        }
        cx.notify();
    }

    /// Take what is being typed, if anything is, and leave the boxes: they are
    /// about to show something else.
    fn leave_boxes(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        What::ALL.into_iter().for_each(|what| self.take_typed(what, window, cx));
        if self.typing_a_number(window, cx) {
            self.focus.focus(window, cx);
        }
    }

    /// The page is left, or another tab is opened.
    pub(super) fn leave_equaliser(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.leave_boxes(window, cx);
        if std::mem::take(&mut self.equaliser.naming) {
            self.focus.focus(window, cx);
        }
    }

    fn typing_a_number(&self, window: &Window, cx: &App) -> bool {
        let Equaliser { hz, gain, width, .. } = &self.equaliser;
        [hz, gain, width].iter().any(|number| number.field.read(cx).focus_handle(cx).is_focused(window))
    }

    /// Escape in one of this tab's fields: leave a box with the number it had,
    /// or the name unsaid. False when there was nothing of the kind.
    pub(super) fn leave_equaliser_field(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.typing_a_number(window, cx) {
            for what in What::ALL {
                let Number { field, said, .. } = self.equaliser.number(what);
                let said = said.clone();
                field.update(cx, |field, cx| field.set_value(said, window, cx));
            }
        } else if !std::mem::take(&mut self.equaliser.naming) {
            return false;
        }
        self.focus.focus(window, cx);
        cx.notify();
        true
    }

    /// A field passes Escape on to what it stands in, and the app's own
    /// shortcuts do not count in a field.
    fn escape_equaliser(&mut self, _: &input::Escape, window: &mut Window, cx: &mut Context<Self>) {
        self.leave_equaliser_field(window, cx);
    }

    /// Put the sliders and boxes where the settings are, whatever changed
    /// them: a curve that was picked, a profile, or another output. Asked
    /// before the page is drawn.
    pub(super) fn show_equaliser(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let effects = &self.settings.playback.effects;
        let singles = [(&self.preamp_slider, effects.preamp), (&self.balance_slider, effects.balance)];
        let tones = self.tone_sliders.iter().zip(Tone::ALL.map(|tone| tone.place(effects)));
        for (slider, value) in self.eq_sliders.iter().zip(effects.eq).chain(singles).chain(tones) {
            if single(slider.read(cx).value()) != value {
                slider.update(cx, |slider, cx| slider.set_value(value, window, cx));
            }
        }
        let n = self.chosen_band();
        let now = effects.bands.get(n).map(|band| (n, *band));
        if now == self.equaliser.shown {
            return;
        }
        self.equaliser.shown = now;
        let Some((_, band)) = now else { return };
        for what in What::ALL {
            let number = self.equaliser.number(what);
            number.said = what.said(&band).into();
            let (place, said) = (what.place(&band), number.said.clone());
            number.slider.update(cx, |slider, cx| slider.set_value(place, window, cx));
            number.field.update(cx, |field, cx| field.set_value(said, window, cx));
        }
    }

    /// `done`: it was let go, so it is time to save it.
    fn set_band(&mut self, n: usize, to: Band, done: bool, cx: &mut Context<Self>) {
        let effects = &mut self.settings.playback.effects;
        let Some(band) = effects.bands.get_mut(n) else { return };
        // Whoever moves a band wants to hear it.
        effects.eq_on |= *band != to;
        *band = to.tidied();
        self.playback_changed(done, cx);
    }

    fn choose_band(&mut self, n: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.leave_boxes(window, cx);
        self.equaliser.band = n;
        cx.notify();
    }

    fn add_band(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let bands = &mut self.settings.playback.effects.bands;
        if bands.len() >= MOST {
            return;
        }
        bands.push(Band::peak(equal::widest_gap(bands), 0., 1.));
        let n = bands.len() - 1;
        self.choose_band(n, window, cx);
        self.playback_changed(true, cx);
    }

    fn drop_band(&mut self, n: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.leave_boxes(window, cx);
        let bands = &mut self.settings.playback.effects.bands;
        if n >= bands.len() {
            return;
        }
        let gone = bands.remove(n);
        self.equaliser.band = equal::closest(bands, gone.hz);
        self.playback_changed(true, cx);
    }

    /// Bands that stand anywhere, or the ten fixed ones.
    fn free_bands(&mut self, free: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.leave_boxes(window, cx);
        self.equaliser.naming = false;
        let effects = &mut self.settings.playback.effects;
        effects.parametric = free;
        if free && effects.bands.is_empty() {
            effects.bands = equal::first_bands();
        }
        self.playback_changed(true, cx);
    }

    /// Set the ten bands at once.
    fn set_eq(&mut self, gains: [f32; 10], cx: &mut Context<Self>) {
        let effects = &mut self.settings.playback.effects;
        // A curve is picked to be heard.
        effects.eq_on |= gains != [0.; 10];
        effects.eq = gains;
        self.playback_changed(true, cx);
    }

    pub(super) fn use_curve(&mut self, curve: &Curve, window: &mut Window, cx: &mut Context<Self>) {
        self.leave_boxes(window, cx);
        self.equaliser.naming = false;
        curve.set(&mut self.settings.playback.effects);
        self.playback_changed(true, cx);
    }

    fn save_curve(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let name = self.equaliser.name.read(cx).value().trim().to_string();
        if name.is_empty() {
            return;
        }
        self.keep_curve(Curve::of(name, &self.settings.playback.effects));
        self.equaliser.naming = false;
        self.focus.focus(window, cx);
        cx.notify();
    }

    pub(super) fn keep_curve(&mut self, curve: Curve) {
        equal::keep(&mut self.own.curves, curve);
        self.save_own();
    }

    pub(super) fn save_own(&mut self) {
        if self.files.leaves(kept::MORE_SETTINGS) {
            return;
        }
        if let Err(err) = self.own.save() {
            self.notice = Some(format!("Could not save settings: {err:#}"));
        }
    }

    // ---- An equaliser for each output

    /// The sound goes somewhere else, or headphones came out.
    pub(super) fn output_heard(&mut self, heard: Heard, window: &mut Window, cx: &mut Context<Self>) {
        if heard.unplugged && self.own.unplug_pauses {
            self.pause_at_once(window, cx);
        }
        let before = self.equaliser.place.replace(heard.now.clone());
        if self.own.each_output && before.as_ref().is_none_or(|before| before.key != heard.now.key) {
            let effects = &mut self.settings.playback.effects;
            if let Some(before) = before {
                equal::note(&mut self.own.tuned, Tuned::of(before.key, effects));
            }
            if let Some(tuned) = self.own.tuned.iter().find(|tuned| tuned.output == heard.now.key) {
                tuned.set(effects);
            }
            self.playback_changed(true, cx);
        }
        cx.notify();
    }

    /// Note how the sound is set for the output in use, if each has its own.
    pub(super) fn note_output(&mut self) {
        let Some(place) = self.equaliser.place.as_ref().filter(|_| self.own.each_output) else { return };
        let now = Tuned::of(place.key.clone(), &self.settings.playback.effects);
        if !self.own.tuned.contains(&now) {
            equal::note(&mut self.own.tuned, now);
            self.save_own();
        }
    }

    // ---- How it looks

    /// The Equaliser tab of Settings.
    pub(super) fn equaliser_settings(&self, p: Palette, cx: &mut Context<Self>) -> Vec<SettingsCard> {
        let effects = &self.settings.playback.effects;
        let free = effects.parametric;
        let control = h_flex()
            .flex_none()
            .gap_4()
            .items_center()
            .child(choices(
                "eq-kind",
                &[(false, "Graphic"), (true, "Parametric")],
                free,
                true,
                cx.listener(|this, free: &bool, window, cx| this.free_bands(*free, window, cx)),
            ))
            .child(Switch::new("eq-on").checked(effects.eq_on).accessibility_label("Equaliser").on_click(cx.listener(
                |this, on: &bool, _, cx| {
                    this.settings.playback.effects.eq_on = *on;
                    this.playback_changed(true, cx);
                },
            )));
        let equaliser = setting_row(
            "Equaliser",
            "Parametric puts bands at any frequency. Graphic has ten sliders at fixed ones.",
            control,
            p,
        )
        .also("graphic parametric bands bass treble frequency gain width q peak shelf curves presets save")
        .also(&EQ_PRESETS.map(|(name, _)| name).join(" "))
        .also(&self.own.curves.iter().map(|curve| curve.name.as_str()).collect::<Vec<_>>().join(" "))
        .below(self.curve_chips(p, cx))
        .below(if free { self.free_controls(p, cx) } else { self.ten_sliders(p) });

        let raises = equal::tenth_up(effects.raises());
        let lacks_room = raises + effects.preamp > 0.05;
        let preamp = setting_row(
            "Pre-amp",
            if lacks_room {
                format!("{}, which can distort. Make room for it here.", what_raises(effects, raises))
            } else {
                "The level before the equaliser, also when that is off. Low enough that what is raised cannot distort.".into()
            },
            h_flex()
                .flex_none()
                .gap_3()
                .items_center()
                .child(
                    pill("make-room")
                        .outline()
                        .when(!lacks_room, |button| button.icon(Icon::new(IconName::Check)))
                        .label("Make room")
                        .disabled(!lacks_room)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.settings.playback.effects.preamp = -raises;
                            this.playback_changed(true, cx);
                        })),
                )
                .child(div().w(px(64.)).text_sm().text_right().child(equal::said_db(effects.preamp)))
                .child(div().w(px(200.)).child(Slider::new(&self.preamp_slider).accessibility_label("Pre-amp"))),
            p,
        )
        .also("preamp make room level volume clipping distort");
        vec![
            SettingsCard::new("Equaliser", "Equaliser").child(equaliser).child(preamp),
            self.headphone_settings(p, cx),
        ]
    }

    /// The curves to pick from: the engine's, the person's own, and a way to
    /// keep what is set now.
    fn curve_chips(&self, p: Palette, cx: &mut Context<Self>) -> Div {
        let effects = &self.settings.playback.effects;
        let free = effects.parametric;
        let mut chips = Vec::new();
        for (n, (name, gains)) in EQ_PRESETS.iter().enumerate().filter(|_| !free) {
            let gains = *gains;
            chips.push(
                filter_chip(("eq-preset", n), name.to_string(), gains == effects.eq, p)
                    .on_click(cx.listener(move |this, _, _, cx| this.set_eq(gains, cx))),
            );
        }
        let own = self.own.curves.iter().enumerate().filter(|(_, curve)| curve.is_free() == free);
        for (n, curve) in own.clone() {
            let pick = curve.clone();
            chips.push(
                filter_chip(("eq-own", n), curve.name.clone(), curve.is_on(effects), p)
                    .on_click(cx.listener(move |this, _, window, cx| this.use_curve(&pick, window, cx))),
            );
        }
        if free {
            let flat = effects.bands.iter().all(|band| band.gain == 0.);
            chips.push(filter_chip("eq-flat", "Flat".into(), flat, p).on_click(cx.listener(|this, _, window, cx| {
                this.leave_boxes(window, cx);
                let effects = &mut this.settings.playback.effects;
                effects.bands.iter_mut().for_each(|band| band.gain = 0.);
                effects.preamp = 0.;
                this.playback_changed(true, cx);
            })));
        }
        // Of two alike it is the newer one that can be deleted.
        let on = own.rev().find(|(_, curve)| curve.is_on(effects)).map(|(_, curve)| curve.clone());
        let row = h_flex().gap_2().flex_wrap().items_center().children(chips);
        if self.equaliser.naming {
            return row
                .on_action(cx.listener(Self::escape_equaliser))
                .child(
                    h_flex()
                        .w(px(220.))
                        .h(px(32.))
                        .items_center()
                        .rounded(px(8.))
                        .bg(p.surface_container_high)
                        .child(Input::new(&self.equaliser.name).appearance(false).small()),
                )
                .child(pill("eq-save").primary().small().label("Save").on_click(cx.listener(|this, _, window, cx| {
                    this.save_curve(window, cx)
                })))
                .child(pill("eq-save-not").ghost().small().label("Cancel").on_click(cx.listener(
                    |this, _, window, cx| {
                        this.leave_equaliser_field(window, cx);
                    },
                )));
        }
        row.child(
            h_flex()
                .id("eq-save-as")
                .flex_none()
                .h(px(32.))
                .px_3()
                .gap_1()
                .items_center()
                .rounded(px(8.))
                .border_1()
                .border_color(p.outline)
                .text_sm()
                .text_color(p.primary)
                .cursor_pointer()
                .hover(|chip| chip.bg(p.hover()))
                .child(Icon::new(IconName::Plus).small())
                .child("Save as")
                .on_click(cx.listener(|this, _, window, cx| {
                    this.leave_boxes(window, cx);
                    this.equaliser.naming = true;
                    this.equaliser.name.update(cx, |name, cx| {
                        name.set_value("", window, cx);
                        name.focus(window, cx);
                    });
                    cx.notify();
                })),
        )
        // What is set stays set, so one deleted by mistake can be saved again.
        .children(on.map(|curve| {
            Button::new("eq-delete")
                .ghost()
                .small()
                .rounded(ButtonRounded::Size(px(20.)))
                .icon(Icon::new(Lucide::Trash))
                .tooltip(format!("Delete “{}”", curve.name))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.own.curves.retain(|one| *one != curve);
                    this.save_own();
                    cx.notify();
                }))
        }))
    }

    fn ten_sliders(&self, p: Palette) -> Div {
        let effects = &self.settings.playback.effects;
        let sliders = EQ_BANDS.iter().enumerate().map(|(n, hz)| {
            let label = equal::called(*hz);
            v_flex()
                .flex_1()
                .items_center()
                .gap_2()
                .child(div().text_xs().text_color(p.on_surface_variant).child(format!("{:+.0}", effects.eq[n])))
                .child(div().h(px(160.)).child(
                    Slider::new(&self.eq_sliders[n]).vertical().h_full().accessibility_label(format!("{label} hertz")),
                ))
                .child(div().text_xs().child(label))
        });
        h_flex().gap_2().justify_between().when(!effects.eq_on, |all| all.opacity(0.6)).children(sliders)
    }

    /// The curve of all bands with a button for each, and what the chosen one
    /// is set to beside it.
    fn free_controls(&self, p: Palette, cx: &mut Context<Self>) -> Div {
        let effects = &self.settings.playback.effects;
        let (bands, chosen) = (&effects.bands, self.chosen_band());
        // About as high for its width as the ear likes a curve, but no higher
        // than leaves the pre-amp in view.
        let high = px(((self.page_room - 40. - PANEL - 24.) * 0.38).clamp(220., 360.));
        let on = cx.listener(|this, touch: &Touch, window, cx| match *touch {
            Touch::Picked(n) => this.choose_band(n, window, cx),
            Touch::Moved(n, band) => this.set_band(n, band, false, cx),
            Touch::Done(n, band) => this.set_band(n, band, true, cx),
        });
        let curve = graph::graph(&self.equaliser.grasp, bands, chosen, effects.eq_on, high, p, move |touch, window, cx| {
            on(&touch, window, cx)
        });

        // In the order of their frequencies, whatever order they are kept in.
        let mut order: Vec<usize> = (0..bands.len()).collect();
        order.sort_by(|a, b| bands[*a].hz.total_cmp(&bands[*b].hz));
        let button = |id: ElementId, on: bool| {
            v_flex()
                .id(id)
                .flex_none()
                .w(px(54.))
                .h(px(44.))
                .items_center()
                .justify_center()
                .rounded(px(12.))
                .cursor_pointer()
                .map(|button| match on {
                    true => button.bg(p.secondary_container).text_color(p.on_secondary_container),
                    false => button.bg(p.surface_container_high).hover(|b| b.bg(p.surface_container_high.blend(p.hover()))),
                })
        };
        let each = order.into_iter().map(|n| {
            // Without "dB", for which there is no room.
            let gain = equal::said_db(bands[n].gain);
            let gain = gain.trim_end_matches(" dB").to_string();
            button(("eq-band", n).into(), n == chosen)
                .child(div().text_sm().line_height(px(18.)).child(equal::called(bands[n].hz)))
                .child(div().text_size(px(10.5)).line_height(px(14.)).opacity(0.8).child(gain))
                .on_click(cx.listener(move |this, _, window, cx| this.choose_band(n, window, cx)))
        });
        let add = (bands.len() < MOST).then(|| {
            button("eq-add".into(), false)
                .text_color(p.primary)
                .child(Icon::new(IconName::Plus).small())
                .tooltip(|window, cx| gpui_kit::component::tooltip::Tooltip::new("Add a band").build(window, cx))
                .on_click(cx.listener(|this, _, window, cx| this.add_band(window, cx)))
        });
        let strip = h_flex().gap(px(6.)).flex_wrap().children(each).children(add);
        let panel = match bands.get(chosen) {
            Some(band) => self.band_controls(chosen, *band, p, cx),
            None => div()
                .text_sm()
                .text_color(p.on_surface_variant)
                .child("There are no bands. Add one with +, or find your headphones below."),
        };
        h_flex()
            .items_start()
            .gap(px(24.))
            .child(v_flex().flex_1().min_w_0().gap_3().child(curve).child(strip))
            .child(panel.flex_none().w(px(PANEL)))
    }

    fn band_controls(&self, n: usize, band: Band, p: Palette, cx: &mut Context<Self>) -> Div {
        let shapes = [(Shape::LowShelf, "Low shelf"), (Shape::Peak, "Peak"), (Shape::HighShelf, "High shelf")];
        let number = |label: &'static str, number: &Number| {
            v_flex()
                .gap(px(6.))
                .child(
                    h_flex().justify_between().items_center().child(div().text_sm().child(label)).child(
                        h_flex()
                            .w(px(112.))
                            .h(px(30.))
                            .items_center()
                            .rounded(px(8.))
                            .bg(p.surface_container_high)
                            .child(Input::new(&number.field).appearance(false).small().text_right().aria_label(label)),
                    ),
                )
                .child(Slider::new(&number.slider).accessibility_label(label))
        };
        let Equaliser { hz, gain, width, .. } = &self.equaliser;
        v_flex()
            .on_action(cx.listener(Self::escape_equaliser))
            .gap(px(14.))
            .child(choices("eq-shape", &shapes, band.shape, true, cx.listener(move |this, shape: &Shape, window, cx| {
                this.leave_boxes(window, cx);
                if let Some(&band) = this.settings.playback.effects.bands.get(n) {
                    this.set_band(n, Band { shape: *shape, ..band }, true, cx);
                }
            })))
            .child(number("Frequency", hz))
            .child(number("Gain", gain))
            .child(number(if band.shape == Shape::Peak { "Width" } else { "Steepness" }, width))
            .child(
                h_flex()
                    .pt_1()
                    .justify_between()
                    .child(
                        pill("eq-band-flat")
                            .outline()
                            .icon(Icon::new(Lucide::RotateCcw))
                            .label("Set to 0 dB")
                            .disabled(band.gain == 0.)
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.leave_boxes(window, cx);
                                if let Some(&band) = this.settings.playback.effects.bands.get(n) {
                                    this.set_band(n, Band { gain: 0., ..band }, true, cx);
                                }
                            })),
                    )
                    .child(
                        pill("eq-band-drop")
                            .outline()
                            .icon(Icon::new(Lucide::Trash))
                            .label("Remove")
                            .on_click(cx.listener(move |this, _, window, cx| this.drop_band(n, window, cx))),
                    ),
            )
    }
}

/// What makes the sound louder than it was, and by how much. `raises`: what
/// the equaliser, bass and treble do before the pre-amp.
fn what_raises(effects: &Effects, raises: f32) -> String {
    let what = match (effects.eq_on, effects.bass > 0. || effects.treble > 0.) {
        _ if raises <= 0. => return format!("This raises all of the sound by {:.1} dB", effects.preamp),
        (true, true) => "This curve with bass and treble raises",
        (false, true) => "Bass and treble raise",
        _ => "This curve raises",
    };
    format!("{what} some of the sound by {raises:.1} dB")
}

pub(super) fn pill(id: &'static str) -> Button {
    Button::new(id).rounded(ButtonRounded::Size(px(20.)))
}

#[cfg(test)]
mod tests {
    // Not `super::*`: GPUI has a `test` attribute of its own.
    use super::{Band, Effects, Shape, What, equal, what_raises};

    #[test]
    fn a_slider_put_where_it_stands_changes_nothing() {
        for shape in [Shape::LowShelf, Shape::Peak, Shape::HighShelf] {
            for q in [0.1, 0.55, 0.7, 1., 4.32, 10.] {
                let band = Band { shape, hz: 3070., gain: -2.7, q };
                for what in What::ALL {
                    assert_eq!(what.put(band, what.place(&band)), band);
                }
            }
        }
    }

    #[test]
    fn a_wider_peak_and_a_steeper_shelf_are_to_the_right() {
        let of = |shape, q| What::Width.place(&Band { shape, q, ..Band::default() });
        assert!(of(Shape::Peak, 0.5) > of(Shape::Peak, 2.));
        assert!(of(Shape::LowShelf, 0.5) < of(Shape::LowShelf, 2.));
    }

    #[test]
    fn room_is_made_for_bass_and_treble_as_well() {
        let mut effects = Effects { eq: [6.; 10], ..Effects::default() };
        let raises = |effects: &Effects| equal::tenth_up(effects.raises());
        let said = |effects: &Effects| what_raises(effects, raises(effects));
        assert_eq!(raises(&effects), 0., "the equaliser is off");
        effects.preamp = 3.;
        assert_eq!(said(&effects), "This raises all of the sound by 3.0 dB", "the pre-amp alone");
        effects.bass = 4.;
        assert_eq!((raises(&effects), said(&effects).as_str()), (4., "Bass and treble raise some of the sound by 4.0 dB"));
        effects.eq_on = true;
        assert!(raises(&effects) > 9., "both lift the low notes");
        assert!(said(&effects).starts_with("This curve with bass and treble raises some"));
        effects.bass = -4.;
        assert!(said(&effects).starts_with("This curve raises some"));
    }

    #[test]
    fn only_what_makes_sense_is_taken_from_a_box() {
        let band = Band::peak(1000., 3., 1.);
        assert_eq!(What::Gain.typed(band, "99"), Some(Band { gain: 20., ..band }));
        assert_eq!(What::Hz.typed(band, "1.2k"), Some(Band { hz: 1200., ..band }));
        assert_eq!(What::Hz.typed(band, "high"), None);
        assert_eq!(What::Width.typed(band, ""), None);
    }
}
