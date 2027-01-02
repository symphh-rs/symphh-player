//! The queue: what goes in and out of it, also in a song's last seconds, when
//! the next one is in the player already.

use super::*;
use crate::order::{Id, Order, Places};

/// How long, in seconds, the playing song takes to fade into itself where it
/// is put on again.
const SEAM: f32 = 0.03;
/// With less than this many seconds left of the playing song, the one behind
/// it stays in the player.
const TOO_LATE: f32 = 0.5;

/// What a click on the song at `n` of a list comes to.
#[derive(Debug, PartialEq)]
enum Click {
    /// Play these, from the one at this place.
    Play(Vec<usize>, usize),
    Next(usize),
}

impl Click {
    fn on(list: Vec<usize>, n: usize, plays: TapPlays, nothing_queued: bool) -> Option<Self> {
        let song = *list.get(n)?;
        Some(match plays {
            TapPlays::List => Self::Play(list, n),
            TapPlays::Next if !nothing_queued => Self::Next(song),
            TapPlays::One | TapPlays::Next => Self::Play(vec![song], 0),
        })
    }
}

/// What a click plays. A group is not given all of a list for a click on one
/// of its songs.
fn plays_for(chosen: TapPlays, in_group: bool) -> TapPlays {
    match chosen {
        TapPlays::List if in_group => TapPlays::One,
        chosen => chosen,
    }
}

impl Shell {
    /// The song at `n` of a list was clicked, this many times in a row by now.
    pub(super) fn clicked(
        &mut self,
        list: Vec<usize>,
        n: usize,
        clicks: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match Click::on(list, n, plays_for(self.own.tap_plays, self.shares()), self.queue.is_empty()) {
            Some(Click::Play(songs, at)) => self.play(songs, at, window, cx),
            // The second click of a double click: once is enough.
            Some(Click::Next(_)) if clicks > 1 => {}
            Some(Click::Next(song)) => {
                let place = if self.company.leads() { "Next in your own queue" } else { "Next" };
                self.notice = Some(format!("{place}: {}", self.library.tracks[song].title));
                self.enqueue(vec![song], true, window, cx);
                // Somebody would be lost by it, and that is asked about first.
                if self.company.doubt.is_some() {
                    self.notice = None;
                }
            }
            None => {}
        }
    }

    fn places(&self) -> Places {
        Places { position: self.position, next_up: self.next_up, asked: self.asked }
    }

    /// Change the queue, with the places in it kept track of.
    pub(super) fn rearrange(&mut self, change: impl FnOnce(&mut Places, &mut Vec<Entry>)) {
        let mut places = self.places();
        change(&mut places, &mut self.queue);
        Places { position: self.position, next_up: self.next_up, asked: self.asked } = places;
        self.queue_rev += 1;
    }

    /// Make the song at this place the current one, as the queue goes on.
    pub(super) fn go_on_to(&mut self, next: usize) {
        let mut places = self.places();
        let asked = places.go_on_to(next);
        (self.position, self.asked) = (places.position, places.asked);
        if let Some(song) = self.queue.get(next).filter(|_| asked) {
            self.heard.asked_for(song.id);
        }
    }

    /// The same for one that is put on by hand.
    pub(super) fn jump_to(&mut self, position: usize) {
        let mut places = self.places();
        places.jump_to(position);
        (self.position, self.asked) = (places.position, places.asked);
    }

    /// Which queue position follows the current one. `auto` is for a track
    /// ending on its own; a skip by hand ignores repeat-one and the stop options.
    pub(super) fn pick_next(&mut self, auto: bool) -> Option<usize> {
        if auto && self.stops_here() {
            return None;
        }
        let queue = order::ids(&self.queue);
        let heard = std::mem::take(&mut self.heard);
        let next = self.places().follower(&self.order(&queue, &heard), auto, |below| self.random(below));
        self.heard = heard;
        next
    }

    /// What decides which song follows.
    fn order<'a>(&self, queue: &'a [Id], heard: &'a Heard) -> Order<'a> {
        let (once, repeat) = (self.own.shuffle_once, self.settings.playback.repeat);
        Order { queue, heard, shuffle: self.shuffle, once, repeat }
    }

    /// The song that is on has its turn.
    pub(super) fn note_heard(&mut self) {
        if let Some(playing) = self.queue.get(self.position) {
            self.heard.began(playing.id, &order::ids(&self.queue));
        }
    }

    /// Whether the music is to stop when the current track ends.
    pub(super) fn stops_here(&self) -> bool {
        self.stop_after || self.sleep_after_track
    }

    /// Add library tracks to the queue: right after the playing track, or at
    /// the end. Where somebody who listens along would be lost by them, that is
    /// asked about first.
    pub(super) fn enqueue(&mut self, tracks: Vec<usize>, next: bool, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(lost) = self.lost_by(&tracks) {
            self.ask_to_lose(lost, &tracks, next, cx);
        } else {
            self.add_to_queue(tracks, next, window, cx);
        }
    }

    /// The same without asking. With nothing queued, they start playing.
    pub(super) fn add_to_queue(&mut self, tracks: Vec<usize>, next: bool, window: &mut Window, cx: &mut Context<Self>) {
        if tracks.is_empty() || self.give_group(&tracks, self.queue.is_empty(), next, cx) {
            return;
        }
        if self.queue.is_empty() {
            self.play(tracks, 0, window, cx);
            return;
        }
        let added: Vec<Entry> = tracks
            .into_iter()
            .map(|i| {
                let mut track = self.library.tracks[i].clone();
                track.cover = self.library.cover_of(i).cloned();
                track.into()
            })
            .collect();
        // While somebody else chooses the songs, this is for afterwards.
        if let Some(own) = self.company.kept_mut() {
            own.put_in(added, next);
            self.queue_rev += 1;
            cx.notify();
            return;
        }
        self.rearrange(|places, queue| match next {
            true => places.play_next(queue, added),
            false => queue.extend(added),
        });
        self.plan_next(cx);
        cx.notify();
    }

    fn next_stays(&self) -> bool {
        self.places().next_stays(&self.order(&order::ids(&self.queue), &self.heard))
    }

    /// Whether it is still open what follows the current track. It is not once
    /// that is lined up in the player, unless another one is to follow by now:
    /// then it is taken out again.
    pub(super) fn plan_is_open(&mut self, cx: &App) -> bool {
        if !self.gapless_queued {
            return true;
        }
        let stops = self.stops_here();
        if !stops && self.next_stays() {
            return false;
        }
        if self.unline(cx) {
            return true;
        }
        // It plays all the same, so what is to follow comes after it.
        if let Some(next) = self.next_up.filter(|_| !stops) {
            self.rearrange(|places, queue| places.move_up(queue, next));
        }
        false
    }

    /// Take the lined-up track out of the player. It only goes together with
    /// the playing one, which is therefore put on again where it is, and fades
    /// into itself there. False when that cannot be: it has not all arrived, is
    /// as good as over, or its output is gone.
    pub(super) fn unline(&mut self, cx: &App) -> bool {
        let (Some(player), Some(track)) = (&self.player, self.current()) else { return false };
        // Nothing reads the song any more, and seeking would wait for that.
        if self.may_have_stopped() {
            return false;
        }
        let opened = match (&track.locator, &self.playing_song) {
            (Locator::File(path), _) => Audio::from_file(path),
            (_, Some(song)) if song.is_here() => song.open(),
            _ => return false,
        };
        let audio = match opened {
            Ok(audio) => audio,
            Err(err) => {
                log::warn!("putting the playing track on again: {err:#}");
                return false;
            }
        };
        let at = player.position();
        let length = audio.total().unwrap_or(Duration::from_secs(track.secs as u64));
        let left = length.saturating_sub(at).as_secs_f32() / self.speed().max(0.25);
        // With one track left in the player the next one sounds already, and
        // the place is its own.
        if left < TOO_LATE || player.loaded() < 2 {
            return false;
        }
        let gain = self.gain_here();
        // It is the same song on both sides of this: one that faded out first
        // would be heard twice.
        player.set_cuts(0., 0.);
        if self.playing {
            player.play(audio, gain, SEAM);
        } else {
            // Nothing of this is to be heard. The level is left low, as by a
            // pause, for the fade when the music goes on.
            player.set_volume(0.);
            player.play(audio, gain, 0.);
            player.fade_to(0., 0.);
        }
        if let Err(err) = self.seek_to(at) {
            log::warn!("putting the playing track on again: {err:#}");
        }
        self.set_cuts();
        if let (Some(player), false) = (&self.player, self.playing) {
            player.pause();
            self.apply_volume(single(self.volume.read(cx).value()));
        }
        self.gapless_queued = false;
        self.lined_up = None;
        self.next_up = None;
        true
    }
}

#[cfg(test)]
mod tests {
    use super::{Click, TapPlays, plays_for};

    #[test]
    fn a_click_does_what_was_chosen() {
        let list = vec![7, 3, 9, 3];
        let on = |n, plays, nothing_queued| Click::on(list.clone(), n, plays, nothing_queued);
        for nothing_queued in [true, false] {
            assert_eq!(on(3, TapPlays::List, nothing_queued), Some(Click::Play(list.clone(), 3)));
            assert_eq!(on(2, TapPlays::One, nothing_queued), Some(Click::Play(vec![9], 0)));
            assert_eq!(on(4, TapPlays::One, nothing_queued), None, "the list got shorter meanwhile");
        }
        assert_eq!(on(1, TapPlays::Next, false), Some(Click::Next(3)));
        assert_eq!(on(1, TapPlays::Next, true), Some(Click::Play(vec![3], 0)), "there is none it could follow");
    }

    #[test]
    fn a_group_is_given_the_song_and_not_the_list() {
        assert_eq!(plays_for(TapPlays::List, true), TapPlays::One);
        assert_eq!(plays_for(TapPlays::List, false), TapPlays::List);
        assert_eq!([TapPlays::One, TapPlays::Next].map(|plays| plays_for(plays, true)), [TapPlays::One, TapPlays::Next]);
    }
}
