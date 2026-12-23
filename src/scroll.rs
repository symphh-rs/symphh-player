//! Momentum for scrolling. A mouse wheel only reports notches, and a touchpad
//! on Linux goes silent when the fingers lift, so by themselves lists jump
//! and stop dead. Here a wheel glides, further the faster it is spun, and a
//! flick on a touchpad coasts to a stop. Lists need nothing special: they are
//! sent ordinary scroll events, one per frame while something moves.

use std::cell::RefCell;
use std::collections::VecDeque;
use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui_kit::*;

/// A wheel's glide covers all but a third of what is left in this many seconds.
const GLIDE: f32 = 0.11;
/// The same for coasting after a flick: how quickly it slows down.
const COAST: f32 = 0.4;
/// Coasting starts above the first and ends below the second, in pixels a
/// second; it never goes faster than the third.
const FLICK: f32 = 250.;
const CRAWL: f32 = 15.;
const TOP_SPEED: f32 = 15_000.;
/// How far back the fingers' speed is measured.
const LATELY: Duration = Duration::from_millis(50);
/// Flicks quicker than this one after the other add up.
const QUICK_FLICK: Duration = Duration::from_millis(300);
/// How long a turn of the wheel counts towards its speed, in seconds.
const SPIN: f32 = 0.15;
/// The most a notch is stretched when the wheel is spun hard.
const MOST_STRETCH: f32 = 6.;

/// What moves a list, and how far it still goes. Knows nothing of windows, so
/// it can be tested on its own.
#[derive(Default)]
struct Glide {
    motion: Motion,
    stepped: Option<Instant>,
    /// How much the wheel turned lately, in lines, and when it last did.
    spin: f32,
    turned: Option<Instant>,
}

#[derive(Default)]
enum Motion {
    #[default]
    Rest,
    /// Lines still to go after the wheel turned.
    Wheel(Point<f32>),
    /// Fingers are on the touchpad: where they went lately, in pixels. `carry`
    /// is the speed of the coasting they interrupted.
    Fingers { lately: VecDeque<(Instant, Point<f32>)>, since: Instant, carry: Point<f32> },
    /// Fingers lifted; the speed left, in pixels a second.
    Coast(Point<f32>),
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Step {
    /// Nothing moves any more.
    Rest,
    /// Nothing to do this frame, but ask again.
    Wait,
    Lines(Point<f32>),
    Pixels(Point<f32>),
}

impl Glide {
    /// The wheel turned.
    fn turn(&mut self, lines: Point<f32>, now: Instant) {
        let mut left = match self.motion {
            Motion::Wheel(left) => left,
            _ => {
                self.stepped = Some(now);
                Point::default()
            }
        };
        if along(left, lines) < 0. {
            left = Point::default();
            self.spin = 0.;
        }
        let since = self.turned.replace(now).map_or(f32::MAX, |at| (now - at).as_secs_f32());
        self.spin = self.spin * (-since / SPIN).exp() + length(lines);
        // macOS has already sped the wheel up itself.
        let stretch =
            if cfg!(target_os = "macos") { 1. } else { (1. + (self.spin - 4.) * 0.25).clamp(1., MOST_STRETCH) };
        self.motion = Motion::Wheel(left + lines * stretch);
    }

    /// Fingers moved on the touchpad. The list has followed them already.
    fn drag(&mut self, pixels: Point<f32>, now: Instant) {
        if !matches!(self.motion, Motion::Fingers { .. }) {
            let carry = if let Motion::Coast(speed) = self.motion { speed } else { Point::default() };
            self.motion = Motion::Fingers { lately: VecDeque::new(), since: now, carry };
        }
        if let Motion::Fingers { lately, .. } = &mut self.motion {
            lately.push_back((now, pixels));
            while lately.front().is_some_and(|(at, _)| now - *at > LATELY) {
                lately.pop_front();
            }
        }
    }

    /// What to scroll by for the frame drawn at `now`.
    fn step(&mut self, now: Instant) -> Step {
        let seconds = self.stepped.replace(now).map_or(0., |at| now.saturating_duration_since(at).as_secs_f32());
        match &mut self.motion {
            Motion::Rest => Step::Rest,
            Motion::Wheel(left) => {
                if length(*left) < 0.02 {
                    let last = *left;
                    self.motion = Motion::Rest;
                    return Step::Lines(last);
                }
                let by = *left * (1. - (-seconds / GLIDE).exp());
                *left = *left - by;
                Step::Lines(by)
            }
            Motion::Fingers { lately, since, carry } => {
                let (Some((first, _)), Some((last, _))) = (lately.front(), lately.back()) else {
                    self.motion = Motion::Rest;
                    return Step::Rest;
                };
                // Wayland says when fingers lift, but GPUI doesn't pass it on.
                // A few reports missing in a row tell as much.
                let (span, reports) = (*last - *first, lately.len() as u32 - 1);
                let usual = if reports > 0 { span / reports } else { Duration::ZERO };
                let silent = (usual * 5 / 2).clamp(Duration::from_millis(20), Duration::from_millis(40));
                if now.saturating_duration_since(*last) < silent {
                    return Step::Wait;
                }
                let moved = lately.iter().skip(1).fold(Point::default(), |sum: Point<f32>, (_, by)| sum + *by);
                let mut speed = if reports >= 2 { moved / span.as_secs_f32().max(0.001) } else { Point::default() };
                if length(speed) < FLICK {
                    self.motion = Motion::Rest;
                    return Step::Rest;
                }
                if *last - *since < QUICK_FLICK && along(speed, *carry) > 0. {
                    speed = speed + *carry;
                }
                self.motion = Motion::Coast(speed * (TOP_SPEED / length(speed)).min(1.));
                Step::Wait
            }
            Motion::Coast(speed) => {
                if length(*speed) < CRAWL {
                    self.motion = Motion::Rest;
                    return Step::Rest;
                }
                let slowed = *speed * (-seconds / COAST).exp();
                let by = (*speed - slowed) * COAST;
                *speed = slowed;
                Step::Pixels(by)
            }
        }
    }

    fn stop(&mut self) {
        self.motion = Motion::Rest;
        self.spin = 0.;
    }
}

fn length(p: Point<f32>) -> f32 {
    p.x.hypot(p.y)
}

/// Above zero when two movements go the same way, below when they are opposed.
fn along(a: Point<f32>, b: Point<f32>) -> f32 {
    a.x * b.x + a.y * b.y
}

/// The window's momentum. `catcher` goes into the window ahead of anything
/// that scrolls.
#[derive(Clone, Default)]
pub struct Momentum(Rc<RefCell<State>>);

#[derive(Default)]
struct State {
    glide: Glide,
    modifiers: Modifiers,
    /// Frames are being asked for.
    running: bool,
    /// The event on its way is one of ours, not from the wheel or touchpad.
    sending: bool,
}

impl Momentum {
    /// Whatever still moves stops where it is.
    pub fn stop(&self) {
        self.0.borrow_mut().glide.stop();
    }

    /// Sees every scroll before the lists do. Takes up no room.
    pub fn catcher(&self) -> impl IntoElement + use<> {
        let this = self.clone();
        canvas(
            |_, _, _| (),
            move |_, _, window, _| {
                let scrolled = this.clone();
                window.on_mouse_event(move |event: &ScrollEvent, phase, window, cx| {
                    if phase == DispatchPhase::Capture {
                        scrolled.caught(event, window, cx);
                    }
                });
                window.on_mouse_event(move |_: &MouseDownEvent, phase, _, _| {
                    if phase == DispatchPhase::Capture {
                        this.stop();
                    }
                });
            },
        )
        .absolute()
        .size_0()
    }

    fn caught(&self, event: &ScrollEvent, window: &mut Window, cx: &mut App) {
        let mut state = self.0.borrow_mut();
        // GPUI has momentum of its own for touchscreens.
        if state.sending || event.source == ScrollSource::Touch || cx.reduce_motion() {
            return;
        }
        let now = Instant::now();
        match event.delta {
            // Windows reports touchpads as parts of a notch, momentum included.
            ScrollDelta::Lines(by) if cfg!(windows) && (by.x.fract() != 0. || by.y.fract() != 0.) => {
                state.glide.stop();
                return;
            }
            ScrollDelta::Lines(by) => {
                state.glide.turn(by, now);
                // The lists get it in pieces instead.
                cx.stop_propagation();
            }
            // macOS keeps sending these by itself after a flick.
            ScrollDelta::Pixels(_) if cfg!(target_os = "macos") => {
                state.glide.stop();
                return;
            }
            ScrollDelta::Pixels(by) => state.glide.drag(by.map(f32::from), now),
        }
        state.modifiers = event.modifiers;
        if !std::mem::replace(&mut state.running, true) {
            self.next_frame(window);
        }
    }

    fn next_frame(&self, window: &Window) {
        let this = self.clone();
        window.on_next_frame(move |window, cx| {
            let (step, modifiers) = {
                let mut state = this.0.borrow_mut();
                (state.glide.step(Instant::now()), state.modifiers)
            };
            let delta = match step {
                Step::Rest => {
                    this.0.borrow_mut().running = false;
                    return;
                }
                Step::Wait => None,
                Step::Lines(by) => Some(ScrollDelta::Lines(by)),
                Step::Pixels(by) => Some(ScrollDelta::Pixels(by.map(px))),
            };
            if let Some(delta) = delta {
                let event = ScrollEvent { position: window.mouse_position(), delta, modifiers, ..Default::default() };
                // Not borrowed while the lists handle it: they may call `stop`.
                this.0.borrow_mut().sending = true;
                window.dispatch_event(PlatformInput::Scroll(event), cx);
                this.0.borrow_mut().sending = false;
            }
            this.next_frame(window);
        });
    }
}

#[cfg(test)]
mod tests {
    // Not `super::*`: GPUI has a `test` attribute of its own.
    use super::{Duration, Glide, Instant, Step, point};

    const FRAME: Duration = Duration::from_millis(8);

    /// Runs until it rests; how far it went, and how long that took.
    fn settle(glide: &mut Glide, now: &mut Instant) -> (f32, Duration) {
        let (from, mut far) = (*now, 0.);
        loop {
            *now += FRAME;
            match glide.step(*now) {
                Step::Rest => return (far, *now - from),
                Step::Wait => {}
                Step::Lines(by) | Step::Pixels(by) => far += by.y,
            }
            assert!(*now - from < Duration::from_secs(10), "never rests");
        }
    }

    /// Turns the wheel `notches` times, `gap` milliseconds apart.
    fn spin(notches: usize, gap: u64) -> f32 {
        let (mut glide, mut now, mut far) = (Glide::default(), Instant::now(), 0.);
        for _ in 0..notches {
            glide.turn(point(0., -3.), now);
            let next = now + Duration::from_millis(gap);
            while now + FRAME <= next {
                now += FRAME;
                if let Step::Lines(by) = glide.step(now) {
                    far += by.y;
                }
            }
            now = next;
        }
        far + settle(&mut glide, &mut now).0
    }

    #[test]
    fn one_notch_goes_as_far_as_ever_but_glides_there() {
        let (mut glide, mut now) = (Glide::default(), Instant::now());
        glide.turn(point(0., -3.), now);
        let Step::Lines(first) = glide.step(now + FRAME) else { panic!("moves at once") };
        assert!(first.y < 0. && first.y > -1., "a part of the way: {first:?}");
        now += FRAME;
        let (rest, took) = settle(&mut glide, &mut now);
        assert!((first.y + rest + 3.).abs() < 0.001, "{}", first.y + rest);
        assert!((150..700).contains(&took.as_millis()), "{took:?}");
    }

    #[test]
    fn spinning_faster_goes_further() {
        let (slow, brisk, hard) = (spin(10, 300), spin(10, 60), spin(10, 20));
        assert!((slow + 30.).abs() < 0.01, "slow notches are never stretched: {slow}");
        assert!(brisk < slow * 1.5, "{brisk}");
        assert!(hard < brisk * 1.2, "{hard}");
        assert!(hard > slow * 6.1, "but it stays in hand: {hard}");
    }

    #[test]
    fn turning_back_answers_at_once() {
        let mut now = Instant::now();
        let mut glide = Glide::default();
        for _ in 0..8 {
            glide.turn(point(0., -3.), now);
            now += Duration::from_millis(20);
        }
        glide.turn(point(0., 3.), now);
        assert!((settle(&mut glide, &mut now).0 - 3.).abs() < 0.001);
    }

    /// Moves two fingers at `speeds` (pixels a second), one report every 8 ms.
    fn fingers(glide: &mut Glide, now: &mut Instant, speeds: impl IntoIterator<Item = f32>) {
        for speed in speeds {
            *now += FRAME;
            glide.drag(point(0., speed * FRAME.as_secs_f32()), *now);
            // The list already followed the fingers, so nothing is added.
            assert_eq!(glide.step(*now), Step::Wait);
        }
    }

    #[test]
    fn a_flick_coasts_and_a_careful_scroll_does_not() {
        let (mut glide, mut now) = (Glide::default(), Instant::now());
        fingers(&mut glide, &mut now, [-2000.; 12]);
        let (far, took) = settle(&mut glide, &mut now);
        assert!((-1100. ..-500.).contains(&far), "{far}");
        assert!((600..3000).contains(&took.as_millis()), "{took:?}");
        // Slowing down before lifting means: stay here.
        fingers(&mut glide, &mut now, (0..20).map(|n| -2000. * (1. - n as f32 / 20.).powi(2)));
        assert_eq!(settle(&mut glide, &mut now).0, 0.);
        // As does a single stray report.
        fingers(&mut glide, &mut now, [-2000.]);
        assert_eq!(settle(&mut glide, &mut now).0, 0.);
    }

    #[test]
    fn flicks_in_a_row_add_up() {
        let (mut glide, mut now) = (Glide::default(), Instant::now());
        fingers(&mut glide, &mut now, [-2000.; 12]);
        let once = settle(&mut glide, &mut now).0;
        fingers(&mut glide, &mut now, [-2000.; 12]);
        for _ in 0..12 {
            now += FRAME;
            glide.step(now);
        }
        fingers(&mut glide, &mut now, [-2000.; 12]);
        let twice = settle(&mut glide, &mut now).0;
        assert!(twice < once * 1.4, "{twice} after {once}");
        // The other way, nothing is carried over.
        fingers(&mut glide, &mut now, [-2000.; 12]);
        for _ in 0..12 {
            now += FRAME;
            glide.step(now);
        }
        fingers(&mut glide, &mut now, [2000.; 12]);
        assert!((settle(&mut glide, &mut now).0 + once).abs() < 1.);
    }

    #[test]
    fn a_click_stops_it() {
        let (mut glide, now) = (Glide::default(), Instant::now());
        glide.turn(point(0., -3.), now);
        assert_ne!(glide.step(now + FRAME), Step::Rest);
        glide.stop();
        assert_eq!(glide.step(now + FRAME * 2), Step::Rest);
    }
}
