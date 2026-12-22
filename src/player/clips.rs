//! Which songs' animated covers are looked up, and which answers are taken.

use crate::canvas::{Found, Source};
use crate::model::Track;

use super::queue::Queue;

/// How animated covers are asked for.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Asking {
    pub source: Source,
    pub spotify_signed_in: bool,
}

/// One song's animated cover: asked for, then found or not.
#[derive(Debug, PartialEq)]
pub struct Lookup {
    pub id: String,
    asking: Asking,
    /// The answer is in (tells "none found" from "under way").
    resolved: bool,
    pub clip: Option<Found>,
}

/// Where the current song's cover comes from.
#[derive(Debug, PartialEq)]
pub enum Want {
    /// Its lookup is already the current one.
    Kept,
    /// The next song's lookup takes over.
    Next,
    /// It's asked for.
    Ask,
}

#[derive(Debug, PartialEq)]
pub enum Slot {
    Current,
    Next,
}

impl Lookup {
    pub fn new(id: String, asking: Asking) -> Self {
        Self { id, asking, resolved: false, clip: None }
    }

    /// Whether it's `id`'s, asked for as `asking` would now.
    fn is_for(&self, id: &str, asking: Asking) -> bool {
        self.id == id && self.asking.source == asking.source && (!asking.source.uses_spotify() || self.asking.spotify_signed_in == asking.spotify_signed_in)
    }

    /// Whether an answer about `id` from `source` is this one's.
    pub fn awaits(&self, id: &str, source: Source) -> bool {
        self.id == id && self.asking.source == source
    }

    pub fn answer(&mut self, clip: Option<Found>) {
        self.clip = clip;
        self.resolved = true;
    }
}

/// Where the cover of the current song, `id`, comes from.
pub fn wanted(current: Option<&Lookup>, next: Option<&Lookup>, id: &str, asking: Asking) -> Want {
    if current.is_some_and(|c| c.is_for(id, asking)) {
        Want::Kept
    } else if next.is_some_and(|n| n.resolved && n.is_for(id, asking)) {
        // Not one still under way: the prefetch for the songs after `id` cancels it, and
        // it'd never be answered.
        Want::Next
    } else {
        Want::Ask
    }
}

/// Which lookup a prefetch's answer is for, if either.
pub fn prefetched_for(current: Option<&Lookup>, next: Option<&Lookup>, id: &str, source: Source) -> Option<Slot> {
    if current.is_some_and(|c| c.awaits(id, source) && !c.resolved) {
        Some(Slot::Current)
    } else if next.is_some_and(|n| n.awaits(id, source)) {
        Some(Slot::Next)
    } else {
        None
    }
}

/// What decides which covers are looked up ahead.
pub struct Now<'a> {
    pub on: bool,
    pub window_hidden: bool,
    /// How many songs ahead.
    pub ahead: usize,
    pub asking: Asking,
    pub queue: &'a Queue,
}

/// What becomes of the next song's lookup.
#[derive(Debug, PartialEq)]
pub enum NextUp {
    Keep,
    Drop,
    Replace(Lookup),
}

#[derive(Debug, PartialEq)]
pub struct Then {
    pub next: NextUp,
    /// The songs to look up ahead in place of those before; empty stops it.
    pub ask: Option<Vec<Track>>,
}

/// The covers looked up ahead.
#[derive(Default)]
pub struct Prefetch {
    /// The songs last asked for, and how.
    asked: Option<(Vec<String>, Asking)>,
}

impl Prefetch {
    /// Run every frame. `next`: the next song's lookup so far.
    pub fn tick(&mut self, now: &Now, next: Option<&Lookup>) -> Then {
        if !now.on || now.ahead == 0 {
            return self.stop();
        }
        if now.window_hidden {
            return Then { next: NextUp::Keep, ask: None };
        }
        let upcoming = now.queue.upcoming_tracks(now.ahead);
        let Some(first) = upcoming.first() else { return self.stop() };
        let next = if next.is_some_and(|n| n.is_for(&first.id, now.asking)) {
            NextUp::Keep
        } else {
            NextUp::Replace(Lookup::new(first.id.clone(), now.asking))
        };
        let key = (upcoming.iter().map(|t| t.id.clone()).collect(), now.asking);
        let changed = self.asked.as_ref() != Some(&key);
        self.asked = Some(key);
        Then { next, ask: changed.then_some(upcoming) }
    }

    fn stop(&mut self) -> Then {
        Then { next: NextUp::Drop, ask: self.asked.take().map(|_| Vec::new()) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::player::Repeat;

    const SPOTIFY: Asking = Asking { source: Source::SpotifyFirst, spotify_signed_in: true };
    const SIGNED_OUT: Asking = Asking { spotify_signed_in: false, ..SPOTIFY };
    const APPLE: Asking = Asking { source: Source::AppleOnly, spotify_signed_in: true };

    fn queue(ids: &[&str]) -> Queue {
        let mut q = Queue::new(Repeat::Off);
        q.replace(ids.iter().map(|id| Track { id: (*id).into(), ..Default::default() }).collect::<Vec<_>>(), 0, None);
        q
    }

    fn now(queue: &Queue) -> Now<'_> {
        Now { on: true, window_hidden: false, ahead: 2, asking: SPOTIFY, queue }
    }

    fn lookup(id: &str) -> Lookup {
        Lookup::new(id.into(), SPOTIFY)
    }

    fn answered(id: &str) -> Lookup {
        let mut l = lookup(id);
        l.answer(None);
        l
    }

    /// The songs asked for, if any were.
    fn asked(then: &Then) -> Option<Vec<&str>> {
        then.ask.as_ref().map(|t| t.iter().map(|t| t.id.as_str()).collect())
    }

    #[test]
    fn a_song_keeps_its_lookup_until_how_its_asked_for_changes() {
        let a = lookup("a");
        assert_eq!(wanted(Some(&a), None, "a", SPOTIFY), Want::Kept);
        assert_eq!(wanted(Some(&a), None, "b", SPOTIFY), Want::Ask);
        assert_eq!(wanted(Some(&a), None, "a", APPLE), Want::Ask);
        assert_eq!(wanted(Some(&a), None, "a", SIGNED_OUT), Want::Ask);
        assert_eq!(wanted(None, None, "a", SPOTIFY), Want::Ask);
        // Signing in to Spotify changes nothing for Apple's covers.
        let a = Lookup::new("a".into(), APPLE);
        assert_eq!(wanted(Some(&a), None, "a", Asking { spotify_signed_in: false, ..APPLE }), Want::Kept);
    }

    #[test]
    fn a_prefetched_cover_stands_in_only_once_its_lookup_is_back() {
        let a = answered("a");
        // Skipped to before the lookup came back (quick skips): it's asked for again.
        assert_eq!(wanted(Some(&a), Some(&lookup("b")), "b", SPOTIFY), Want::Ask);
        // Back, with a clip or without one.
        let b = answered("b");
        assert_eq!(wanted(Some(&a), Some(&b), "b", SPOTIFY), Want::Next);
        assert_eq!(wanted(Some(&a), Some(&b), "c", SPOTIFY), Want::Ask);
        assert_eq!(wanted(Some(&a), Some(&b), "b", APPLE), Want::Ask);
        assert_eq!(wanted(Some(&a), Some(&b), "b", SIGNED_OUT), Want::Ask);
    }

    #[test]
    fn a_late_answer_is_only_taken_by_the_song_and_source_it_was_for() {
        let (a, b, b_back) = (lookup("a"), lookup("b"), answered("b"));
        assert!(a.awaits("a", SPOTIFY.source));
        assert!(!a.awaits("b", SPOTIFY.source));
        assert!(!a.awaits("a", APPLE.source));
        let to = |current, next, id| prefetched_for(current, next, id, SPOTIFY.source);
        assert_eq!(to(Some(&a), Some(&b), "b"), Some(Slot::Next));
        // Started playing meanwhile.
        assert_eq!(to(Some(&b), None, "b"), Some(Slot::Current));
        // Already answered: the clip playing isn't started again.
        assert_eq!(to(Some(&b_back), None, "b"), None);
        assert_eq!(to(Some(&a), Some(&b), "c"), None);
        assert_eq!(prefetched_for(Some(&a), Some(&b), "b", APPLE.source), None);
    }

    #[test]
    fn covers_ahead_are_asked_for_once_and_again_when_the_queue_moves() {
        let mut p = Prefetch::default();
        let mut q = queue(&["a", "b", "c", "d"]);
        let then = p.tick(&now(&q), None);
        assert_eq!(asked(&then), Some(vec!["b", "c"]));
        assert_eq!(then.next, NextUp::Replace(lookup("b")));
        let b = answered("b");
        assert_eq!(p.tick(&now(&q), Some(&b)), Then { next: NextUp::Keep, ask: None });
        // A song put in further on: the next one's stays.
        q = queue(&["a", "b", "x", "c"]);
        let then = p.tick(&now(&q), Some(&b));
        assert_eq!(asked(&then), Some(vec!["b", "x"]));
        assert_eq!(then.next, NextUp::Keep);
        assert!(q.advance());
        let then = p.tick(&now(&q), Some(&b));
        assert_eq!(asked(&then), Some(vec!["x", "c"]));
        assert_eq!(then.next, NextUp::Replace(lookup("x")));
    }

    #[test]
    fn another_source_or_signing_out_asks_again() {
        let (mut p, q, b) = (Prefetch::default(), queue(&["a", "b"]), answered("b"));
        p.tick(&now(&q), None);
        for asking in [SIGNED_OUT, APPLE] {
            let then = p.tick(&Now { asking, ..now(&q) }, Some(&b));
            assert_eq!(asked(&then), Some(vec!["b"]));
            assert_eq!(then.next, NextUp::Replace(Lookup::new("b".into(), asking)));
        }
    }

    #[test]
    fn turned_off_or_at_the_queues_end_it_stops_once() {
        let (q, last, b) = (queue(&["a", "b"]), queue(&["a"]), answered("b"));
        for off in [Now { on: false, ..now(&q) }, Now { ahead: 0, ..now(&q) }, now(&last)] {
            let mut p = Prefetch::default();
            p.tick(&now(&q), None);
            assert_eq!(p.tick(&off, Some(&b)), Then { next: NextUp::Drop, ask: Some(Vec::new()) });
            assert_eq!(p.tick(&off, None), Then { next: NextUp::Drop, ask: None });
        }
    }

    #[test]
    fn a_hidden_window_leaves_everything_as_it_is() {
        let (mut p, mut q, b) = (Prefetch::default(), queue(&["a", "b", "c"]), answered("b"));
        p.tick(&now(&q), None);
        assert!(q.advance());
        assert_eq!(p.tick(&Now { window_hidden: true, ..now(&q) }, Some(&b)), Then { next: NextUp::Keep, ask: None });
        // Shown again, it catches up.
        assert_eq!(asked(&p.tick(&now(&q), Some(&b))), Some(vec!["c"]));
    }
}
