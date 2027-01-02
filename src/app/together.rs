//! Listening together: the groups on one's Jellyfin servers, the panel that
//! shows them, and being in one of them. Everybody in it shares a queue, which
//! takes the place of one's own; that is put aside, and comes back afterwards.
//!
//! What to do and when is the engine's to say (`symphh_engine::together`).
//! Here it is done.

use std::time::Instant;

use symphh_engine::sources::groups::{Found, Groups, Line};
use symphh_engine::together::{
    Group, Here, Notice, Offer, Sound, State, Step, Together, WATCH_ALONG, WATCHES, Way, fit, names, no_room, strange,
};

use super::along::Kept;
use super::*;
use crate::order::Id;

/// How often a server is asked which groups there are: now and then, for the
/// button in the title bar, and while the panel is open.
const NOW_AND_THEN: Duration = Duration::from_secs(20);
const WHILE_LOOKED_AT: Duration = Duration::from_secs(3);
/// One where this account may not see them, or that did not answer twice.
const MAY_NOT: Duration = Duration::from_secs(5 * 60);
const OUT_OF_REACH: Duration = Duration::from_secs(60);

#[derive(Default)]
pub(super) struct Circle {
    servers: HashMap<String, Server>,
    member: Option<Member>,
}

/// What is known of the groups on one server.
struct Server {
    /// As it was then: a source whose address was changed is another server.
    kind: SourceKind,
    asked: Instant,
    busy: bool,
    /// Ask again as soon as may be.
    at_once: bool,
    failed: u32,
    /// The account may have nothing to do with groups.
    may_not: bool,
    ask: Option<Arc<Groups>>,
    groups: Vec<Group>,
}

/// Being in a group, or on the way into one.
struct Member {
    /// When the way in began, to tell it from another.
    began: Instant,
    source_id: String,
    it: Together,
    /// Nothing until the line has been opened, which is done elsewhere.
    line: Option<Line>,
    /// One's own queue, once the group's has taken its place.
    kept: Option<Kept>,
    /// What `Together::rev` was for the queue as it is shown.
    shown: Option<u64>,
    /// The entry whose song was last put on, the place it is to wait at, and
    /// whether it has run out.
    entry: Option<String>,
    place: Duration,
    over: bool,
    /// Silent only as there is no output here: with the others again once there
    /// is one.
    cut_off: bool,
    /// The number each entry has in the queue here, by its name in the group's.
    /// A song that is dragged or marked stays that one as the queue changes.
    numbers: HashMap<String, Id>,
    /// Songs that are not in the library here, and which were looked up.
    strangers: HashMap<String, Track>,
    looked_up: HashSet<String>,
}

/// What can be said of the groups when there is none to show.
#[derive(Clone, Copy, Debug, PartialEq)]
enum NoGroups {
    MayNot,
    OutOfReach,
    None,
}

impl Circle {
    pub(super) fn kept(&self) -> Option<&Kept> {
        self.member.as_ref()?.kept.as_ref()
    }

    pub(super) fn kept_mut(&mut self) -> Option<&mut Kept> {
        self.member.as_mut()?.kept.as_mut()
    }

    /// The source of the group one is in or on the way into.
    pub(super) fn source(&self) -> Option<&str> {
        self.member.as_ref().map(|member| member.source_id.as_str())
    }

    /// Whether this source is to be asked again. `looked_at`: the panel is open.
    fn is_due(&self, source: &SourceConfig, looked_at: bool, now: Instant) -> bool {
        let Some(server) = self.servers.get(&source.id).filter(|server| server.kind == source.kind) else { return true };
        let every = match server {
            _ if server.at_once => Duration::ZERO,
            _ if server.may_not => MAY_NOT,
            _ if server.failed > 1 => OUT_OF_REACH,
            _ if looked_at => WHILE_LOOKED_AT,
            _ => NOW_AND_THEN,
        };
        !server.busy && now.saturating_duration_since(server.asked) >= every
    }

    pub(super) fn ask_at_once(&mut self) {
        for server in self.servers.values_mut().filter(|server| !server.may_not) {
            server.at_once = true;
        }
    }

    /// The app is about to be gone.
    pub(super) fn close(&mut self) {
        if let Some(line) = self.member.take().and_then(|member| member.line) {
            line.leave();
        }
    }
}

/// What a group is doing, in a word.
fn state(state: State) -> &'static str {
    match state {
        // They are about to go on.
        State::Playing | State::Waiting => "Playing",
        State::Paused => "Paused",
        State::Idle => "Nothing on",
    }
}

fn is_jellyfin(source: &SourceConfig) -> bool {
    matches!(source.kind, SourceKind::Jellyfin { .. })
}

/// Give what was in the group's queue before the number it had then. `names`
/// are those of the entries there.
fn same_numbers(queue: &mut [Entry], names: Vec<String>, numbers: &mut HashMap<String, Id>) {
    let known = std::mem::take(numbers);
    for (entry, name) in queue.iter_mut().zip(names) {
        // No two songs have the same, whatever the server says.
        if let Some(number) = known.get(&name).filter(|_| !numbers.contains_key(&name)) {
            entry.id = *number;
        }
        numbers.insert(name, entry.id);
    }
}

impl Shell {
    // ---- Which groups there are ----------------------------------------

    /// The sources that have groups: those shown, and the one of the group one
    /// is in.
    fn group_sources(&self) -> impl Iterator<Item = &SourceConfig> {
        let own = self.circle.source();
        self.sources.iter().filter(move |source| is_jellyfin(source) && (self.shows(&source.id) || own == Some(&source.id)))
    }

    /// Whether there is anything to say of groups.
    pub(super) fn has_groups(&self) -> bool {
        self.group_sources().next().is_some()
    }

    /// The groups on the servers that are shown, and the one one is in, by name.
    fn groups(&self) -> Vec<&Group> {
        let all = self.circle.servers.values().flat_map(|server| &server.groups);
        let mut groups: Vec<&Group> = all.filter(|group| self.shows(&group.source_id) || self.is_in(group)).collect();
        groups.sort_by_key(|group| (group.name.to_lowercase(), group.id.as_str()));
        groups
    }

    /// How many there are in groups.
    pub(super) fn in_groups(&self) -> usize {
        self.groups().iter().map(|group| group.people.len()).sum()
    }

    fn no_groups(&self) -> NoGroups {
        let known: Vec<Option<&Server>> =
            self.group_sources().map(|source| self.circle.servers.get(&source.id)).collect();
        let all = |is: fn(&Server) -> bool| !known.is_empty() && known.iter().all(|server| server.is_some_and(is));
        match () {
            _ if all(|server| server.may_not) => NoGroups::MayNot,
            _ if all(|server| server.failed > 1) => NoGroups::OutOfReach,
            _ => NoGroups::None,
        }
    }

    /// Ask the servers whose turn it is which groups there are.
    pub(super) fn ask_for_groups(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (now, looked_at) = (Instant::now(), self.company.open);
        let due: Vec<SourceConfig> = self
            .asked_sources()
            .into_iter()
            .filter(|source| is_jellyfin(source) && self.circle.is_due(source, looked_at, now))
            .cloned()
            .collect();
        for source in due {
            let before = self.circle.servers.remove(&source.id).filter(|server| server.kind == source.kind);
            let (ask, failed, may_not, groups) =
                before.map_or((None, 0, false, Vec::new()), |server| (server.ask, server.failed, server.may_not, server.groups));
            let server =
                Server { kind: source.kind.clone(), asked: now, busy: true, at_once: false, failed, may_not, ask: ask.clone(), groups };
            self.circle.servers.insert(source.id.clone(), server);
            let id = source.id.clone();
            let asking = cx.background_executor().spawn(async move {
                let ask = match ask {
                    Some(ask) => ask,
                    None => match Groups::on(&source)? {
                        Some(groups) => Arc::new(groups),
                        None => return Ok(None),
                    },
                };
                let groups = ask.list()?;
                anyhow::Ok(groups.map(|groups| (ask, groups)))
            });
            cx.spawn_in(window, async move |this, cx| {
                let answer = asking.await;
                this.update(cx, |this, cx| this.told_of_groups(&id, now, answer, cx)).ok();
            })
            .detach();
        }
    }

    fn told_of_groups(
        &mut self,
        source: &str,
        when: Instant,
        answer: anyhow::Result<Option<(Arc<Groups>, Vec<Group>)>>,
        cx: &mut Context<Self>,
    ) {
        // The source was changed while it was asked.
        let Some(server) = self.circle.servers.get_mut(source).filter(|server| server.asked == when) else { return };
        server.busy = false;
        let before = (std::mem::take(&mut server.groups), server.may_not, server.failed);
        match answer {
            Ok(Some((ask, groups))) => {
                (server.ask, server.groups, server.failed, server.may_not) = (Some(ask), groups, 0, false);
                if let Some(member) = self.circle.member.as_mut().filter(|member| member.source_id == source) {
                    member.it.seen(&server.groups);
                }
            }
            Ok(None) => (server.may_not, server.failed) = (true, 0),
            Err(err) => {
                server.failed += 1;
                if server.failed == 1 {
                    log::warn!("asking a server for its groups: {err:#}");
                    server.groups.clone_from(&before.0);
                }
            }
        }
        if before != (server.groups.clone(), server.may_not, server.failed) || self.company.open {
            cx.notify();
        }
    }

    // ---- In and out ----------------------------------------------------

    /// The group one is in, once its queue has taken the place of one's own.
    pub(super) fn group(&self) -> Option<&Together> {
        self.circle.member.as_ref().filter(|member| member.kept.is_some()).map(|member| &member.it)
    }

    fn group_mut(&mut self) -> Option<&mut Together> {
        self.circle.member.as_mut().filter(|member| member.kept.is_some()).map(|member| &mut member.it)
    }

    /// Whether the queue is a group's.
    pub(super) fn shares(&self) -> bool {
        self.circle.kept().is_some()
    }

    /// Whether one is in this group.
    fn is_in(&self, group: &Group) -> bool {
        self.circle.member.as_ref().is_some_and(|member| {
            member.source_id == group.source_id && member.it.group().is_some_and(|own| own.id == group.id)
        })
    }

    fn join_group(&mut self, group: &Group, window: &mut Window, cx: &mut Context<Self>) {
        self.company.open = false;
        if !self.is_in(group) {
            self.go_in(&group.source_id, Way::Join(group.id.clone()), window, cx);
        }
    }

    /// Start a group with one's own queue, on the server that the playing song
    /// is from, or else the first.
    fn start_group(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.company.open = false;
        // Of what others have chosen nothing is one's own to share.
        self.leave_group(window, cx);
        if self.company.leads() {
            self.leave_along(window, cx);
        }
        let on = self.current().and_then(|track| self.source(&track.source_id)).filter(|source| is_jellyfin(source));
        let Some(source) = on.or_else(|| self.shown_sources().find(|source| is_jellyfin(source))) else { return };
        let SourceKind::Jellyfin { username, .. } = &source.kind else { return };
        let (id, name) = (source.id.clone(), format!("{username}'s group"));
        let place = Duration::from_secs_f32(self.exact_position().max(0.));
        let songs: Vec<Track> = self.queue.iter().map(|entry| entry.track.clone()).collect();
        let offer = Offer::of(&songs, self.position, place, &id);
        self.notice = offer.left_out().or(self.notice.take());
        self.go_in(&id, Way::Start { name, offer }, window, cx);
    }

    fn go_in(&mut self, source: &str, way: Way, window: &mut Window, cx: &mut Context<Self>) {
        let Some(source) = self.source(source).cloned() else { return };
        let SourceKind::Jellyfin { username, .. } = &source.kind else { return };
        // From one group to another: one's own queue is back in between.
        self.leave_group(window, cx);
        if self.company.leads() {
            self.leave_along(window, cx);
        }
        let began = Instant::now();
        self.circle.member = Some(Member {
            began,
            source_id: source.id.clone(),
            it: Together::new(username, way, began),
            line: None,
            kept: None,
            shown: None,
            entry: None,
            place: Duration::ZERO,
            over: false,
            cut_off: false,
            numbers: HashMap::new(),
            strangers: HashMap::new(),
            looked_up: HashSet::new(),
        });
        let opening = cx.background_executor().spawn(async move { Line::open(&source) });
        cx.spawn(async move |this, cx| {
            let opened = opening.await;
            this.update(cx, |this, cx| {
                // Given up meanwhile, or another one: the line goes with this.
                let Some(member) = this.circle.member.as_mut().filter(|member| member.began == began) else { return };
                match opened {
                    Ok(line) => member.line = Some(line),
                    Err(err) => {
                        this.circle.member = None;
                        this.notice = Some(format!("{err:#}"));
                        cx.notify();
                    }
                }
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    /// Leave the group. One's own queue is back, paused where it was.
    pub(super) fn leave_group(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // What was said of its film is of no interest any more.
        self.notice.take_if(|notice| notice.starts_with(WATCHES));
        let Some(member) = self.circle.member.take() else { return };
        if let Some(line) = member.line {
            line.leave();
        }
        self.circle.ask_at_once();
        cx.notify();
        let Some(kept) = member.kept else { return };
        self.stop();
        self.apply_speed();
        self.take_back(kept, window, cx);
    }

    /// The group is over, or cannot be had.
    fn group_ended(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(member) = &self.circle.member else { return };
        let why = member.it.end().map_or("", |end| end.text());
        let was_in = member.kept.is_some();
        self.leave_group(window, cx);
        let back = if was_in && !self.queue.is_empty() { " Your own queue is back." } else { "" };
        self.notice = Some(format!("{why}{back}"));
    }

    /// The group's queue takes the place of one's own.
    fn enter(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // The name asked for the queue.
        if self.asking == Some(Asking::SaveQueue) {
            self.stop_asking(window, cx);
        }
        // While a song is on its way, its place is where it is to start.
        let elapsed = if self.loading { self.pending_seek.unwrap_or(0) } else { self.exact_position() as u32 };
        let position = self.position;
        self.stop();
        let kept = Kept {
            queue: std::mem::take(&mut self.queue),
            position,
            elapsed,
            asked: std::mem::take(&mut self.asked),
            heard: std::mem::take(&mut self.heard),
        };
        self.position = 0;
        self.queue_rev += 1;
        self.resume_at = None;
        // Nobody passes songs by: the first is fetched right away.
        self.put_on = None;
        let Some(member) = &mut self.circle.member else { return };
        member.kept = Some(kept);
        let empty = member.it.queue().is_empty();
        self.apply_speed();
        self.circle.ask_at_once();
        if empty {
            self.notice = Some("Nothing is in the group's queue yet. Play a song to begin.".into());
            self.publish_media();
        }
        cx.notify();
    }

    // ---- In it -----------------------------------------------------------

    /// Do here what the group does. Called ten times a second, and whenever
    /// something is asked of it.
    pub(super) fn keep_together(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let now = Instant::now();
        let Some(member) = &mut self.circle.member else { return };
        let was = (member.it.is_going(), member.it.is_lost(), member.it.who());
        while let Some(news) = member.line.as_ref().and_then(Line::next) {
            member.it.hear(news, now);
        }
        if member.kept.is_none() && member.it.is_settled() {
            self.enter(window, cx);
            self.queue_scroll.scroll_to_item(0, ScrollStrategy::Top);
        }
        self.show_shared(cx);
        self.turn_to_video(cx);
        // Nothing can be put on with no output. The others are not to wait.
        let cut_off = self.shares() && self.is_silenced(cx);
        // Putting on or moving a song may wait on an output that is gone. A
        // song that plays soon shows whether it is.
        let unsure = self.playing && self.may_have_stopped();
        let here = self.here();
        let Some(member) = &mut self.circle.member else { return };
        if cut_off && !member.it.is_resting() {
            member.it.rest();
            member.cut_off = true;
        }
        let step = if unsure { Step::Keep } else { member.it.step(&here, now) };
        let (asks, notices) = (if member.line.is_some() { member.it.asks() } else { Vec::new() }, member.it.notices());
        if let Some(line) = &member.line {
            asks.into_iter().for_each(|ask| line.tell(ask));
        }
        if was != (member.it.is_going(), member.it.is_lost(), member.it.who()) {
            self.publish_media();
            cx.notify();
        }
        for notice in notices {
            if matches!(notice, Notice::Came(_) | Notice::Went(_)) {
                self.circle.ask_at_once();
            }
            self.say_briefly(notice.text(), cx);
        }
        self.carry_out(step, window, cx);
    }

    /// The group has come to a video: what was of the song before it goes.
    fn turn_to_video(&mut self, cx: &mut Context<Self>) {
        let Some(member) = self.circle.member.as_mut().filter(|member| member.kept.is_some() && member.it.watches()) else {
            return;
        };
        let entry = member.it.entry().map(|entry| entry.id.clone());
        if member.entry == entry {
            return;
        }
        (member.entry, member.over) = (entry, false);
        self.stop();
        self.begin_track(cx);
        self.publish_media();
    }

    /// Whether the group is at a video, which is not played here.
    pub(super) fn watches(&self) -> bool {
        self.group().is_some_and(Together::watches)
    }

    /// What stands in place of the progress while the group is at a video,
    /// `short` where there is no room for more than that.
    pub(super) fn video_tip(&self, short: bool, p: Palette) -> Option<Div> {
        let sign = Icon::new(Lucide::Film).text_color(p.primary);
        let what = div().font_weight(FontWeight::MEDIUM).child(WATCHES);
        let tip = h_flex().w_full().gap_3();
        let tip = match short {
            true => tip.items_center().text_xs().child(sign).child(what.flex_1().min_w_0()),
            false => tip.p_4().items_start().rounded(px(20.)).bg(p.surface_container).child(sign).child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .gap_1()
                    .child(what.text_sm())
                    .child(div().text_xs().text_color(p.on_surface_variant).child(WATCH_ALONG)),
            ),
        };
        self.watches().then_some(tip)
    }

    /// Say something that is no longer of interest a moment later.
    fn say_briefly(&mut self, text: String, cx: &mut Context<Self>) {
        self.notice = Some(text.clone());
        cx.notify();
        // Longer where there is more to read.
        let shown = Duration::from_secs(5).max(Duration::from_millis(70) * text.len() as u32);
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(shown).await;
            this.update(cx, |this, cx| {
                if this.notice.as_ref() == Some(&text) {
                    this.notice = None;
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    fn here(&self) -> Here {
        let member = self.circle.member.as_ref();
        let length = self.current().filter(|_| self.shares()).map_or(0, |track| track.secs);
        let sound = match &self.player {
            _ if self.loading => Sound::Coming,
            _ if member.is_some_and(|member| member.over) => Sound::Over,
            None => Sound::Nothing,
            // `transitions` sees to that first.
            Some(player) if player.finished() => if self.playing { Sound::Playing } else { Sound::Nothing },
            Some(player) if self.playing => if player.waiting() { Sound::Coming } else { Sound::Playing },
            Some(player) => if player.is_ready() { Sound::Paused } else { Sound::Coming },
        };
        let at = self.player.as_ref().filter(|player| !self.loading && !player.finished()).map(|player| player.place_at(Instant::now()));
        Here {
            entry: member.and_then(|member| member.entry.clone()),
            at: at.unwrap_or(Duration::from_secs(self.elapsed as u64)),
            sound,
            length: Duration::from_secs(length as u64),
        }
    }

    fn carry_out(&mut self, step: Step, window: &mut Window, cx: &mut Context<Self>) {
        match step {
            Step::Keep => return,
            Step::Leave => return self.group_ended(window, cx),
            Step::Load(place) => {
                let Some(member) = &mut self.circle.member else { return };
                member.entry = member.it.entry().map(|entry| entry.id.clone());
                (member.place, member.over) = (place, false);
                // Nothing of the song before goes on under this one.
                (self.playing, self.blend_next, self.resume_at, self.resuming) = (false, None, None, false);
                self.start_current(window, cx);
                if !self.playing {
                    self.elapsed = place.as_secs() as u32;
                }
                return;
            }
            Step::Hold(place) => {
                self.go_to(place);
                if std::mem::take(&mut self.playing)
                    && let Some(what) = self.listening.as_ref().map(|listening| listening.paused(true))
                {
                    self.tell(what);
                }
            }
            Step::Start { from, at } => {
                self.go_to(from);
                // It is silent until then, and stands where it is.
                let silent = at.saturating_duration_since(Instant::now());
                if let Some(player) = &self.player {
                    player.resume_at(at);
                    self.steps.begin_at(player.position());
                    self.steps.stand_for(silent);
                }
                self.playing = true;
                match &mut self.listening {
                    Some(listening) => {
                        listening.moved_to(from);
                        let goes_on = listening.paused(false);
                        self.tell(goes_on);
                    }
                    None => self.track_started(from, silent),
                }
            }
            Step::Rest => {
                let over = self.circle.member.as_mut().is_some_and(|member| std::mem::take(&mut member.over));
                let secs = self.current().map_or(0, |track| track.secs);
                self.stop();
                self.elapsed = if over { secs } else { 0 };
            }
        }
        self.publish_media();
        cx.notify();
    }

    /// Have the song wait silently at this place.
    fn go_to(&mut self, place: Duration) {
        self.elapsed = place.as_secs() as u32;
        let Some(player) = &self.player else { return };
        player.pause();
        if player.position() != place
            && let Err(err) = self.seek_to(place)
        {
            log::warn!("going to where the group is: {err:#}");
        }
    }

    /// The group's song is here. It is put on without a sound: the others may
    /// not have it yet. `keep_together` starts it.
    pub(super) fn launch_shared(&mut self, audio: anyhow::Result<Audio>, cx: &mut Context<Self>) {
        let gain = self.gain_here();
        let place = self.circle.member.as_ref().map_or(Duration::ZERO, |member| member.place);
        (self.playing, self.pending_seek) = (false, None);
        match (audio, &self.player) {
            (Ok(audio), Some(player)) => {
                player.load(audio, gain);
                self.go_to(place);
            }
            // It is tried again, and told if that does not help.
            (Err(err), _) => log::warn!("a song of the group would not play: {err:#}"),
            (Ok(_), None) => {}
        }
        self.plan_next(cx);
        self.publish_media();
    }

    /// The group's song ran out here. Where it goes from there is the
    /// server's to say.
    pub(super) fn song_over_together(&mut self, cx: &mut Context<Self>) {
        let secs = self.current().map_or(0, |track| track.secs);
        self.stop();
        self.elapsed = secs;
        let asleep = std::mem::take(&mut self.sleep_after_track);
        if asleep {
            self.sleep_choice = 0;
        }
        let last = std::mem::take(&mut self.stop_after) || asleep;
        if let Some(member) = &mut self.circle.member {
            member.over = true;
            if last {
                member.it.rest();
            }
        }
        self.publish_media();
        cx.notify();
    }

    /// The place in the group's queue of the song that follows, to fetch it
    /// ahead. One that is repeated is here already.
    pub(super) fn next_shared(&self) -> Option<usize> {
        let group = self.group()?;
        group.next_up().filter(|next| *next != self.position && group.is_song(*next))
    }

    /// Have the group's queue be the one that is shown.
    fn show_shared(&mut self, cx: &mut Context<Self>) {
        let Some(member) = self.circle.member.as_ref().filter(|member| member.kept.is_some()) else { return };
        if member.shown == Some(member.it.rev()) {
            return;
        }
        let (rev, at, source) = (member.it.rev(), member.it.at(), member.source_id.clone());
        let (names, ids): (Vec<String>, Vec<String>) =
            member.it.queue().iter().map(|entry| (entry.id.clone(), entry.song.clone())).unzip();
        // While the group's source is not shown, its songs are not in the library.
        let songs: Vec<Locator> = ids.iter().cloned().map(Locator::Jellyfin).collect();
        let known = self.songs_out_of_sight(&source, &songs.iter().collect());
        let as_known = |(id, song): (&String, &Locator)| {
            known.get(song).cloned().unwrap_or_else(|| self.shared_song(&source, id))
        };
        let mut queue: Vec<Entry> = ids.iter().zip(&songs).map(as_known).map(Entry::from).collect();
        if let Some(member) = &mut self.circle.member {
            same_numbers(&mut queue, names, &mut member.numbers);
        }
        self.queue = queue;
        // None is on in an empty queue only, or for the moment of a change.
        self.position = at.unwrap_or(0);
        self.queue_rev += 1;
        if let Some(member) = &mut self.circle.member {
            member.shown = Some(rev);
        }
        let unknown = ids.into_iter().zip(&songs).filter(|(_, song)| !known.contains_key(song));
        let unknown = unknown.map(|(id, _)| id).collect();
        self.look_up(&source, unknown, cx);
        self.plan_next(cx);
        cx.notify();
    }

    /// A song of the group's, as the library here has it.
    fn shared_song(&self, source: &str, id: &str) -> Track {
        let key = TrackKey { source_id: source.to_string(), locator: Locator::Jellyfin(id.to_string()) };
        if let Some(&place) = self.library.by_key.get(&key) {
            let mut track = self.library.tracks[place].clone();
            track.cover = self.library.cover_of(place).cloned();
            return track;
        }
        let known = self.circle.member.as_ref().and_then(|member| member.strangers.get(id));
        known.cloned().unwrap_or_else(|| Track {
            source_id: key.source_id,
            locator: key.locator,
            title: "A song that is not in your library".into(),
            artist: String::new(),
            album: String::new(),
            album_artist: String::new(),
            disc: 1,
            number: 0,
            secs: 0,
            added: 0,
            cover: None,
            cover_id: None,
            bitrate: None,
            format: None,
            bit_depth: None,
            sample_rate: None,
            gain_track: None,
            gain_album: None,
            year: None,
        })
    }

    /// Ask the server about songs of the queue that the library here does not
    /// have: new ones, or from a library that is left out.
    fn look_up(&mut self, source: &str, ids: Vec<String>, cx: &mut Context<Self>) {
        let by_key = &self.library.by_key;
        let here = |id: &String| {
            by_key.contains_key(&TrackKey { source_id: source.to_string(), locator: Locator::Jellyfin(id.clone()) })
        };
        let Some(member) = &mut self.circle.member else { return };
        let missing: Vec<String> = ids.into_iter().filter(|id| !here(id) && member.looked_up.insert(id.clone())).collect();
        if missing.is_empty() {
            return;
        }
        member.it.looks_up(&missing);
        let Some(source) = self.source(source).cloned() else { return };
        let asked = missing.clone();
        let asking = cx.background_executor().spawn(async move {
            anyhow::Ok(Groups::on(&source)?.map_or_else(Vec::new, |groups| groups.look_up(&missing)))
        });
        cx.spawn(async move |this, cx| {
            let found = asking.await;
            this.update(cx, |this, cx| {
                let Some(member) = &mut this.circle.member else { return };
                let found = found.unwrap_or_else(|err| {
                    log::warn!("looking up songs of the group: {err:#}");
                    Vec::new()
                });
                let mut videos = Vec::new();
                for found in found {
                    let (Found::Song(track) | Found::Video(track)) = &found;
                    let Locator::Jellyfin(id) = track.locator.clone() else { continue };
                    if matches!(found, Found::Video(_)) {
                        videos.push(id.clone());
                    }
                    member.strangers.insert(id, track.clone());
                }
                member.it.known(&asked, videos);
                member.shown = None;
                this.show_shared(cx);
            })
            .ok();
        })
        .detach();
    }

    // ---- What is asked of the group --------------------------------------

    /// Ask something of the group, if one is in one. False where not. What
    /// comes of it is seen to at the next look, ten times a second.
    pub(super) fn ask_group(&mut self, cx: &mut Context<Self>, what: impl FnOnce(&mut Together, Instant)) -> bool {
        let Some(group) = self.group_mut() else { return false };
        what(group, Instant::now());
        if let Some(member) = &mut self.circle.member
            && let Some(line) = &member.line
        {
            member.it.asks().into_iter().for_each(|ask| line.tell(ask));
        }
        self.show_shared(cx);
        cx.notify();
        true
    }

    /// Put songs of the library into the group's queue: to play at once, next
    /// or at the end. Only those of its server can be.
    pub(super) fn give_group(&mut self, places: &[usize], now: bool, next: bool, cx: &mut Context<Self>) -> bool {
        let Some(source) = self.circle.member.as_ref().filter(|_| self.shares()).map(|member| member.source_id.clone()) else {
            return false;
        };
        let songs = places.iter().filter_map(|&place| self.library.tracks.get(place));
        let (songs, left) = fit(songs, &source);
        let said = strange(left, places.len());
        let mut full = None;
        self.ask_group(cx, |group, when| {
            full = if now { group.play_now(songs, when) } else { group.add(songs, next, when) };
        });
        if let Some(said) = full.map(no_room).or(said) {
            self.say_briefly(said, cx);
        }
        true
    }

    /// Play or Pause, for the whole group.
    pub(super) fn toggle_group(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let on = !self.is_going();
        if !self.ask_group(cx, |group, now| if on { group.play(now) } else { group.pause(now) }) {
            return false;
        }
        self.keep_together(window, cx);
        true
    }

    /// Be silent here while the others play on: headphones were pulled out, or
    /// it is time to sleep.
    pub(super) fn rest_together(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if !self.stay_silent() {
            return false;
        }
        self.keep_together(window, cx);
        true
    }

    /// The same where it is done with the next look: until Play is pressed,
    /// also if the output comes back. False where one is in no group.
    pub(super) fn stay_silent(&mut self) -> bool {
        let Some(member) = self.circle.member.as_mut().filter(|member| member.kept.is_some()) else { return false };
        member.it.rest();
        member.cut_off = false;
        true
    }

    /// There is an output again: be where the others are by now, unless one
    /// wanted to be silent.
    pub(super) fn hear_them_again(&mut self) {
        if let Some(member) = &mut self.circle.member
            && std::mem::take(&mut member.cut_off)
        {
            member.it.come_back();
        }
    }

    /// Whether the queue is shuffled, and what is repeated: one's own, or what
    /// is for all in the group.
    pub(super) fn is_shuffled(&self) -> bool {
        self.group().map_or(self.shuffle, |group| group.is_shuffled())
    }

    pub(super) fn repeats(&self) -> Repeat {
        self.group().map_or(self.settings.playback.repeat, |group| group.repeat())
    }

    // ---- What is seen of it ----------------------------------------------

    /// The groups on one's Jellyfin, and the way to start one: a part of the
    /// panel under the people button.
    pub(super) fn groups_part(&self, p: Palette, cx: &mut Context<Self>) -> Option<Div> {
        if !self.has_groups() {
            return None;
        }
        let (none, inside) = (self.no_groups(), self.circle.member.is_some());
        let about = match none {
            NoGroups::MayNot => "Your account on this server may not use groups.",
            NoGroups::OutOfReach => "Your Jellyfin can't be reached right now.",
            NoGroups::None => "Groups on your Jellyfin. Everyone in one shares a queue.",
        };
        let rows: Vec<Div> = self.groups().into_iter().enumerate().map(|(n, group)| self.group_row(n, group, p, cx)).collect();
        let start = (!inside && none == NoGroups::None).then(|| {
            Button::new("start-group")
                .primary()
                .w_full()
                .h(px(42.))
                .mt_2()
                .rounded(ButtonRounded::Size(px(21.)))
                .icon(Icon::new(Lucide::Plus))
                .label("Start a group with your queue")
                .on_click(cx.listener(|this, _, window, cx| this.start_group(window, cx)))
        });
        Some(
            v_flex()
                .flex_none()
                .child(div().font_family(DISPLAY_FONT).text_size(px(20.)).font_weight(FontWeight::MEDIUM).child("Listen together"))
                .child(div().pb_2().text_sm().text_color(p.on_surface_variant).child(about))
                .children(rows)
                .children(start),
        )
    }

    /// A group, which has no cover: the server does not say what is on.
    fn group_row(&self, n: usize, group: &Group, p: Palette, cx: &mut Context<Self>) -> Div {
        let button = Button::new(("join-group", n)).rounded(ButtonRounded::Size(px(18.))).h(px(36.)).px_4().flex_none();
        let button = if self.is_in(group) {
            button.primary().label("Leave").on_click(cx.listener(|this, _, window, cx| {
                this.company.open = false;
                this.leave_group(window, cx);
            }))
        } else {
            let joined = group.clone();
            button
                .outline()
                .icon(Icon::new(Lucide::Headphones))
                .label("Join")
                .on_click(cx.listener(move |this, _, window, cx| this.join_group(&joined, window, cx)))
        };
        let sign = h_flex()
            .flex_none()
            .size(px(48.))
            .justify_center()
            .items_center()
            .rounded(px(12.))
            .bg(p.secondary_container)
            .text_color(p.on_secondary_container)
            .child(Icon::new(Lucide::Users).with_size(px(20.)));
        let people = names(group.people.iter().map(String::as_str));
        h_flex()
            .h(px(64.))
            .flex_none()
            .gap_3()
            .items_center()
            .child(sign)
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .child(div().text_sm().font_weight(FontWeight::MEDIUM).truncate().child(group.name.clone()))
                    .child(
                        div()
                            .text_xs()
                            .text_color(p.on_surface_variant)
                            .truncate()
                            .child(format!("{people} • {}", state(group.state))),
                    ),
            )
            .child(button)
    }

    /// The name and the sign for the pill, where one is in a group.
    pub(super) fn group_label(&self) -> Option<String> {
        let group = self.group()?;
        Some(if group.is_lost() { "Reconnecting…".into() } else { shortened(&group.group()?.name, 18) })
    }

    /// What stands over the queue while it is a group's: its name, who is in
    /// it with the place in the queue, and the way out.
    pub(super) fn group_head(&self, cx: &mut Context<Self>) -> Option<(String, String, AnyElement)> {
        let group = self.group()?;
        let many = self.queue.len();
        let place = match many {
            0 => plural(0, "track"),
            _ => format!("{} of {}", self.position + 1, plural(many, "track")),
        };
        let leave = Button::new("leave-group")
            .primary()
            .rounded(ButtonRounded::Size(px(18.)))
            .h(px(36.))
            .px_4()
            .label("Leave")
            .on_click(cx.listener(|this, _, window, cx| this.leave_group(window, cx)));
        Some((group.group()?.name.clone(), format!("{} • {place}", group.who()), leave.into_any_element()))
    }
}

#[cfg(test)]
mod tests {
    // Not `super::*`: GPUI has a `test` attribute of its own.
    use super::{Circle, Duration, Entry, HashMap, Instant, Locator, Server, SourceConfig, SourceKind, Track, same_numbers};
    use crate::order::ids;

    #[test]
    fn a_song_of_the_group_stays_the_same_one_as_the_queue_changes() {
        let mut numbers = HashMap::new();
        let mut shown = |names: &str| {
            let song: Track = serde_json::from_value(serde_json::json!({
                "source_id": "home", "locator": Locator::Jellyfin("1".into()), "title": "", "artist": "", "album": "",
                "album_artist": "", "disc": 1, "number": 1, "secs": 60, "added": 0, "cover": null, "cover_id": null,
            }))
            .unwrap();
            let mut queue: Vec<Entry> = names.chars().map(|_| song.clone().into()).collect();
            same_numbers(&mut queue, names.chars().map(String::from).collect(), &mut numbers);
            ids(&queue)
        };
        let before = shown("abc");
        assert_eq!(shown("cab"), [before[2], before[0], before[1]], "moved by somebody");
        let after = shown("bx");
        assert_eq!(after[0], before[1]);
        assert!(!before.contains(&after[1]));
        assert!(!before.contains(&shown("a")[0]), "it was gone in between");
        let twice = shown("bb");
        assert_ne!(twice[0], twice[1], "no two have the same");
    }

    #[test]
    fn a_server_is_asked_for_its_groups_as_often_as_they_are_looked_at() {
        let now = Instant::now();
        let kind = |url: &str| SourceKind::Jellyfin { url: url.into(), username: "me".into(), user_id: "u".into() };
        let home = SourceConfig::new("home".into(), kind("https://a.example"));
        let mut circle = Circle::default();
        assert!(circle.is_due(&home, false, now), "never asked");
        let server = || Server {
            kind: kind("https://a.example"),
            asked: now,
            busy: false,
            at_once: false,
            failed: 0,
            may_not: false,
            ask: None,
            groups: Vec::new(),
        };
        let mut every = |server: Server, looked_at| {
            circle.servers.insert("home".into(), server);
            (0..1000).find(|secs| circle.is_due(&home, looked_at, now + Duration::from_secs(*secs)))
        };
        assert_eq!(every(server(), false), Some(20));
        assert_eq!(every(server(), true), Some(3));
        assert_eq!(every(Server { at_once: true, ..server() }, false), Some(0));
        assert_eq!(every(Server { failed: 1, ..server() }, false), Some(20), "once is nothing");
        assert_eq!(every(Server { failed: 2, ..server() }, true), Some(60));
        assert_eq!(every(Server { may_not: true, ..server() }, true), Some(300));
        assert_eq!(every(Server { busy: true, ..server() }, true), None);
        circle.servers.insert("home".into(), Server { may_not: true, ..server() });
        circle.ask_at_once();
        assert!(!circle.servers["home"].at_once, "it would say the same");
        let moved = SourceConfig::new("home".into(), kind("https://b.example"));
        assert!(circle.is_due(&moved, false, now), "another server by now");
    }
}
