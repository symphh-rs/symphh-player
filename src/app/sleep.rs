//! The music getting quieter before the sleep timer ends it. The volume that
//! is shown and remembered stays where it is.

use super::*;

/// How much louder or quieter the music gets with one look, of which there are
/// ten in a second: all the way takes half a second.
const STEP: f32 = 0.2;
/// After so many looks a pause has faded out, however long that takes, and
/// nobody hears the level move.
const SILENT: u32 = 6;

/// How loud the music is for the timer, besides its volume.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Dusk {
    level: f32,
    /// The most seconds that were left. The fade never takes longer than
    /// those, so that it begins at full level however late the timer was set.
    most: f32,
    /// Somebody pressed Play or went to another song in the middle of it. They
    /// are awake, and the music is as loud as ever until the timer ends.
    stirred: bool,
    /// For how many looks nothing has played.
    silent: u32,
}

impl Default for Dusk {
    fn default() -> Self {
        Self { level: 1., most: 0., stirred: false, silent: 0 }
    }
}

impl Dusk {
    /// The timer was set anew, or it is another song that it ends with.
    pub(super) fn begin_anew(&mut self) {
        *self = Self { level: self.level, silent: self.silent, ..Self::default() };
    }

    fn is_falling(&self) -> bool {
        self.level < 1.
    }

    fn stir(&mut self) {
        self.stirred |= self.is_falling();
    }

    /// Go on with the fade, which takes `secs`, with so many seconds `left` of
    /// the music, if it is known when it ends. Whether the level changed.
    fn look(&mut self, left: Option<f32>, secs: u32, playing: bool) -> bool {
        let before = self.level;
        self.silent = if playing { 0 } else { self.silent + 1 };
        self.most = self.most.max(left.unwrap_or(0.));
        let wanted = left.filter(|_| !self.stirred).map_or(1., |left| faded(left, self.most.min(secs as f32)));
        if playing {
            self.level += (wanted - self.level).clamp(-STEP, STEP);
        } else if self.silent > SILENT {
            self.level = wanted;
        }
        self.level != before
    }
}

/// How loud the music is `left` seconds before the end of a fade that takes
/// `secs`. Squared like the volume, so that it falls evenly to the ear.
fn faded(left: f32, secs: f32) -> f32 {
    if secs > 0. { (left / secs).clamp(0., 1.).powi(2) } else { 1. }
}

/// How many seconds of music are left before the sleep timer ends it, if that
/// is known by now. `timer`: those on the timer, if it has not run out.
/// `with_song`: it ends with the playing song, of which `song` are left, or,
/// if it `finishes` the song, with the one that is on when the timer runs out.
/// The next song sounds over the last `blended` seconds of this one.
fn left(timer: Option<f32>, with_song: bool, finishes: bool, song: Option<f32>, blended: f32) -> Option<f32> {
    match timer {
        _ if with_song => song,
        Some(timer) if finishes => song.filter(|song| song - blended >= timer),
        timer => timer,
    }
}

impl Shell {
    /// How loud the music is to be for the sleep timer, as a part of its volume.
    pub(super) fn dusk_level(&self) -> f32 {
        self.dusk.level
    }

    /// Somebody pressed Play, or went to another song.
    pub(super) fn stir(&mut self) {
        self.dusk.stir();
    }

    /// Another song is on. Where the music ends with a song, its end is the
    /// one that counts now.
    pub(super) fn sleep_through(&mut self) {
        if self.sleep_after_track || self.own.sleep_finishes {
            self.dusk.begin_anew();
        }
    }

    /// Turn the music down with every look, and up again once it has stopped.
    pub(super) fn fade_to_sleep(&mut self, cx: &App) {
        // Nothing sounds just now, but soon will, and at the level it had.
        if self.loading {
            return;
        }
        let secs = self.current().map_or(0, |track| track.secs) as f32;
        let song = (secs > 0.).then(|| (secs - self.exact_position()).max(0.) / self.speed().max(0.25));
        let timer = self.sleep_at.map(|at| at.saturating_duration_since(std::time::Instant::now()).as_secs_f32());
        // Songs that somebody else chooses do not fade into each other, nor do
        // those of a group.
        let blended = if self.company.leads() || self.shares() { 0. } else { self.settings.playback.crossfade };
        let left = left(timer, self.sleep_after_track, self.own.sleep_finishes, song, blended);
        if self.dusk.look(left, self.own.sleep_fade, self.playing) {
            self.apply_volume(single(self.volume.read(cx).value()));
        }
    }

    /// The timer has run out: pause, or in a group be silent while the others
    /// play on. Faded out already, the music is not to be heard coming back for
    /// the pause.
    pub(super) fn fall_asleep(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let fade = self.settings.playback.fade_on_pause && !self.dusk.is_falling();
        if self.company.leads() {
            self.pause_along(fade, window, cx);
        } else if !self.rest_together(window, cx) {
            self.toggle_play_with(fade, window, cx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Dusk, SILENT, faded, left};

    /// Ten looks a second from so many seconds left until there are `to`.
    fn fade(dusk: &mut Dusk, from: u32, to: u32, secs: u32) -> Vec<f32> {
        let looks = (to * 10..from * 10).rev();
        looks.map(|left| { dusk.look(Some(left as f32 / 10.), secs, true); dusk.level }).collect()
    }

    fn jumps(levels: &[f32]) -> f32 {
        levels.windows(2).map(|two| (two[1] - two[0]).abs()).fold(0., f32::max)
    }

    #[test]
    fn the_music_fades_until_the_timer_ends() {
        assert_eq!([60., 30., 15., 7.5, 0.].map(|left| faded(left, 30.)), [1., 1., 0.25, 0.0625, 0.]);
        let mut dusk = Dusk::default();
        let levels = fade(&mut dusk, 60, 0, 30);
        assert!(levels[..299].iter().all(|level| *level == 1.), "half of the minute is as it was");
        assert!((levels[449] - 0.25).abs() < 0.01 && levels[599] == 0.);
        assert!(jumps(&levels) < 0.01);
        // Paused by the timer, it is at full level for the next Play, but not
        // while the pause may still be heard.
        let fade = super::fades::until_down(*crate::own::FADE.end());
        assert!(fade.as_secs_f32() * 10. < SILENT as f32);
        (0..SILENT).for_each(|_| { dusk.look(None, 30, false); });
        assert_eq!(dusk.level, 0.);
        dusk.look(None, 30, false);
        assert_eq!(dusk.level, 1.);
    }

    #[test]
    fn without_a_fade_the_level_stays() {
        let mut dusk = Dusk::default();
        assert!(fade(&mut dusk, 60, 0, 0).iter().all(|level| *level == 1.));
        assert!(!dusk.look(Some(0.), 0, true), "nothing to tell the player");
    }

    #[test]
    fn a_fade_longer_than_the_time_left_begins_at_full_level() {
        let levels = fade(&mut Dusk::default(), 20, 0, 300);
        assert!(levels[0] > 0.98 && (levels[99] - 0.25).abs() < 0.01 && levels[199] == 0.);
        assert!(jumps(&levels) < 0.02);
    }

    #[test]
    fn whoever_is_awake_hears_the_music_at_full_level() {
        let mut dusk = Dusk::default();
        fade(&mut dusk, 60, 40, 30);
        dusk.stir();
        fade(&mut dusk, 40, 10, 30);
        assert!(dusk.is_falling(), "nothing was fading when they were");
        dusk.stir();
        let levels = fade(&mut dusk, 10, 0, 30);
        assert!(levels[0] < 0.4 && levels[5] == 1. && levels[99] == 1., "it is back within half a second");
        assert!(jumps(&levels) <= 0.2001);
    }

    #[test]
    fn a_timer_set_anew_starts_over() {
        let mut dusk = Dusk::default();
        fade(&mut dusk, 30, 5, 30);
        dusk.stir();
        dusk.begin_anew();
        let levels = fade(&mut dusk, 20, 0, 30);
        assert!(levels[6] > 0.9 && levels[199] == 0.);
        assert!(jumps(&levels) <= 0.2001);
    }

    #[test]
    fn a_fade_chosen_late_is_no_jump() {
        let mut dusk = Dusk::default();
        fade(&mut dusk, 600, 60, 0);
        let levels = fade(&mut dusk, 60, 50, 300);
        assert!(levels[0] >= 0.8 && levels[9] < 0.05 && jumps(&levels) <= 0.2001);
    }

    #[test]
    fn the_fade_lies_where_the_music_ends() {
        // The timer alone, whatever the song does.
        assert_eq!(left(Some(90.), false, false, Some(20.), 0.), Some(90.));
        assert_eq!(left(None, false, false, Some(20.), 0.), None, "no timer");
        // With the end of this track.
        assert_eq!(left(None, true, false, Some(20.), 0.), Some(20.));
        assert_eq!(left(None, true, true, None, 0.), None, "nobody knows how long it is");
        // The song is finished: known once it is this one that is.
        assert_eq!(left(Some(90.), false, true, Some(100.), 0.), Some(100.));
        assert_eq!(left(Some(90.), false, true, Some(80.), 0.), None);
        assert_eq!(left(Some(90.), false, true, Some(95.), 8.), None, "the next one has begun by then");
        assert_eq!(left(Some(90.), false, true, Some(95.), 0.), Some(95.), "nothing fades into it");
    }
}
