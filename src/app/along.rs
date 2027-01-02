//! Listening along: who else on the same server has a song on, the button and
//! the panel that show them, and playing what one of them plays. They choose
//! the songs; one's own queue is put aside, and comes back afterwards.

use std::time::Instant;

use symphh_engine::along::{Along, Here, Sound, Step};
use symphh_engine::sources::{Listener, Watch};

use super::*;
use crate::order::Places;

/// How often a server is asked who listens: now and then, for the button in
/// the title bar; while the panel is open; and while somebody is listened
/// along with, when all that they do is to be done here as well.
const NOW_AND_THEN: Duration = Duration::from_secs(20);
const WHILE_LOOKED_AT: Duration = Duration::from_secs(3);
const WHILE_ALONG: Duration = Duration::from_secs(1);
/// The same while it is paused here.
const WHILE_PAUSED: Duration = Duration::from_secs(5);
/// A server that cannot say, or that did not answer twice in a row.
const CANNOT_SAY: Duration = Duration::from_secs(5 * 60);
const OUT_OF_REACH: Duration = Duration::from_secs(60);
/// Somebody this few seconds from one's own place in the same song listens
/// along: a pause or a skip of one's own takes them a moment.
const WITH_ME: f32 = 2.5;
/// Somebody who is this little into a song that was as good as over here has
/// it on once more. It takes no longer to hear of that.
const JUST_BEGUN: Duration = Duration::from_secs(10);
/// They are taken to do so for this long after they were last seen to: the
/// server is asked only now and then, and just after a new song began here they
/// are still on the one before.
const STILL_WITH_ME: Duration = Duration::from_secs(45);

#[derive(Default)]
pub(super) struct Company {
    /// Who has a song on, by the source they were seen on.
    people: HashMap<String, Vec<Listener>>,
    asked: HashMap<String, Asking>,
    /// Who was seen to listen along with the user, by source and name, and when.
    beside: HashMap<(String, String), Instant>,
    /// Whether the panel is open.
    pub(super) open: bool,
    following: Option<Following>,
    /// Songs that wait for an answer before they go into the queue.
    pub(super) doubt: Option<Doubt>,
}

/// What came of asking a server.
struct Asking {
    /// As it was then: a source whose address was changed is another server.
    kind: SourceKind,
    when: Instant,
    /// The answer is yet to come.
    busy: bool,
    watch: Option<Arc<Watch>>,
    cannot_say: bool,
    /// How many times in a row there was no answer.
    failed: u32,
    /// Somebody on it has just been joined: ask again as soon as may be.
    at_once: bool,
}

/// Somebody who is listened along with, and what was on here before.
struct Following {
    along: Along,
    kept: Kept,
}

/// One's own queue while somebody else chooses the songs.
pub(super) struct Kept {
    pub(super) queue: Vec<Entry>,
    pub(super) position: usize,
    pub(super) elapsed: u32,
    /// How many songs behind that one were asked for with Play next.
    pub(super) asked: usize,
    /// Which of them were on.
    pub(super) heard: Heard,
}

impl Kept {
    /// Put songs in for afterwards: to be `next` then, or behind all others.
    pub(super) fn put_in(&mut self, songs: Vec<Entry>, next: bool) {
        // With no song to follow they are the queue themselves.
        if !next || self.queue.is_empty() {
            self.queue.extend(songs);
            return;
        }
        let mut places = Places { position: self.position, next_up: None, asked: self.asked };
        places.play_next(&mut self.queue, songs);
        self.asked = places.asked;
    }
}

/// Songs that were to go into the queue, and who would be lost by them.
pub(super) struct Doubt {
    lost: Lost,
    songs: Vec<TrackKey>,
    /// Right after the playing one, and not at the end.
    next: bool,
}

/// Who would be lost by songs that are about to go into the queue: they listen
/// along on a server, and some of the songs are not from there.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Lost {
    names: Vec<String>,
    /// How many songs they cannot hear, of how many.
    strange: usize,
    all: usize,
}

impl Lost {
    /// `names` listen along with what plays from `source`.
    fn by<'a>(names: Vec<String>, source: &str, songs: impl IntoIterator<Item = &'a Track>) -> Option<Self> {
        let (mut strange, mut all) = (0, 0);
        for song in songs {
            all += 1;
            strange += usize::from(song.source_id != source);
        }
        (strange > 0 && !names.is_empty()).then_some(Self { names, strange, all })
    }

    pub(super) fn title(&self) -> String {
        let name = |n: usize| shortened(&self.names[n], 14);
        match self.names.len() {
            1 => format!("{} is listening with you", name(0)),
            2 => format!("{} and {} are listening with you", name(0), name(1)),
            many => format!("{} and {} others are listening with you", name(0), many - 1),
        }
    }

    pub(super) fn text(&self) -> String {
        let (what, when) = match (self.strange, self.all) {
            (1, 1) => ("This song is".to_string(), "it comes"),
            (1, all) => (format!("1 of these {all} songs is"), "it comes"),
            (strange, all) if strange == all => ("These songs are".to_string(), "one comes"),
            (strange, all) => (format!("{strange} of these {all} songs are"), "one comes"),
        };
        let who = match &self.names[..] {
            [one] => format!("{} can't hear it and stops", shortened(one, 14)),
            _ => "they can't hear it and stop".to_string(),
        };
        format!("{what} from another source. When {when} on, {who} listening along.")
    }
}

impl Company {
    /// Whether somebody else chooses the songs.
    pub(super) fn leads(&self) -> bool {
        self.following.is_some()
    }

    /// The source that whoever chooses the songs was seen on.
    pub(super) fn source(&self) -> Option<&str> {
        self.following.as_ref().map(|f| f.along.theirs().source_id.as_str())
    }

    /// Whether the song is silent because they have paused it.
    pub(super) fn has_paused(&self) -> bool {
        self.following.as_ref().is_some_and(|f| f.along.theirs().paused && !f.along.paused_here())
    }

    /// How far into their song they are at this moment.
    pub(super) fn place(&self) -> Option<Duration> {
        self.following.as_ref().map(|f| f.along.place(Instant::now()))
    }

    pub(super) fn kept(&self) -> Option<&Kept> {
        self.following.as_ref().map(|f| &f.kept)
    }

    pub(super) fn kept_mut(&mut self) -> Option<&mut Kept> {
        self.following.as_mut().map(|f| &mut f.kept)
    }

    /// Whether there would be something to hear of them: neither they nor the
    /// user have paused it. `None` with nobody to listen along with.
    fn goes_on(&self) -> Option<bool> {
        self.following.as_ref().map(|f| !f.along.theirs().paused && !f.along.paused_here())
    }

    /// Stay silent until Play is pressed, whatever they do.
    pub(super) fn stay_paused(&mut self) {
        if let Some(following) = &mut self.following {
            following.along.pause_here(true);
        }
    }

    /// There is an output again. A song that did not start without one has not
    /// failed, and is put on at once.
    pub(super) fn try_again(&mut self) {
        if let Some(following) = &mut self.following {
            let paused = following.along.paused_here();
            following.along.pause_here(paused);
        }
    }

    fn is_with(&self, listener: &Listener) -> bool {
        self.following.as_ref().is_some_and(|f| same_person(f.along.theirs(), listener))
    }

    /// Whether this source is to be asked again.
    fn is_due(&self, source: &SourceConfig, now: Instant) -> bool {
        let Some(asked) = self.asked.get(&source.id).filter(|asked| asked.kind == source.kind) else { return true };
        let along = self.following.as_ref().filter(|f| f.along.theirs().source_id == source.id);
        let every = match along {
            _ if asked.at_once => Duration::ZERO,
            _ if asked.cannot_say => CANNOT_SAY,
            Some(following) if following.along.paused_here() => WHILE_PAUSED,
            Some(_) => WHILE_ALONG,
            None if asked.failed > 1 => OUT_OF_REACH,
            None if self.open => WHILE_LOOKED_AT,
            None => NOW_AND_THEN,
        };
        !asked.busy && now.saturating_duration_since(asked.when) >= every
    }

    /// Somebody was seen to listen along with the user.
    fn saw_with_me(&mut self, listener: &Listener, now: Instant) {
        self.beside.insert((listener.source_id.clone(), listener.user.clone()), now);
    }

    /// Who listens along with the user to what plays from `source`, by name.
    fn with_me(&self, source: &str, now: Instant) -> Vec<String> {
        let still = |seen: &Instant| now.saturating_duration_since(*seen) < STILL_WITH_ME;
        let here = self.beside.iter().filter(|((on, _), seen)| on == source && still(seen));
        let mut names: Vec<String> = here.map(|((_, user), _)| user.clone()).collect();
        names.sort_by_key(|name| (name.to_lowercase(), name.clone()));
        names
    }
}

fn same_person(one: &Listener, other: &Listener) -> bool {
    one.source_id == other.source_id && one.user == other.user
}

/// One entry for each person, by name. Somebody with a song on in two places
/// is shown with the one that plays.
fn one_each<'a>(listeners: impl Iterator<Item = &'a Listener>) -> Vec<&'a Listener> {
    let mut all: Vec<&Listener> = listeners.collect();
    all.sort_by_key(|l| (l.user.to_lowercase(), l.user.as_str(), l.source_id.as_str(), l.paused));
    all.dedup_by(|next, kept| same_person(next, kept));
    all
}

/// Whether they have gone on from a song: to another, or to the same one again
/// where they have it on repeat.
fn is_their_next(step: &Step) -> bool {
    match step {
        Step::Start => true,
        Step::Seek(to) => *to < JUST_BEGUN,
        _ => false,
    }
}

/// What the interface shows of somebody.
fn shown(listener: &Listener) -> (&str, TrackKey, bool) {
    (&listener.user, listener.track.key(), listener.paused)
}

impl Shell {
    /// One's own queue, also while somebody else chooses the songs.
    pub(super) fn own_queue(&self) -> &[Entry] {
        self.kept().map_or(&self.queue, |kept| &kept.queue)
    }

    /// One's own queue while it is put aside, for somebody else's songs or for
    /// those of a group.
    pub(super) fn kept(&self) -> Option<&Kept> {
        self.company.kept().or(self.circle.kept())
    }

    /// The speed songs play at: theirs, while somebody is listened along with,
    /// and their own in a group.
    pub(super) fn speed(&self) -> f32 {
        if self.shares() {
            return 1.;
        }
        let theirs = self.company.following.as_ref().map(|f| f.along.theirs().speed);
        theirs.unwrap_or(self.settings.playback.speed)
    }

    // ---- Who listens ---------------------------------------------------

    /// The sources that are asked who listens and which groups there are, as
    /// `to_ask` says: somebody may be listening to the song that is on, too.
    pub(super) fn asked_sources(&self) -> Vec<&SourceConfig> {
        let playing = self.current().map(|track| track.source_id.as_str());
        to_ask(&self.settings, &self.sources, &[playing, self.company.source(), self.circle.source()])
    }

    /// Everybody else with a song on where one looks, and whoever is listened
    /// along with.
    fn people(&self) -> Vec<&Listener> {
        let seen = self.company.people.iter().filter(|(source, _)| self.shows(source)).flat_map(|(_, all)| all);
        let mut people = one_each(seen);
        // Between two songs the server does not list them.
        if let Some(theirs) = self.company.following.as_ref().map(|f| f.along.theirs())
            && !people.iter().any(|listener| same_person(listener, theirs))
        {
            people.push(theirs);
        }
        people
    }

    /// Ask the servers whose turn it is who listens to what.
    pub(super) fn ask_who_listens(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let now = Instant::now();
        let due: Vec<SourceConfig> = self
            .asked_sources()
            .into_iter()
            .filter(|source| matches!(source.kind, SourceKind::Subsonic { .. }) && self.company.is_due(source, now))
            .cloned()
            .collect();
        for source in due {
            let before = self.company.asked.remove(&source.id).filter(|asked| asked.kind == source.kind);
            let (watch, failed) = before.map_or((None, 0), |before| (before.watch, before.failed));
            let asked = Asking { kind: source.kind.clone(), when: now, busy: true, watch: None, cannot_say: false, failed, at_once: false };
            self.company.asked.insert(source.id.clone(), asked);
            let id = source.id.clone();
            let asking = cx.background_executor().spawn(async move {
                let watch = match watch {
                    Some(watch) => watch,
                    None => match Watch::on(&source)? {
                        Some(watch) => Arc::new(watch),
                        None => return Ok(None),
                    },
                };
                let listeners = watch.listeners()?;
                anyhow::Ok(Some((watch, listeners)))
            });
            cx.spawn_in(window, async move |this, cx| {
                let answer = asking.await;
                this.update_in(cx, |this, window, cx| this.told_who_listens(&id, now, answer, window, cx)).ok();
            })
            .detach();
        }
    }

    fn told_who_listens(
        &mut self,
        source: &str,
        when: Instant,
        answer: anyhow::Result<Option<(Arc<Watch>, Vec<Listener>)>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // The source was changed while it was asked.
        let Some(asked) = self.company.asked.get_mut(source).filter(|asked| asked.when == when) else { return };
        asked.busy = false;
        let listeners = match answer {
            Ok(Some((watch, listeners))) => {
                asked.watch = Some(watch);
                asked.failed = 0;
                listeners
            }
            Ok(None) => {
                asked.cannot_say = true;
                Vec::new()
            }
            Err(err) => {
                asked.failed += 1;
                if asked.failed == 1 {
                    log::warn!("asking a server who listens: {err:#}");
                    return;
                }
                Vec::new()
            }
        };
        let before = self.company.people.remove(source).unwrap_or_default();
        let listeners: Vec<Listener> =
            listeners.into_iter().map(|listener| self.with_known_song(listener, &before)).collect();
        if self.company.open || !before.iter().map(shown).eq(listeners.iter().map(shown)) {
            cx.notify();
        }
        for listener in &listeners {
            if self.is_with_me(listener) {
                self.company.saw_with_me(listener, Instant::now());
            }
        }
        let speed = self.speed();
        if let Some(following) = &mut self.company.following {
            following.along.hear(&listeners);
        }
        self.company.people.insert(source.to_string(), listeners);
        if self.speed() != speed {
            self.apply_speed();
            cx.notify();
        }
        self.keep_along(window, cx);
    }

    /// Their song as the library here has it, with its cover. `before` is who
    /// was listening when the server was last asked: most still hear the same.
    fn with_known_song(&self, mut listener: Listener, before: &[Listener]) -> Listener {
        let key = listener.track.key();
        if let Some(before) = before.iter().find(|before| before.track.cover.is_some() && before.track.key() == key) {
            listener.track = before.track.clone();
            return listener;
        }
        let mut out_of_sight = self.songs_out_of_sight(&key.source_id, &HashSet::from([&key.locator]));
        if let Some(known) = out_of_sight.remove(&key.locator) {
            listener.track = known;
            return listener;
        }
        let in_library = self.library.by_key.get(&key).copied();
        let known = in_library.map(|i| &self.library.tracks[i]).filter(|track| track.key() == key);
        let known = known.or_else(|| self.synced.get(&listener.source_id)?.iter().find(|track| track.key() == key));
        if let Some(known) = known {
            listener.track = known.clone();
        }
        let track = &mut listener.track;
        if let Some(cover) = in_library.and_then(|i| self.library.cover_of(i)) {
            track.cover = Some(cover.clone());
        } else if track.cover.is_none() {
            let album = self.library.albums.iter().find(|a| a.title == track.album && a.artist == track.album_artist);
            track.cover = album.and_then(|album| album.cover.clone());
        }
        listener
    }

    /// Whether somebody hears what is heard here, at the same place: they
    /// listen along, with the user or with the same person. To follow them in
    /// turn would leave nobody to choose the songs.
    fn is_with_me(&self, listener: &Listener) -> bool {
        let same_song = self.current().is_some_and(|track| track.key() == listener.track.key());
        let place = listener.place(Instant::now()).as_secs_f32();
        self.listening.is_some() && same_song && (place - self.exact_position()).abs() < WITH_ME
    }

    /// Who would be lost by these songs of the library, were they put in the
    /// queue. Nobody is by one's own queue while somebody else chooses the songs.
    pub(super) fn lost_by(&self, places: &[usize]) -> Option<Lost> {
        let source = &self.current().filter(|_| !self.company.leads())?.source_id;
        let songs = places.iter().filter_map(|&place| self.library.tracks.get(place));
        Lost::by(self.company.with_me(source, Instant::now()), source, songs)
    }

    // ---- Playing along -------------------------------------------------

    /// Play what they play from now on, from the place they have reached.
    fn listen_along(&mut self, listener: Listener, window: &mut Window, cx: &mut Context<Self>) {
        self.company.open = false;
        cx.notify();
        if self.is_with_me(&listener) {
            return;
        }
        self.leave_group(window, cx);
        self.stir();
        // The name asked for the queue.
        self.stop_asking(window, cx);
        let kept = match self.company.following.take() {
            // From one person to another: the queue kept is still one's own.
            Some(before) => before.kept,
            None => Kept {
                // While a song is on its way, its place is where it is to start.
                elapsed: if self.loading { self.pending_seek.unwrap_or(0) } else { self.exact_position() as u32 },
                position: self.position,
                asked: self.asked,
                heard: std::mem::take(&mut self.heard),
                queue: std::mem::take(&mut self.queue),
            },
        };
        // What was heard of them may be some seconds old. Ask at once.
        if let Some(asked) = self.company.asked.get_mut(&listener.source_id) {
            asked.at_once = true;
        }
        self.company.following = Some(Following { along: Along::with(listener, Instant::now()), kept });
        self.apply_speed();
        self.queue_scroll.scroll_to_item(0, ScrollStrategy::Top);
        self.show_theirs(cx);
        self.keep_along(window, cx);
    }

    /// Nobody else chooses the songs any more: what was kept is handed back.
    pub(super) fn end_along(&mut self) -> Option<Kept> {
        let following = self.company.following.take()?;
        self.apply_speed();
        Some(following.kept)
    }

    /// Stop listening along. One's own queue is back, paused where it was.
    pub(super) fn leave_along(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.stop();
        let Some(kept) = self.end_along() else { return };
        self.take_back(kept, window, cx);
    }

    /// One's own queue is the one that plays again, paused where it was.
    pub(super) fn take_back(&mut self, kept: Kept, window: &mut Window, cx: &mut Context<Self>) {
        (self.queue, self.heard) = (kept.queue, kept.heard);
        (self.position, self.asked) = (kept.position, kept.asked);
        self.queue_rev += 1;
        self.begin_track(cx);
        self.put_at(kept.elapsed);
        self.queue_scroll.scroll_to_item(self.position, ScrollStrategy::Top);
        // Meanwhile covers may have arrived, and sources been switched off.
        self.adopt_queue_covers();
        self.drop_hidden_songs(window, cx);
        self.publish_media();
        cx.notify();
    }

    /// Their song is the whole queue.
    fn put_theirs(&mut self) {
        let Some(following) = &self.company.following else { return };
        self.queue = vec![following.along.theirs().track.clone().into()];
        (self.position, self.asked) = (0, 0);
        self.queue_rev += 1;
        self.resume_at = None;
    }

    /// Show their song without playing it.
    fn show_theirs(&mut self, cx: &mut Context<Self>) {
        // The one before is left for another, as with a skip.
        self.make_way(false);
        self.put_away();
        self.put_theirs();
        self.begin_track(cx);
        self.elapsed = self.company.place().unwrap_or_default().as_secs() as u32;
        self.publish_media();
        cx.notify();
    }

    /// Do here what they have done. Called ten times a second, and whenever
    /// something was heard of them.
    pub(super) fn keep_along(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // Nothing can be put on with no output. What they play once there is
        // one starts then, unless it is paused.
        if self.gone.is_some() {
            if let Some(on) = self.company.goes_on().filter(|on| *on != self.is_going()) {
                self.set_going(on);
                cx.notify();
            }
            return;
        }
        // Putting on or moving a song may wait on an output that is gone. A
        // song that plays soon shows whether it is.
        if self.has_stopped() || self.playing && self.may_have_stopped() {
            return;
        }
        let player = self.player.as_ref().filter(|player| !player.finished());
        let sound = match player {
            _ if self.loading => Sound::Coming,
            None => Sound::Nothing,
            Some(_) if !self.playing => Sound::Paused,
            Some(player) if player.waiting() => Sound::Coming,
            Some(_) => Sound::Playing,
        };
        let here =
            Here { song: self.current().map(Track::key), at: player.map(Player::position).unwrap_or_default(), sound };
        let fade = self.settings.playback.fade_on_pause;
        let ends = self.current().is_some_and(|track| here.at.as_secs() as u32 + 3 >= track.secs);
        let last = self.stops_here() && self.playing && ends;
        let left_off = self.is_left_off();
        let Some(following) = &mut self.company.following else { return };
        let step = following.along.step(&here, Instant::now());
        // They were a moment ahead: this was to be the last song here.
        if last && is_their_next(&step) {
            self.song_over_along(cx);
            return;
        }
        match step {
            Step::Keep => {}
            Step::Show => self.show_theirs(cx),
            // The same song, whose output was gone: it is still listened to.
            Step::Start if left_off && here.song.as_ref() == Some(&following.along.theirs().track.key()) => {
                self.take_up(cx);
            }
            Step::Start => {
                self.put_theirs();
                self.start_current(window, cx);
            }
            Step::Seek(to) => self.move_to(to, cx),
            // Not here yet: it is put on when they go on.
            Step::Pause if self.loading => self.show_theirs(cx),
            Step::Pause => self.switch_sound(fade, window, cx),
            Step::GoOn(from) => {
                self.move_to(from, cx);
                self.switch_sound(fade, window, cx);
            }
            Step::Leave => {
                let Listener { user, source_id, .. } = following.along.theirs().clone();
                let no_answer = |asked: &Asking| asked.failed > 0 || (asked.busy && asked.when.elapsed() > WHILE_PAUSED);
                let lost = self.company.asked.get(&source_id).is_some_and(no_answer);
                self.leave_along(window, cx);
                let why = if lost { "The server cannot be reached".into() } else { format!("{user} has stopped listening") };
                self.notice = Some(format!("{why}. Your own queue is back."));
            }
        }
    }

    fn move_to(&mut self, place: Duration, cx: &mut Context<Self>) {
        // They are caught up with once there is an output again.
        if self.is_cut_off(cx) {
            return;
        }
        match self.seek_to(place) {
            Ok(()) => {
                self.elapsed = place.as_secs() as u32;
                if let Some(listening) = &mut self.listening {
                    listening.moved_to(place);
                }
            }
            Err(err) => {
                log::warn!("going to where they are: {err:#}");
                self.is_silenced(cx);
            }
        }
        self.publish_media();
        cx.notify();
    }

    /// Play or Pause while listening along. A pause is one's own; going on
    /// lands where they are by then. False when nobody is listened along with.
    pub(super) fn toggle_along(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let sounds = self.is_going() || self.loading;
        let fade = self.settings.playback.fade_on_pause;
        let Some(following) = &mut self.company.following else { return false };
        if sounds {
            self.pause_along(fade, window, cx);
        } else if following.along.paused_here() {
            following.along.pause_here(false);
            self.stir();
            self.keep_along(window, cx);
            cx.notify();
        }
        // Otherwise they have paused it, or are between two songs.
        true
    }

    /// Stay silent until Play is pressed, whatever they do. Also where nothing
    /// sounds just now because they have paused: when they go on, it does not
    /// here, as after headphones were pulled out.
    pub(super) fn pause_along(&mut self, fade: bool, window: &mut Window, cx: &mut Context<Self>) {
        if !self.company.leads() {
            return;
        }
        self.company.stay_paused();
        if self.playing && !self.loading {
            self.switch_sound(fade, window, cx);
        }
        // One that is on its way is called off.
        self.keep_along(window, cx);
        cx.notify();
    }

    /// Their song ran out. What comes next is theirs to say, unless this was
    /// the last that was to be heard here.
    pub(super) fn song_over_along(&mut self, cx: &mut Context<Self>) {
        let secs = self.current().map_or(0, |track| track.secs);
        self.stop();
        self.elapsed = secs;
        let asleep = std::mem::take(&mut self.sleep_after_track);
        if asleep {
            self.sleep_choice = 0;
        }
        let last = std::mem::take(&mut self.stop_after) || asleep;
        if let Some(following) = self.company.following.as_mut().filter(|_| last) {
            following.along.pause_here(true);
        }
        self.publish_media();
        cx.notify();
    }

    /// Ask before songs go into the queue that lose somebody.
    pub(super) fn ask_to_lose(&mut self, lost: Lost, tracks: &[usize], next: bool, cx: &mut Context<Self>) {
        // Places in the library may be others by the time there is an answer.
        let songs = tracks.iter().map(|&i| self.library.tracks[i].key()).collect();
        self.company.doubt = Some(Doubt { lost, songs, next });
        cx.notify();
    }

    /// The answer to that.
    fn answer_doubt(&mut self, add: bool, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(doubt) = self.company.doubt.take().filter(|_| add) {
            self.add_to_queue(held_tracks(&self.library, &doubt.songs), doubt.next, window, cx);
        }
        self.focus.focus(window, cx);
        cx.notify();
    }

    // ---- What is seen of it --------------------------------------------

    /// The question whether songs are to go into the queue although somebody
    /// is lost by them. A click beside it leaves them out.
    pub(super) fn lost_dialog(&self, p: Palette, cx: &mut Context<Self>) -> Option<AnyElement> {
        let lost = &self.company.doubt.as_ref()?.lost;
        let button = |id, label| Button::new(id).rounded(ButtonRounded::Size(px(20.))).label(label);
        let no = button("add-not", "Don't add").ghost();
        let yes = button("add-anyway", "Add anyway").primary();
        let card = v_flex()
            .id("lost-card")
            .w(px(440.))
            .p_6()
            .gap_4()
            .rounded(px(28.))
            .bg(p.surface_container_high)
            .on_click(|_, _, cx| cx.stop_propagation())
            .child(div().font_family(DISPLAY_FONT).text_size(px(22.)).line_height(px(28.)).child(lost.title()))
            .child(div().text_sm().text_color(p.on_surface_variant).child(lost.text()))
            .child(
                h_flex()
                    .justify_end()
                    .gap_2()
                    .child(no.on_click(cx.listener(|this, _, window, cx| this.answer_doubt(false, window, cx))))
                    .child(yes.on_click(cx.listener(|this, _, window, cx| this.answer_doubt(true, window, cx)))),
            );
        let scrim = div()
            .id("lost-scrim")
            .absolute()
            .inset_0()
            .occlude()
            .flex()
            .items_center()
            .justify_center()
            .bg(gpui_kit::black().opacity(0.5))
            .on_click(cx.listener(|this, _, window, cx| this.answer_doubt(false, window, cx)))
            .child(card);
        Some(scrim.into_any_element())
    }

    /// The button in the title bar, with how many there are to listen with. It
    /// is always there where there can be groups, and else while somebody has a
    /// song on.
    pub(super) fn company_button(&self, p: Palette, cx: &mut Context<Self>) -> Option<AnyElement> {
        let many = self.people().len() + self.in_groups();
        let tip = if self.has_groups() { "Listen together" } else { "Listening now" };
        (many > 0 || self.has_groups()).then(|| {
            let count = div()
                .absolute()
                .top(px(-3.))
                .right(px(-3.))
                .min_w(px(16.))
                .h(px(16.))
                .px_1()
                .flex()
                .items_center()
                .justify_center()
                .rounded_full()
                .bg(p.primary)
                .text_color(Theme::global(cx).primary_foreground)
                .text_size(px(10.))
                .font_weight(FontWeight::BOLD)
                .child(many.to_string());
            div()
                .relative()
                .flex_none()
                .occlude()
                .child(
                    icon_button("company", Lucide::Users, tip)
                        .selected(self.company.open || self.company.leads() || self.shares())
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.company.open = !this.company.open;
                            // Whoever opens it does not want to wait.
                            this.circle.ask_at_once();
                            cx.notify();
                        })),
                )
                .when(many > 0, |button| button.child(count))
                .into_any_element()
        })
    }

    /// Who listens to what and the groups, under the button. A click beside it
    /// closes it.
    pub(super) fn company_panel(&self, p: Palette, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !self.company.open {
            return None;
        }
        let people = self.people();
        let nobody = people.is_empty();
        // With groups to show, that nobody listens goes without saying.
        let (groups, listening) = (self.groups_part(p, cx), !nobody || !self.has_groups());
        let rows: Vec<_> = people.into_iter().enumerate().map(|(n, listener)| self.person(n, listener, p, cx)).collect();
        Some(
            div()
                .id("company-scrim")
                .absolute()
                .inset_0()
                .occlude()
                .on_click(cx.listener(|this, _, _, cx| {
                    this.company.open = false;
                    cx.notify();
                }))
                .child(
                    v_flex()
                        .id("company-panel")
                        .absolute()
                        .top(px(52.))
                        .right(px(20.))
                        .w(px(400.))
                        .max_h(relative(0.7))
                        .p_4()
                        .gap_2()
                        .rounded(px(20.))
                        .bg(p.surface_container_high)
                        .shadow_lg()
                        .on_click(|_, _, cx| cx.stop_propagation())
                        .child(
                            v_flex()
                                .id("company-list")
                                .flex_1()
                                .min_h_0()
                                .overflow_y_scrollbar()
                                .when(listening, |list| {
                                    let name = div().flex_none().font_family(DISPLAY_FONT).font_weight(FontWeight::MEDIUM);
                                    list.child(name.pb_2().child("Listening now"))
                                        .when(nobody, |list| {
                                            list.child(
                                                div()
                                                    .text_sm()
                                                    .text_color(p.on_surface_variant)
                                                    .child("Nobody else is listening right now."),
                                            )
                                        })
                                        .children(rows)
                                })
                                .when(listening && groups.is_some(), |list| list.child(div().flex_none().h_4()))
                                .children(groups),
                        ),
                )
                .into_any_element(),
        )
    }

    fn person(&self, n: usize, listener: &Listener, p: Palette, cx: &mut Context<Self>) -> Div {
        let track = &listener.track;
        let what = if listener.paused { "Paused" } else { &track.artist };
        let button = Button::new(("listen-along", n)).rounded(ButtonRounded::Size(px(17.))).h(px(34.)).px_3().flex_none();
        let button = if self.company.is_with(listener) {
            button.primary().label("Leave").on_click(cx.listener(|this, _, window, cx| {
                this.company.open = false;
                this.leave_along(window, cx);
            }))
        } else {
            let listener = listener.clone();
            button
                .outline()
                .icon(Icon::new(Lucide::Headphones))
                .label("Listen along")
                .on_click(cx.listener(move |this, _, window, cx| this.listen_along(listener.clone(), window, cx)))
        };
        let end = if !self.company.is_with(listener) && self.is_with_me(listener) {
            div().flex_none().px_3().text_sm().text_color(p.on_surface_variant).child("With you").into_any_element()
        } else {
            button.into_any_element()
        };
        h_flex()
            .h(ROW)
            .flex_none()
            .gap_3()
            .items_center()
            .child(
                div()
                    .flex_none()
                    .when(listener.paused, |cover| cover.opacity(0.55))
                    .child(cover(track.cover.as_ref(), &track.album, px(44.), px(10.))),
            )
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .child(div().text_sm().font_weight(FontWeight::MEDIUM).truncate().child(listener.user.clone()))
                    .child(
                        div()
                            .text_xs()
                            .text_color(p.on_surface_variant)
                            .truncate()
                            .child(format!("{} · {what}", track.title)),
                    ),
            )
            .child(end)
    }

    /// Who is listened along with or the group one is in, and a cross to leave.
    /// `id` tells the one in the player bar from the one on the now-playing page.
    pub(super) fn along_pill(&self, id: &'static str, p: Palette, cx: &mut Context<Self>) -> Option<Div> {
        let (sign, label, tip) = match self.company.following.as_ref().map(|following| following.along.theirs()) {
            Some(theirs) => {
                // The place for it is narrow, and the end of the line is what counts.
                let name = shortened(&theirs.user, 11);
                let label = if theirs.paused { format!("{name} paused") } else { format!("With {name}") };
                (Lucide::Headphones, label, "Stop listening along")
            }
            None => (Lucide::Users, self.group_label()?, "Leave the group"),
        };
        Some(
            h_flex()
                .flex_none()
                .h(px(32.))
                .pl_3()
                .pr_1()
                .gap_1p5()
                .items_center()
                .rounded_full()
                .bg(p.secondary_container)
                .text_color(p.on_secondary_container)
                .text_xs()
                .font_weight(FontWeight::MEDIUM)
                .child(Icon::new(sign).with_size(px(14.)))
                .child(div().flex_none().child(label))
                .child(
                    Button::new(id)
                        .ghost()
                        .xsmall()
                        .rounded(ButtonRounded::Size(px(12.)))
                        .icon(Icon::new(IconName::Close).text_color(p.on_secondary_container))
                        .tooltip(tip)
                        .on_click(cx.listener(|this, _, window, cx| match this.company.leads() {
                            true => this.leave_along(window, cx),
                            false => this.leave_group(window, cx),
                        })),
                ),
        )
    }

    /// The queue beside the player: their song, and one's own for later.
    pub(super) fn along_queue(&self, p: Palette, cx: &mut Context<Self>) -> Option<Div> {
        let following = self.company.following.as_ref()?;
        let name = shortened(&following.along.theirs().user, 24);
        let rows = match following.kept.queue.len().saturating_sub(following.kept.position) {
            0 => 1,
            own => own + 2,
        };
        let list = uniform_list(
            "along-queue",
            rows,
            cx.processor(move |this, range: Range<usize>, _, cx| {
                let p = cx.m3();
                range.map(|n| this.along_row(n, p, cx)).collect::<Vec<_>>()
            }),
        );
        let leave = Button::new("leave-along")
            .primary()
            .rounded(ButtonRounded::Size(px(18.)))
            .h(px(36.))
            .px_4()
            .label("Leave")
            .on_click(cx.listener(|this, _, window, cx| this.leave_along(window, cx)));
        Some(
            panel_frame(
                format!("Listening along with {name}"),
                "They choose the songs. Your own queue is kept.".into(),
                Some(leave.into_any_element()),
                p,
            )
            .child(scrolling_list(list, &self.queue_scroll, p)),
        )
    }

    /// Their song comes first, then a heading, then one's own songs from the
    /// one that was on.
    fn along_row(&self, n: usize, p: Palette, cx: &mut Context<Self>) -> AnyElement {
        if n == 1 {
            let heading = div().text_sm().font_weight(FontWeight::MEDIUM).text_color(p.on_surface_variant);
            return h_flex().h(ROW).px_3().pb_2().items_end().child(heading.child("Yours, when you leave")).into_any_element();
        }
        let track = match n {
            0 => self.current(),
            n => self.company.kept().and_then(|kept| kept.queue.get(kept.position + n - 2)).map(|entry| &entry.track),
        };
        let Some(track) = track else { return div().h(ROW).into_any_element() };
        let theirs = n == 0;
        let row = h_flex()
            .id(("along-row", n))
            .h(ROW)
            .w_full()
            .flex_none()
            .px_3()
            .gap_3()
            .items_center()
            .rounded(px(12.))
            .map(|row| if theirs { row.bg(p.secondary_container) } else { row.opacity(0.5) })
            .child(cover(track.cover.as_ref(), &track.album, px(40.), px(8.)))
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .text_sm()
                            .font_weight(FontWeight::MEDIUM)
                            .truncate()
                            .when(theirs, |title| title.text_color(p.primary))
                            .child(track.title.clone()),
                    )
                    .child(div().text_xs().text_color(p.on_surface_variant).truncate().child(track.artist.clone())),
            )
            .child(
                div().flex_none().text_sm().text_color(p.on_surface_variant).child(match track.secs {
                    0 => "–".to_string(),
                    secs => format_time(secs),
                }),
            );
        if theirs { self.queue_menu(row, 0, cx) } else { row.into_any_element() }
    }
}

#[cfg(test)]
mod tests {
    // Not `super::*`: GPUI has a `test` attribute of its own.
    use super::{
        Along, Asking, Company, Duration, Entry, Following, Heard, Here, Instant, Kept, Listener, Lost, Sound, SourceConfig, SourceKind,
        Step, Track, is_their_next, one_each,
    };

    fn on(source: &str, user: &str, player: &str, paused: bool) -> Listener {
        let track = serde_json::from_value(serde_json::json!({
            "source_id": source, "locator": {"Subsonic": "s1"},
            "title": "Song", "artist": "Art", "album": "Alb", "album_artist": "Art",
            "disc": 1, "number": 1, "secs": 200, "added": 0, "cover": null, "cover_id": null,
        }))
        .unwrap();
        Listener {
            source_id: source.into(),
            user: user.into(),
            player: player.into(),
            track,
            paused,
            at: Duration::ZERO,
            speed: 1.,
            seen: Instant::now(),
            unsure: Duration::ZERO,
        }
    }

    #[test]
    fn everybody_is_listed_once_by_name() {
        let all = [
            on("home", "sam", "phone", true),
            on("home", "Alex", "web", false),
            on("home", "sam", "desktop", false),
            on("work", "sam", "web", true),
        ];
        let listed: Vec<_> = one_each(all.iter()).iter().map(|l| (l.user.as_str(), l.player.as_str())).collect();
        // The same name on another server is somebody else.
        assert_eq!(listed, [("Alex", "web"), ("sam", "desktop"), ("sam", "web")]);
    }

    #[test]
    fn a_server_is_asked_as_often_as_it_matters() {
        let now = Instant::now();
        let source = |id: &str| SourceConfig {
            id: id.into(),
            kind: SourceKind::Subsonic { url: "http://music.test".into(), username: "me".into() },
            enabled: true,
            hidden_libraries: Vec::new(),
        };
        let home = source("home");
        let mut company = Company::default();
        assert!(company.is_due(&home, now), "never asked");
        let asked = |kind: &SourceKind| Asking {
            kind: kind.clone(),
            when: now,
            busy: false,
            watch: None,
            cannot_say: false,
            failed: 0,
            at_once: false,
        };
        company.asked.insert("home".into(), asked(&home.kind));
        let every = |company: &Company| (1..1000).find(|secs| company.is_due(&home, now + Duration::from_secs(*secs)));
        assert_eq!(every(&company), Some(20));
        company.open = true;
        assert_eq!(every(&company), Some(3));
        let kept = || Kept { queue: Vec::new(), position: 0, elapsed: 0, asked: 0, heard: Heard::default() };
        company.following = Some(Following { along: Along::with(on("home", "sam", "web", false), now), kept: kept() });
        assert_eq!(every(&company), Some(1));
        company.following.as_mut().unwrap().along.pause_here(true);
        assert_eq!(every(&company), Some(5));
        // Somebody on another server says nothing about this one.
        company.following = Some(Following { along: Along::with(on("work", "sam", "web", false), now), kept: kept() });
        company.open = false;
        assert_eq!(every(&company), Some(20));
        company.asked.get_mut("home").unwrap().failed = 2;
        assert_eq!(every(&company), Some(60));
        company.asked.get_mut("home").unwrap().cannot_say = true;
        assert_eq!(every(&company), Some(300));
        company.asked.get_mut("home").unwrap().busy = true;
        assert_eq!(every(&company), None, "the answer is yet to come");
        // Somebody on it was joined while it was being asked: it is asked
        // again, but not before that answer is here.
        company.asked.get_mut("home").unwrap().at_once = true;
        assert!(!company.is_due(&home, now));
        company.asked.get_mut("home").unwrap().busy = false;
        assert!(company.is_due(&home, now));
        company.asked.insert("home".into(), asked(&home.kind));
        // At another address it is another server.
        let moved = SourceConfig {
            kind: SourceKind::Subsonic { url: "http://other.test".into(), username: "me".into() },
            ..home.clone()
        };
        assert!(company.is_due(&moved, now));
    }

    #[test]
    fn a_song_they_have_on_repeat_ends_here_too() {
        let secs = Duration::from_secs_f32;
        let start = Instant::now();
        let sam = |at: f32, seen: Instant| Listener { at: secs(at), seen, ..on("home", "sam", "web", false) };
        let mut along = Along::with(sam(195., start), start);
        let here = |at: f32| Here { song: Some(sam(0., start).track.key()), at: secs(at), sound: Sound::Playing };
        assert!(!is_their_next(&along.step(&here(195.), start)));
        // It begins again there while its last seconds are on here.
        along.hear(&[sam(0.6, start + secs(4.))]);
        let step = along.step(&here(199.), start + secs(4.));
        assert_eq!(step, Step::Seek(secs(0.6)));
        assert!(is_their_next(&step) && is_their_next(&Step::Start));
        assert!(!is_their_next(&Step::Seek(secs(120.))), "they only went to another place in it");
        assert!(!is_their_next(&Step::Pause));
    }

    #[test]
    fn songs_put_in_the_queue_meanwhile_are_for_afterwards() {
        let songs = |names: &str| -> Vec<Entry> {
            let named = |name: char| Track { title: name.into(), ..on("home", "me", "here", false).track }.into();
            names.chars().map(named).collect()
        };
        let titles = |kept: &Kept| kept.queue.iter().map(|track| track.title.as_str()).collect::<String>();
        let mut kept = Kept { queue: songs("abcd"), position: 1, elapsed: 30, asked: 0, heard: Heard::default() };
        kept.put_in(songs("x"), true);
        kept.put_in(songs("yz"), true);
        kept.put_in(songs("e"), false);
        assert_eq!((titles(&kept).as_str(), kept.position, kept.elapsed), ("abyzxcde", 1, 30));
        assert_eq!(kept.asked, 3, "they come first then, also under shuffle");
        // Nothing was on before: there is no song for them to follow.
        for next in [true, false] {
            let mut none = Kept { queue: Vec::new(), position: 0, elapsed: 0, asked: 0, heard: Heard::default() };
            none.put_in(songs("xy"), next);
            assert_eq!((titles(&none).as_str(), none.position, none.asked), ("xy", 0, 0));
        }
    }

    #[test]
    fn without_an_output_it_is_still_known_whether_the_music_goes_on() {
        let now = Instant::now();
        let with = |paused| {
            let along = Along::with(on("home", "sam", "web", paused), now);
            let kept = Kept { queue: Vec::new(), position: 0, elapsed: 0, asked: 0, heard: Heard::default() };
            Company { following: Some(Following { along, kept }), ..Company::default() }
        };
        assert_eq!(Company::default().goes_on(), None);
        assert_eq!(with(true).goes_on(), Some(false), "they have paused it");
        let mut company = with(false);
        assert_eq!(company.goes_on(), Some(true));
        // The headphones went with the output: the speakers stay silent.
        company.stay_paused();
        company.try_again();
        assert_eq!(company.goes_on(), Some(false));
    }

    #[test]
    fn a_song_that_had_no_output_to_start_on_is_put_on_once_there_is_one() {
        let now = Instant::now();
        let theirs = on("home", "sam", "web", false);
        let here = Here { song: Some(theirs.track.key()), at: Duration::ZERO, sound: Sound::Nothing };
        let kept = Kept { queue: Vec::new(), position: 0, elapsed: 0, asked: 0, heard: Heard::default() };
        let following = Some(Following { along: Along::with(theirs, now), kept });
        let mut company = Company { following, ..Company::default() };
        let step = |company: &mut Company| company.following.as_mut().unwrap().along.step(&here, now);
        assert_eq!(step(&mut company), Step::Start);
        assert_eq!(step(&mut company), Step::Keep, "it was tried a moment ago");
        company.try_again();
        assert_eq!(step(&mut company), Step::Start);
    }

    #[test]
    fn whoever_listened_along_a_moment_ago_still_does() {
        let now = Instant::now();
        let after = |secs| now + Duration::from_secs(secs);
        let mut company = Company::default();
        for (source, user) in [("home", "sam"), ("home", "Alex"), ("work", "noor")] {
            company.saw_with_me(&on(source, user, "web", false), now);
        }
        assert_eq!(company.with_me("home", now), ["Alex", "sam"]);
        // The server was asked again just as the song changed: they were still
        // on the one before. The next time is twenty seconds later.
        assert_eq!(company.with_me("home", after(41)), ["Alex", "sam"]);
        company.saw_with_me(&on("home", "sam", "web", false), after(41));
        assert_eq!(company.with_me("home", after(60)), ["sam"]);
        assert!(company.with_me("home", after(100)).is_empty());
    }

    #[test]
    fn only_songs_from_elsewhere_lose_somebody() {
        let songs = |sources: &[&str]| sources.iter().map(|source| on(source, "", "", false).track).collect::<Vec<_>>();
        let lost = |names: &[&str], sources: &[&str]| {
            let names = names.iter().map(|name| name.to_string()).collect();
            Lost::by(names, "home", &songs(sources)).map(|lost| (lost.strange, lost.all))
        };
        assert_eq!(lost(&["sam"], &["home", "home"]), None);
        assert_eq!(lost(&["sam"], &["phone"]), Some((1, 1)));
        assert_eq!(lost(&["sam"], &["home", "phone", "work"]), Some((2, 3)));
        assert_eq!(lost(&[], &["phone"]), None, "nobody is there to be lost");
    }

    #[test]
    fn it_is_said_who_is_lost_and_by_what() {
        let lost = |names: &[&str], strange, all| {
            let lost = Lost { names: names.iter().map(|name| name.to_string()).collect(), strange, all };
            (lost.title(), lost.text())
        };
        let (title, text) = lost(&["sam"], 1, 1);
        assert_eq!(title, "sam is listening with you");
        assert_eq!(text, "This song is from another source. When it comes on, sam can't hear it and stops listening along.");
        let (title, text) = lost(&["sam", "noor"], 3, 3);
        assert_eq!(title, "sam and noor are listening with you");
        assert_eq!(text, "These songs are from another source. When one comes on, they can't hear it and stop listening along.");
        let (title, text) = lost(&["sam", "noor", "alex"], 1, 12);
        assert_eq!(title, "sam and 2 others are listening with you");
        assert_eq!(text, "1 of these 12 songs is from another source. When it comes on, they can't hear it and stop listening along.");
        let (_, text) = lost(&["sam"], 2, 12);
        assert_eq!(text, "2 of these 12 songs are from another source. When one comes on, sam can't hear it and stops listening along.");
    }
}
