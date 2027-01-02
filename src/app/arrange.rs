//! The tools of the queue beside the player: songs are dragged or moved with
//! the keyboard, what follows is cleared, and all of it is saved as a
//! playlist. What was taken out can be put back for a moment. None of this is
//! there while somebody else chooses the songs. In a group songs are moved and
//! taken out for everybody, and the rest is for one's own queue only.

use std::time::Instant;

use super::*;
use crate::order::Id;

/// For how long what was taken out can be put back.
const UNDO_FOR: Duration = Duration::from_secs(8);
/// A song dragged this near to an end of the list, in pixels, scrolls it, by
/// at most so many with each frame.
const EDGE: f32 = 48.;
const FASTEST: f32 = 14.;

/// Songs that were taken out of the queue, with the places they had.
pub(super) struct Undo {
    taken: Vec<(usize, Entry)>,
    /// How many of them were asked for with Play next, to follow this song.
    asked: usize,
    after: Option<Id>,
    /// What was left in the queue.
    known: Vec<Id>,
    /// Songs of the library that were put in their place, as the queue would
    /// have ended.
    filled: Vec<Id>,
    until: Instant,
}

impl Undo {
    fn said(&self) -> String {
        match self.taken.as_slice() {
            // The title last, as a long one is cut off at its end.
            [(_, one)] => format!("Removed “{}”", one.title),
            many => format!("Removed {}", plural(many.len(), "track")),
        }
    }

    /// A song at `n`, which was left in the queue, is asked for now. From behind
    /// those taken out it comes in front of them, as one does that is new.
    fn asked_since(&mut self, id: Id, n: usize) {
        if self.taken.first().is_some_and(|(at, _)| n >= *at) {
            self.known.retain(|known| *known != id);
        }
    }
}

/// A song of the queue on its way to another place, as it is under the pointer.
pub(super) struct Dragged {
    id: Id,
    /// Where it was when it was last drawn in the list.
    from: usize,
    title: String,
}

impl Render for Dragged {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = cx.m3();
        div()
            .max_w(px(280.))
            .px_4()
            .py_2()
            .rounded(px(12.))
            .bg(p.secondary_container)
            .text_color(p.on_secondary_container)
            .text_sm()
            .font_weight(FontWeight::MEDIUM)
            .truncate()
            .child(self.title.clone())
    }
}

/// How far a list from `top` to `bottom` scrolls with a frame while something
/// is held at `y` over it. Below zero it goes up.
pub(super) fn edge_speed(y: f32, top: f32, bottom: f32) -> f32 {
    let speed = |inside: f32| ((EDGE - inside) / EDGE).clamp(0., 1.) * FASTEST;
    speed(bottom - y) - speed(y - top)
}

impl Shell {
    fn place_of(&self, id: Id) -> Option<usize> {
        self.queue.iter().position(|entry| entry.id == id)
    }

    /// Take songs out with `take`, and keep them for a moment.
    fn take_out(&mut self, take: impl FnOnce(&mut order::Places, &mut Vec<Entry>) -> Vec<(usize, Entry)>, cx: &mut Context<Self>) {
        let (asked, after) = (self.asked, self.queue.get(self.position).map(|entry| entry.id));
        let mut taken = Vec::new();
        self.rearrange(|places, queue| taken = take(places, queue));
        if !taken.is_empty() {
            let asked = asked - self.asked;
            self.undo = Some(Undo { taken, asked, after, known: order::ids(&self.queue), filled: Vec::new(), until: Instant::now() + UNDO_FOR });
        }
        self.plan_next(cx);
        cx.notify();
    }

    /// Take a track out of the queue. The playing track can't be removed, nor
    /// can the next one once it is too late for that.
    pub(super) fn remove_queued(&mut self, id: Id, cx: &mut Context<Self>) {
        let Some(n) = self.place_of(id).filter(|n| *n != self.position && !self.company.leads()) else { return };
        if self.ask_group(cx, |group, _| group.remove(n)) {
            return;
        }
        if self.gapless_queued && self.next_up == Some(n) && !self.unline(cx) {
            return;
        }
        self.take_out(|places, queue| vec![(n, places.take_out(queue, n))], cx);
    }

    /// Take out all that follows the playing track. One that is in the player
    /// already stays when it is too late to take it back.
    fn clear_rest(&mut self, cx: &mut Context<Self>) {
        if self.company.leads() || self.shares() {
            return;
        }
        let lined_up = self.next_up.filter(|next| self.gapless_queued && *next > self.position);
        let stays = lined_up.filter(|_| !self.unline(cx));
        self.take_out(|places, queue| places.clear(queue, stays), cx);
    }

    /// The library's songs went on where the queue would have ended.
    pub(super) fn filled_up(&mut self, from: usize) {
        if let Some(undo) = &mut self.undo {
            undo.filled.extend(self.queue[from..].iter().map(|entry| entry.id));
        }
    }

    /// Put back what was taken out last, where it was.
    fn undo_queue(&mut self, cx: &mut Context<Self>) {
        if self.company.leads() || self.shares() {
            return;
        }
        let Some(undo) = self.undo.take() else { return };
        let same = undo.after.is_some() && self.queue.get(self.position).map(|entry| entry.id) == undo.after;
        // Its source may have been switched off since.
        let stays = |(_, track): &(usize, Entry)| self.may_play(&track.source_id);
        // Those asked for stood right behind the playing one, so they come first.
        let asked = if same { undo.taken.iter().take(undo.asked).filter(|song| stays(song)).count() } else { 0 };
        let mut taken: Vec<_> = undo.taken.into_iter().filter(stays).collect();
        let lined_up = self.next_up.filter(|_| self.gapless_queued);
        let extra: Vec<usize> = (self.position + 1..self.queue.len())
            .filter(|n| Some(*n) != lined_up && undo.filled.contains(&self.queue[*n].id))
            .collect();
        self.rearrange(|places, queue| {
            for n in extra.into_iter().rev() {
                places.take_out(queue, n);
            }
            if let Some(after) = undo.after {
                places.leave_room(&order::ids(queue), after, &undo.known, &mut taken);
            }
            places.put_back(queue, taken, asked);
        });
        self.plan_next(cx);
        cx.notify();
    }

    /// What was taken out is gone for good after a while.
    pub(super) fn forget_taken(&mut self, cx: &mut Context<Self>) {
        if self.undo.as_ref().is_some_and(|undo| Instant::now() >= undo.until) {
            self.undo = None;
            cx.notify();
        }
    }

    /// Move a queued track to right after the playing one.
    pub(super) fn queue_next(&mut self, id: Id, cx: &mut Context<Self>) {
        let Some(n) = self.place_of(id).filter(|n| *n != self.position && !self.company.leads()) else { return };
        // Taken out from before it, the playing one moves up by one.
        let to = if n < self.position { self.position } else { self.position + 1 };
        if self.ask_group(cx, |group, _| group.move_to(n, to)) {
            return;
        }
        if let Some(undo) = &mut self.undo {
            undo.asked_since(id, n);
        }
        self.rearrange(|places, queue| places.move_up(queue, n));
        self.plan_next(cx);
        cx.notify();
    }

    /// Move a queued track, so that it is at this place then.
    pub(super) fn move_queued(&mut self, id: Id, to: usize, cx: &mut Context<Self>) {
        let Some(n) = self.place_of(id).filter(|_| !self.company.leads()) else { return };
        if self.ask_group(cx, |group, _| group.move_to(n, to)) {
            return;
        }
        self.rearrange(|places, queue| places.move_to(queue, n, to));
        self.plan_next(cx);
        cx.notify();
    }

    // ---- With the keyboard

    /// Whether the keys are the queue's: it is to be seen, and nothing is over it.
    fn queue_has_keys(&self, window: &Window, cx: &App) -> bool {
        self.view == View::Player
            && self.settings.player_panel == PlayerPanel::Queue
            && !self.company.leads()
            && self.focus.is_focused(window)
            && self.search.read(cx).value().trim().is_empty()
            && !(self.visualizer_open || self.show_shortcuts || self.company.open || self.audio_info_open)
            && self.adding.is_none()
            && self.asking.is_none()
    }

    pub(super) fn queue_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let (key, held) = (event.keystroke.key.as_str(), event.keystroke.modifiers);
        let alt = held == Modifiers::alt();
        if !(alt || held == Modifiers::none()) || self.queue.is_empty() || !self.queue_has_keys(window, cx) {
            return;
        }
        let marked = self.queue_mark.and_then(|id| self.place_of(id));
        // With none marked yet they begin beside the playing one.
        let at = marked.unwrap_or(self.position);
        let beside = match key {
            "up" => at.saturating_sub(1),
            "down" => (at + 1).min(self.queue.len() - 1),
            _ => at,
        };
        match (key, marked) {
            ("up" | "down", None) if !alt => self.mark_queued(beside, cx),
            ("up" | "down", Some(_)) if !alt => self.mark_queued(beside, cx),
            ("up" | "down", Some(n)) => {
                self.move_queued(self.queue[n].id, beside, cx);
                if let Some(now) = self.queue_mark.and_then(|id| self.place_of(id)) {
                    self.mark_queued(now, cx);
                }
            }
            ("enter", Some(n)) if !alt => self.play_queued(n, window, cx),
            ("delete", Some(n)) if !alt => {
                self.remove_queued(self.queue[n].id, cx);
                self.mark_queued(n.min(self.queue.len().saturating_sub(1)), cx);
            }
            _ => return,
        }
        cx.stop_propagation();
    }

    fn mark_queued(&mut self, n: usize, cx: &mut Context<Self>) {
        self.queue_mark = self.queue.get(n).map(|entry| entry.id);
        self.queue_scroll.scroll_to_item(n, ScrollStrategy::Nearest);
        cx.notify();
    }

    // ---- With the mouse

    /// Have a row of the queue dragged to another place, and take one there.
    pub(super) fn draggable(&self, row: Stateful<Div>, n: usize, p: Palette, cx: &mut Context<Self>) -> Stateful<Div> {
        let entry = &self.queue[n];
        let (id, title) = (entry.id, entry.title.clone());
        row.when(n != self.position, |row| {
            row.on_drag(Dragged { id, from: n, title }, |dragged, _, _, cx| {
                let Dragged { id, from, ref title } = *dragged;
                cx.new(|_| Dragged { id, from, title: title.clone() })
            })
        })
        // A line on the side it will be at.
        .drag_over::<Dragged>(move |row, dragged, _, _| match dragged.from.cmp(&n) {
            std::cmp::Ordering::Less => row.border_b_2().border_color(p.primary),
            std::cmp::Ordering::Greater => row.border_t_2().border_color(p.primary),
            std::cmp::Ordering::Equal => row,
        })
        .on_drop(cx.listener(move |this, dragged: &Dragged, _, cx| this.move_queued(dragged.id, n, cx)))
    }

    fn drag_speed(&self, window: &Window) -> f32 {
        let list = self.queue_scroll.0.borrow().base_handle.bounds();
        let at = window.mouse_position();
        if at.x < list.left() || at.x > list.right() {
            return 0.;
        }
        edge_speed(f32::from(at.y), f32::from(list.top()), f32::from(list.bottom()))
    }

    /// A song held at an end of the list moves the list on, for as long as it
    /// is held there.
    pub(super) fn scroll_to_drag(&self, window: &mut Window, cx: &App) {
        let speed = if cx.has_active_drag() { self.drag_speed(window) } else { 0. };
        if speed != 0. {
            let handle = self.queue_scroll.0.borrow().base_handle.clone();
            let (now, far) = (handle.offset(), handle.max_offset().y);
            handle.set_offset(point(now.x, (now.y - px(speed)).clamp(-far, px(0.))));
            window.request_animation_frame();
        }
    }

    // ---- How it looks

    /// What stands over the queue: how long it is, or what was just taken out,
    /// and the buttons beside it.
    pub(super) fn queue_frame(&self, p: Palette, cx: &mut Context<Self>) -> Div {
        let detail = match &self.undo {
            Some(undo) => undo.said(),
            None => format!("{} of {}", self.position + 1, plural(self.queue.len(), "track")),
        };
        let undo = self.undo.as_ref().map(|_| {
            Button::new("queue-undo")
                .ghost()
                .rounded(ButtonRounded::Size(px(20.)))
                .label("Undo")
                .on_click(cx.listener(|this, _, _, cx| this.undo_queue(cx)))
        });
        let last = self.position + 1 >= self.queue.len();
        let buttons = h_flex()
            .flex_none()
            .gap_1()
            .children(undo)
            .child(
                icon_button("queue-save", Lucide::ListPlus, "Save as playlist")
                    .on_click(cx.listener(|this, _, window, cx| this.ask(Asking::SaveQueue, window, cx))),
            )
            .child(
                icon_button("queue-clear", Lucide::ListX, "Clear what follows")
                    .disabled(last)
                    .on_click(cx.listener(|this, _, _, cx| this.clear_rest(cx))),
            );
        let naming = (self.asking == Some(Asking::SaveQueue)).then(|| div().px_5().pb_3().child(self.name_panel("Save", p, cx)));
        panel_frame("Queue", detail, Some(buttons.into_any_element()), p)
            .children(naming)
            .on_drag_move(cx.listener(|this, _: &DragMoveEvent<Dragged>, window, cx| {
                if this.drag_speed(window) != 0. {
                    cx.notify();
                }
            }))
    }
}

#[cfg(test)]
mod tests {
    use super::{EDGE, FASTEST, Instant, Locator, Track, Undo, edge_speed};

    #[test]
    fn a_song_held_at_an_end_scrolls_the_list_there() {
        let speed = |y| edge_speed(y, 100., 700.);
        assert_eq!(speed(400.), 0.);
        assert_eq!([speed(100. + EDGE), speed(700. - EDGE)], [0., 0.]);
        assert_eq!([speed(100.), speed(700.)], [-FASTEST, FASTEST]);
        assert_eq!([speed(0.), speed(900.)], [-FASTEST, FASTEST], "also past it, and no faster");
        assert!(speed(690.) > speed(670.) && speed(670.) > 0.);
    }

    #[test]
    fn what_was_removed_is_named_last() {
        let song: Track = serde_json::from_value(serde_json::json!({
            "source_id": "home", "locator": Locator::Subsonic("1".into()), "title": "Alone", "artist": "A", "album": "A",
            "album_artist": "A", "disc": 1, "number": 1, "secs": 60, "added": 0, "cover": null, "cover_id": null,
        }))
        .unwrap();
        let said = |many: usize| {
            let taken = (0..many).map(|n| (n, song.clone().into())).collect();
            Undo { taken, asked: 0, after: None, known: Vec::new(), filled: Vec::new(), until: Instant::now() }.said()
        };
        assert_eq!([said(1), said(2)], ["Removed “Alone”", "Removed 2 tracks"]);
    }

    #[test]
    fn a_song_asked_for_from_behind_what_was_removed_is_as_good_as_new() {
        let song: Track = serde_json::from_value(serde_json::json!({
            "source_id": "home", "locator": Locator::Subsonic("1".into()), "title": "Alone", "artist": "A", "album": "A",
            "album_artist": "A", "disc": 1, "number": 1, "secs": 60, "added": 0, "cover": null, "cover_id": null,
        }))
        .unwrap();
        let known_after = |id, n| {
            let taken = vec![(3, song.clone().into())];
            let mut undo = Undo { taken, asked: 0, after: None, known: vec![10, 11, 12, 13], filled: Vec::new(), until: Instant::now() };
            undo.asked_since(id, n);
            undo.known
        };
        assert_eq!(known_after(13, 3), [10, 11, 12]);
        assert_eq!(known_after(12, 2), [10, 11, 12, 13], "it was in front of it before");
    }
}
