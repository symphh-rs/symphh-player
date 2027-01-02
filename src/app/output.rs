//! When there is no output to play on: it went away, or there was none as the
//! app started. Another one is looked for until there is one, and the music
//! goes on there from where it was.
//!
//! Until then nothing may be played or sought: the player would wait for the
//! output that stopped, for ever, and the window with it. So all is as after a
//! start of the app, with no song in the player and a place to take it up at.

use std::time::Instant;

use super::*;
use crate::outputs::Place;

const NO_OUTPUT: &str = "No sound output. Waiting for one.";

/// There is no output.
pub(super) struct Gone {
    /// How often another one was looked for in vain, and when it is next.
    tries: u32,
    next: Instant,
    /// One is being looked for just now. The player is away for that.
    looking: bool,
    /// The music goes on by itself once there is one.
    goes_on: bool,
    /// The notice was closed.
    dismissed: bool,
}

/// How long to wait before looking again, after so many times in vain.
fn rest(tries: u32) -> Duration {
    Duration::from_millis(match tries {
        0 => 500,
        1 => 1000,
        2 => 2000,
        _ => 5000,
    })
}

impl Gone {
    fn now(goes_on: bool) -> Self {
        Self { tries: 0, next: Instant::now() + rest(0), looking: false, goes_on, dismissed: false }
    }

    /// There was none as the app started, which was the first try.
    pub(super) fn at_start() -> Self {
        let mut gone = Self::now(false);
        gone.in_vain(Instant::now());
        gone
    }

    fn in_vain(&mut self, now: Instant) {
        self.tries += 1;
        self.next = now + rest(self.tries);
        self.looking = false;
    }

    fn is_due(&self, now: Instant) -> bool {
        !self.looking && now >= self.next
    }

    /// The music is to go on, or not to. Who wants to hear it does not wait.
    fn set_going(&mut self, on: bool, now: Instant) {
        self.goes_on = on;
        if on {
            self.next = now;
        }
    }

    /// One that is back at the first try is not worth a word.
    fn says(&self) -> Option<&'static str> {
        (self.tries > 0 && !self.dismissed).then_some(NO_OUTPUT)
    }
}

/// An output can stop and not say so: PipeWire's does when PipeWire is started
/// again. It shows in the song, which no longer gets on.
#[derive(Default)]
pub(super) struct Steps {
    at: Duration,
    /// How many looks in a row found it where it was.
    still: u32,
    /// How many more have to find it getting on before the output is trusted
    /// again: the sound system hung up.
    doubts: u32,
    /// For how many looks yet a song may stand at its beginning: it begins
    /// once the one before it has faded out.
    due: u32,
    /// How many songs in a row were put on like that and have not sounded yet.
    unheard: u32,
    /// How many looks ago a song was last seen getting on.
    since: u32,
    /// Where the song that was put on last begins.
    begins: Duration,
    /// When the one before it has faded out.
    down: Option<Instant>,
    /// Where the song was to go when it turned out that nothing reads it.
    missed: Option<Duration>,
}

impl Steps {
    /// Two seconds. A disk that has to wake up takes about as long.
    const STUCK: u32 = 20;
    /// Too long for an output that still reads, if not for a slow disk.
    const LATE: u32 = 3;
    /// A second. The output may go a moment later than the sound system.
    const DOUBTS: u32 = 10;
    /// The player holds three songs, so after these one more would wait for the
    /// output to let go of another.
    const UNHEARD: u32 = 2;

    /// `at` is where the song is, if it has to get on.
    fn look(&mut self, at: Option<Duration>) {
        match at {
            Some(at) if self.due > 0 && at == self.begins => {
                self.due -= 1;
                self.since += 1;
                (self.at, self.still) = (at, 0);
                return;
            }
            Some(at) if at != self.begins => (self.due, self.unheard) = (0, 0),
            _ => {}
        }
        if at.is_some_and(|at| at != self.at) {
            self.missed = None;
        }
        self.still = if at == Some(self.at) { self.still + 1 } else { 0 };
        let gets_on = at.is_some() && self.still == 0;
        self.since = if gets_on { 0 } else { self.since.saturating_add(1) };
        self.doubts = self.doubts.saturating_sub(u32::from(gets_on));
        self.at = at.unwrap_or_default();
    }

    fn are_stuck(&self) -> bool {
        self.still >= Self::STUCK
    }

    fn are_doubtful(&self) -> bool {
        self.still >= Self::LATE || self.doubts > 0
    }

    fn doubt(&mut self) {
        self.doubts = Self::DOUBTS;
    }

    /// Whether the last song may fade out under the next one. Nobody looks then
    /// whether the output still reads, so that has to be known, or not to
    /// matter: with a free place in the player nothing waits for it. `at_once`:
    /// the next one is here, and does not find out later. `within`: it goes on
    /// from a place within the song, which `launch` does with a cut, and a cut
    /// waits for the output.
    fn let_fade(&self, at_once: bool, within: bool) -> bool {
        !within && (self.unheard < Self::UNHEARD || at_once && self.since < Self::LATE)
    }

    /// Whether the output read a moment ago, so that a seek will not wait for it.
    fn reads(&self) -> bool {
        self.since < Self::LATE || !self.still_fades().is_zero()
    }

    /// A song is put on that begins once the last one is down, in so many seconds.
    fn begin_softly(&mut self, secs: f32) {
        self.due = (secs * 10.).ceil() as u32 + 1;
        self.unheard += 1;
    }

    /// The song is to stand where it begins for so long, as the others in a
    /// group are not there yet.
    pub(super) fn stand_for(&mut self, time: Duration) {
        self.due = (time.as_secs_f32() * 10.).ceil() as u32 + 1;
    }

    /// The song that was just put on does not begin at its beginning.
    pub(super) fn begin_at(&mut self, place: Duration) {
        self.begins = place;
    }

    /// The song was to go to this place, and is where it is `now`.
    fn miss(&mut self, place: Duration, now: Duration) {
        (self.missed, self.at) = (Some(place), now);
    }

    /// Where the song goes on that the player has at `heard`, if it has one.
    fn place(&self, heard: Option<Duration>) -> Option<Duration> {
        heard.map(|heard| self.missed.unwrap_or(heard))
    }

    /// The song that is on is told to fade out in so many seconds. One that is
    /// told so again is down when it was to be.
    fn go_down(&mut self, sounds: bool, secs: f32) {
        if sounds {
            self.down = Some(Instant::now() + Duration::from_secs_f32(secs));
        }
    }

    /// For how long yet the song before fades out. One put on now begins then.
    pub(super) fn still_fades(&self) -> Duration {
        self.down.map_or(Duration::ZERO, |down| down.saturating_duration_since(Instant::now()))
    }

    /// It is known from elsewhere that nothing gets on.
    fn stop(&mut self) {
        self.still = Self::STUCK;
    }
}

/// The song as the output went.
#[derive(Clone, Copy)]
struct Scene {
    playing: bool,
    /// It was on its way, and to start at `wanted`.
    loading: bool,
    wanted: Option<u32>,
    /// How far it was, if it was in the player.
    heard: Option<Duration>,
    /// Where it was to be taken up, if it was not.
    resume_at: Option<u32>,
    /// It was heard through headphones, and the music stops when they go.
    stops: bool,
}

impl Scene {
    /// Whether the music goes on with another output, and where in the song.
    fn left(self) -> (bool, Option<u32>) {
        let at = match (self.loading, self.heard) {
            (true, _) => self.wanted,
            (false, Some(at)) => Some(at.as_secs() as u32),
            (false, None) => self.resume_at,
        };
        ((self.playing || self.loading) && !self.stops, at.filter(|at| *at > 0))
    }
}

/// Whether the music stops with the output at this `place`, as when headphones
/// come out: the speakers are not to take over from what may be some.
fn stops_with(place: Option<&Place>, unplug_pauses: bool) -> bool {
    unplug_pauses && place.is_some_and(|place| place.kind.may_be_headphones())
}

/// Whether the song is over that was on, with so many `loaded` in the player.
/// One that was `lined_up` behind it has then joined on.
fn is_over(loaded: usize, lined_up: bool) -> bool {
    loaded <= usize::from(lined_up)
}

/// Open an output, for the player that lost its own or for a first one. It can
/// take its time, so this is not for where the window is drawn. `by_system`:
/// there was a sound system before. It is waited for, as the cards themselves
/// can be had meanwhile, and would be taken away from it.
fn open(player: Option<Player>, by_system: bool) -> (Option<Player>, anyhow::Result<()>) {
    if by_system && !outputs::answers() {
        return (player, Err(anyhow::anyhow!("the sound system does not answer")));
    }
    match player {
        Some(player) => {
            // Headphones without a wire take a second or two to begin.
            let opened = player.reopen_output().and_then(|()| match is_read(&player, Duration::from_secs(4)) {
                true => Ok(()),
                false => Err(anyhow::anyhow!("the output was opened and does not play")),
            });
            (Some(player), opened)
        }
        None => match Player::open() {
            Ok(player) => (Some(player), Ok(())),
            Err(err) => (None, Err(err)),
        },
    }
}

/// Whether a player that was told to stop has nothing in it any more. It takes
/// an output that reads on, so it is a moment until then, or for ever.
fn is_read(player: &Player, patience: Duration) -> bool {
    let by = Instant::now() + patience;
    while !player.finished() {
        if Instant::now() >= by {
            return false;
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    true
}

impl Shell {
    /// Whether the music plays, or does so as soon as there is an output, which
    /// is what a play button shows. In a group also while somebody is waited for.
    pub(super) fn is_going(&self) -> bool {
        let here = self.playing || self.gone.as_ref().is_some_and(|gone| gone.goes_on);
        self.group().map_or(here, |group| group.is_going())
    }

    /// Say whether the music goes on once there is an output. False while
    /// there is one.
    pub(super) fn set_going(&mut self, on: bool) -> bool {
        let Some(gone) = &mut self.gone else { return false };
        gone.set_going(on, Instant::now());
        true
    }

    /// Whether the song that is on was heard until its output went, and has
    /// yet to be taken up again.
    pub(super) fn is_left_off(&self) -> bool {
        !self.playing && self.listening.is_some() && self.player.as_ref().is_some_and(Player::finished)
    }

    /// Headphones that are gone must not be followed by the speakers. On Linux
    /// the sound system itself tells of those, see `output_heard`: there an
    /// output only goes when that is started again, with the headphones in.
    fn stops_with_output(&self) -> bool {
        !cfg!(target_os = "linux") && stops_with(self.equaliser.place.as_ref(), self.own.unplug_pauses)
    }

    /// Whether the output that is open has stopped for good.
    pub(super) fn has_stopped(&self) -> bool {
        self.steps.are_stuck() || self.player.as_ref().is_some_and(Player::output_lost)
    }

    /// Whether the output has stopped, or nobody knows yet that it has not.
    /// Nothing that waits for it is to be done then.
    pub(super) fn may_have_stopped(&self) -> bool {
        self.steps.are_doubtful() || self.has_stopped()
    }

    /// Stop the song for another, which may be here `at_once`. In how many
    /// seconds, if it fades out: one that is cut shows whether the output has
    /// stopped.
    pub(super) fn make_way(&mut self, at_once: bool) -> Option<f32> {
        let (skip, _) = self.own.cuts();
        let within = self.pending_seek.is_some();
        // A song of somebody who is listened along with begins within as well,
        // but behind the one that fades out.
        let known = !self.company.leads() || self.steps.reads();
        // Under a group's song, which waits silently for the others, nothing fades.
        let fades = skip > 0. && known && !self.shares() && self.steps.let_fade(at_once, within) && !self.may_have_stopped();
        let player = self.player.as_ref()?;
        if fades {
            self.steps.go_down(self.playing && !player.finished(), skip);
            player.stop_softly();
            return Some(skip);
        }
        self.steps.down = None;
        player.stop();
        None
    }

    /// Before a song is put on in place of another: the player waits for the
    /// output to let go of that one. An output that has stopped unnoticed, in a
    /// pause, never does. One that fades out is not waited for.
    pub(super) fn look_if_read(&mut self) {
        if self.has_stopped() {
            return;
        }
        // It may still play: it was to fade into one that had to be fetched
        // after all.
        let fades = self.make_way(true);
        if let Some(player) = &self.player
            && !is_read(player, Duration::from_millis(500))
        {
            self.steps.stop();
        }
        self.steps.begin_at(Duration::ZERO);
        match fades {
            Some(secs) => self.steps.begin_softly(secs),
            None => self.steps.unheard = 0,
        }
    }

    /// The sound system hung up. While the music plays it shows whether that
    /// was the one it plays through.
    pub(super) fn sound_system_went(&mut self, cx: &mut Context<Self>) {
        if self.playing {
            self.steps.doubt();
        } else if self.gone.is_none() {
            self.steps.stop();
            self.is_silenced(cx);
        }
    }

    /// Whether there is no output. Asked before each call that would wait for it.
    pub(super) fn is_silenced(&mut self, cx: &mut Context<Self>) -> bool {
        if self.gone.is_none() && self.has_stopped() {
            let heard = self.player.as_ref().filter(|player| !player.finished()).map(Player::position);
            let scene = Scene {
                playing: self.playing,
                loading: self.loading,
                wanted: self.pending_seek,
                heard: self.steps.place(heard),
                resume_at: self.resume_at,
                stops: self.stops_with_output(),
            };
            let (goes_on, at) = scene.left();
            if scene.stops {
                // Nor is what somebody else plays to be heard from the speakers.
                self.company.stay_paused();
                self.stay_silent();
            }
            log::warn!("the sound output is gone");
            self.wait_for_output(goes_on, at, cx);
        }
        self.gone.is_some()
    }

    /// The same before a seek, or a pause that one may follow. Somebody who
    /// hears nothing does just that, and not two seconds later.
    pub(super) fn is_cut_off(&mut self, cx: &mut Context<Self>) -> bool {
        if self.may_have_stopped() {
            self.steps.stop();
        }
        self.is_silenced(cx)
    }

    /// Go to this place in the song that is on. Where the output turns out to
    /// have stopped that fails, and the song goes on from there with the next one.
    pub(super) fn seek_to(&mut self, place: Duration) -> anyhow::Result<()> {
        let Some(player) = &self.player else { return Ok(()) };
        let sought = player.seek(place);
        let now = player.position();
        self.steps.missed = None;
        if sought.is_err() && self.has_stopped() {
            self.steps.miss(place, now);
        }
        sought
    }

    /// Look after the output with every look at the music. False while there is none.
    pub(super) fn tend_output(&mut self, cx: &mut Context<Self>) -> bool {
        let moves = |player: &&Player| !player.waiting() && !player.finished() && !player.broken_off();
        let playing = self.player.as_ref().filter(|_| self.playing && !self.loading && self.gone.is_none());
        self.steps.look(playing.filter(moves).map(Player::position));
        // What follows a song that is over comes first: the place is its own.
        let over = playing.is_some_and(|player| is_over(player.loaded(), self.gapless_queued));
        if over || !self.is_silenced(cx) {
            return true;
        }
        if let Some(gone) = self.gone.as_mut().filter(|gone| gone.is_due(Instant::now())) {
            gone.looking = true;
            let (player, by_system) = (self.player.take(), self.equaliser.place.is_some());
            let looked = cx.background_executor().spawn(async move { open(player, by_system) });
            cx.spawn(async move |this, cx| {
                let (player, opened) = looked.await;
                this.update(cx, |this, cx| this.output_looked_for(player, opened, cx)).ok();
            })
            .detach();
        }
        false
    }

    fn output_looked_for(&mut self, player: Option<Player>, opened: anyhow::Result<()>, cx: &mut Context<Self>) {
        self.player = player;
        self.steps = Steps::default();
        match opened {
            Ok(()) => {
                self.equip_player(cx);
                let goes_on = self.gone.take().is_some_and(|gone| gone.goes_on);
                // Whoever is listened along with may be in another song by now.
                if self.company.leads() {
                    self.company.try_again();
                } else if self.shares() {
                    self.hear_them_again();
                } else if goes_on {
                    self.take_up(cx);
                }
            }
            Err(err) => {
                log::info!("still no sound output: {err:#}");
                if let Some(gone) = &mut self.gone {
                    gone.in_vain(Instant::now());
                }
            }
        }
        cx.notify();
    }

    /// Tell the player what is set: a new one knows nothing of it.
    pub(super) fn equip_player(&self, cx: &App) {
        self.apply_volume(single(self.volume.read(cx).value()));
        if let Some(player) = &self.player {
            player.set_effects(&self.settings.playback.effects);
        }
        self.apply_speed();
        self.set_cuts();
    }

    /// Have the current song wait for an output, to go on `at` this second of
    /// it. What was lined up behind it is so again once it plays.
    pub(super) fn wait_for_output(&mut self, goes_on: bool, at: Option<u32>, cx: &mut Context<Self>) {
        if let Some(player) = &self.player {
            player.stop();
        }
        if self.playing
            && let Some(listening) = &mut self.listening
        {
            listening.moved_to(Duration::from_secs(at.unwrap_or(0) as u64));
            let what = listening.paused(true);
            self.tell(what);
        }
        // A song that is being fetched is not to start.
        self.generation += 1;
        self.waiting = None;
        (self.playing, self.loading) = (false, false);
        (self.next_up, self.gapless_queued, self.lined_up) = (None, false, None);
        self.blend_next = None;
        self.put_at(at.unwrap_or(0));
        self.gone.get_or_insert_with(|| Gone::now(goes_on)).goes_on = goes_on;
        self.publish_media();
        cx.notify();
    }

    /// With no song in the player, have Play take the current one up here.
    pub(super) fn put_at(&mut self, secs: u32) {
        self.elapsed = secs;
        self.resume_at = Some(secs).filter(|at| *at > 0);
    }

    /// Go on with the current song where it was left, opened anew. Its
    /// listening goes on too, so that it does not count as played twice.
    pub(super) fn take_up(&mut self, cx: &mut Context<Self>) {
        let Some(track) = self.current().cloned() else { return };
        self.generation += 1;
        self.pending_seek = self.resume_at.take();
        match self.ready_audio(self.position) {
            Some((audio, song)) => {
                self.keep_hold(song);
                self.launch(audio, 0., cx);
            }
            None => self.fetch_current(track, cx),
        }
    }

    pub(super) fn output_notice(&self) -> Option<&'static str> {
        self.gone.as_ref()?.says()
    }

    pub(super) fn dismiss_output_notice(&mut self) {
        if let Some(gone) = &mut self.gone {
            gone.dismissed = true;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Duration, Gone, Instant, Scene, Steps, is_over, stops_with};
    use crate::outputs::{Kind, Place};

    #[test]
    fn an_output_is_looked_for_less_and_less_often() {
        let mut now = Instant::now();
        let mut gone = Gone { next: now + super::rest(0), ..Gone::now(true) };
        let mut waited = Vec::new();
        for _ in 0..6 {
            let wait = gone.next - now;
            assert!(!gone.is_due(now) && gone.is_due(now + wait));
            waited.push(wait.as_millis());
            now += wait;
            gone.looking = true;
            assert!(!gone.is_due(now + Duration::from_secs(60)), "one look at a time");
            gone.in_vain(now);
        }
        assert_eq!(waited, [500, 1000, 2000, 5000, 5000, 5000]);
    }

    #[test]
    fn play_looks_at_once_and_pause_waits() {
        let now = Instant::now();
        let mut gone = Gone::at_start();
        assert!(!gone.goes_on && !gone.is_due(now));
        gone.set_going(true, now);
        assert!(gone.goes_on && gone.is_due(now));
        gone.in_vain(now);
        gone.set_going(false, now);
        assert!(!gone.goes_on && !gone.is_due(now));
    }

    #[test]
    fn it_is_said_once_and_not_of_an_output_that_is_back_at_once() {
        let mut gone = Gone::now(true);
        assert_eq!(gone.says(), None);
        gone.in_vain(Instant::now());
        assert!(gone.says().is_some());
        gone.dismissed = true;
        gone.in_vain(Instant::now());
        assert_eq!(gone.says(), None);
        assert!(Gone::at_start().says().is_some());
    }

    #[test]
    fn a_song_that_waits_for_the_others_of_a_group_is_not_stuck() {
        let place = Duration::from_secs(30);
        let mut steps = Steps::default();
        steps.begin_at(place);
        steps.stand_for(Duration::from_secs(3));
        for _ in 0..30 {
            steps.look(Some(place));
            assert!(!steps.are_stuck() && !steps.are_doubtful());
        }
        // Once it is its turn it has to get on like any other.
        (0..Steps::STUCK + 2).for_each(|_| steps.look(Some(place)));
        assert!(steps.are_stuck());
        // One that began gets no more time for that.
        steps.begin_at(place);
        steps.stand_for(Duration::from_secs(60));
        steps.look(Some(place + Duration::from_millis(100)));
        (0..Steps::STUCK).for_each(|_| steps.look(Some(place + Duration::from_millis(100))));
        assert!(steps.are_stuck());
    }

    #[test]
    fn a_song_that_does_not_get_on_shows_an_output_that_stopped() {
        let secs = Duration::from_secs_f32;
        let mut steps = Steps::default();
        let looks = |steps: &mut Steps, at: Option<Duration>, many: u32| (0..many).for_each(|_| steps.look(at));
        (1..100).for_each(|n| steps.look(Some(secs(n as f32 / 10.))));
        assert!(!steps.are_stuck());
        // A pause, or a song that is waited for, is no standstill.
        looks(&mut steps, None, 100);
        assert!(!steps.are_stuck());
        looks(&mut steps, Some(secs(10.)), 19);
        steps.look(Some(secs(10.2)));
        looks(&mut steps, Some(secs(10.2)), 19);
        assert!(!steps.are_stuck(), "a hitch");
        steps.look(Some(secs(10.2)));
        assert!(steps.are_stuck());
        steps.look(Some(secs(10.3)));
        assert!(!steps.are_stuck(), "it was only late");
    }

    #[test]
    fn a_seek_does_not_wait_for_an_output_that_has_just_stopped() {
        let at = Some(Duration::from_secs(10));
        let mut steps = Steps::default();
        steps.look(at);
        // An output reads far more often than it is looked at.
        steps.look(at);
        assert!(!steps.are_doubtful());
        steps.look(at);
        steps.look(at);
        assert!(steps.are_doubtful() && !steps.are_stuck());
        steps.look(None);
        assert!(!steps.are_doubtful(), "paused");
    }

    #[test]
    fn a_song_that_waits_for_the_last_one_to_fade_out_is_no_standstill() {
        let (start, secs) = (Some(Duration::ZERO), Duration::from_secs_f32);
        let mut steps = Steps::default();
        (1..100).for_each(|n| steps.look(Some(secs(n as f32 / 10.))));
        steps.begin_softly(0.5);
        for _ in 0..6 {
            steps.look(start);
            assert!(!steps.are_doubtful());
        }
        steps.look(Some(secs(0.1)));
        // Back at the beginning by hand, it is as with any other place.
        (0..4).for_each(|_| steps.look(start));
        assert!(steps.are_doubtful());
        // One that never begins is found out all the same.
        steps.look(Some(secs(0.1)));
        steps.begin_softly(0.15);
        (0..3 + Steps::STUCK).for_each(|_| steps.look(start));
        assert!(steps.are_stuck());
    }

    #[test]
    fn a_song_that_begins_further_on_waits_for_the_last_one_as_well() {
        let secs = Duration::from_secs_f32;
        let there = Some(secs(45.));
        let mut steps = Steps::default();
        steps.look(Some(secs(10.)));
        steps.begin_softly(0.5);
        steps.begin_at(secs(45.));
        for _ in 0..6 {
            steps.look(there);
            assert!(!steps.are_doubtful());
        }
        assert_eq!(steps.unheard, 1, "it has yet to sound");
        steps.look(Some(secs(45.1)));
        assert_eq!(steps.unheard, 0);
        // Later that place is one like any other.
        (0..4).for_each(|_| steps.look(there));
        assert!(steps.are_doubtful());
    }

    #[test]
    fn the_last_song_is_down_when_it_was_first_to_be() {
        let mut steps = Steps::default();
        assert!(steps.still_fades().is_zero());
        steps.go_down(false, 0.5);
        assert!(steps.still_fades().is_zero(), "nothing was to be heard");
        steps.go_down(true, 0.5);
        let down = steps.down;
        assert!(steps.still_fades() > Duration::from_millis(100));
        // Told again once the next song is here, it fades already.
        steps.go_down(false, 0.5);
        assert_eq!(steps.down, down);
        steps.down = Some(Instant::now());
        assert!(steps.still_fades().is_zero());
    }

    #[test]
    fn a_jump_the_output_did_not_live_to_see_is_made_on_the_next_one() {
        let secs = Duration::from_secs_f32;
        let mut steps = Steps::default();
        steps.look(Some(secs(10.)));
        assert_eq!(steps.place(Some(secs(10.))), Some(secs(10.)));
        // Put on again for it, the song is at its beginning.
        steps.miss(secs(90.), Duration::ZERO);
        steps.look(Some(Duration::ZERO));
        assert_eq!(steps.place(Some(Duration::ZERO)), Some(secs(90.)));
        assert_eq!(steps.place(None), None, "the song is no more");
        // The output only took its time: the song is where the player has it.
        steps.look(Some(secs(90.1)));
        assert_eq!(steps.place(Some(secs(90.1))), Some(secs(90.1)));
    }

    #[test]
    fn many_skips_in_a_row_make_sure_of_the_output() {
        let start = Some(Duration::ZERO);
        let mut steps = Steps::default();
        steps.look(Some(Duration::from_secs(10)));
        steps.begin_softly(0.5);
        steps.look(start);
        steps.begin_softly(0.5);
        steps.look(start);
        assert!(steps.let_fade(true, false), "it read a moment ago");
        assert!(!steps.let_fade(false, false), "but who knows, once the song has come");
        steps.begin_softly(0.5);
        steps.look(start);
        assert!(!steps.let_fade(true, false));
        steps.look(Some(Duration::from_millis(50)));
        assert!(steps.let_fade(false, false), "one of them sounds");
        // A single song may come as late as it likes.
        steps.begin_softly(0.5);
        (0..100).for_each(|_| steps.look(None));
        assert!(steps.let_fade(false, false));
        assert!(!steps.let_fade(false, true) && !steps.let_fade(true, true), "taken up within, it is waited for");
    }

    #[test]
    fn a_song_waits_for_a_fade_to_begin_further_on_only_if_the_output_reads() {
        let mut steps = Steps::default();
        steps.look(Some(Duration::from_secs(10)));
        assert!(steps.reads());
        // It is told to fade out, and the next one takes longer than that.
        steps.go_down(true, 0.5);
        (0..4).for_each(|_| steps.look(None));
        assert!(steps.reads(), "it still fades");
        steps.down = Some(Instant::now());
        assert!(!steps.reads(), "nobody has looked for a while");
        steps.look(Some(Duration::from_secs(1)));
        assert!(steps.reads());
    }

    #[test]
    fn an_output_is_doubted_until_it_got_on_without_the_sound_system() {
        let mut steps = Steps::default();
        steps.doubt();
        (1..=9).for_each(|n| steps.look(Some(Duration::from_millis(n * 100))));
        // A pause shows nothing, however long it is.
        (0..100).for_each(|_| steps.look(None));
        assert!(steps.are_doubtful() && !steps.are_stuck());
        steps.look(Some(Duration::from_secs(1)));
        assert!(!steps.are_doubtful());
    }

    #[test]
    fn the_speakers_do_not_take_over_from_headphones() {
        let place = |kind| Place { key: "out".into(), name: "out".into(), kind };
        let stops = [Kind::Headphones, Kind::Speakers, Kind::Other].map(|kind| stops_with(Some(&place(kind)), true));
        assert_eq!(stops, [true, false, true], "a converter may have headphones on it");
        assert!(!stops_with(Some(&place(Kind::Headphones)), false) && !stops_with(None, true));
    }

    #[test]
    fn a_song_that_ends_as_the_output_goes_is_not_played_again() {
        assert!(is_over(0, false) && !is_over(1, false));
        assert!(is_over(1, true) && !is_over(2, true), "the next one has joined on");
    }

    #[test]
    fn the_song_is_left_where_it_was() {
        let secs = Duration::from_secs_f32;
        let playing = Scene { playing: true, loading: false, wanted: None, heard: Some(secs(83.7)), resume_at: None, stops: false };
        assert_eq!(playing.left(), (true, Some(83)));
        assert_eq!(Scene { playing: false, ..playing }.left(), (false, Some(83)), "paused, it stays so");
        assert_eq!(Scene { stops: true, ..playing }.left(), (false, Some(83)), "the headphones went");
        // In a crossfade the player tells the place of the one that comes in.
        assert_eq!(Scene { heard: Some(secs(0.4)), ..playing }.left(), (true, None));
        // On its way, over whatever was heard before.
        let loading = Scene { playing: false, loading: true, wanted: Some(20), ..playing };
        assert_eq!(loading.left(), (true, Some(20)));
        // Not played yet since the app started.
        let untouched = Scene { playing: false, heard: None, resume_at: Some(41), ..playing };
        assert_eq!(untouched.left(), (false, Some(41)));
    }
}
