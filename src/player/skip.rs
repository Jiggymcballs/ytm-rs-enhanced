//! What Next, Previous and skipping a disliked song do.

use std::collections::HashSet;
use std::time::Duration;

use super::Repeat;
use super::queue::Queue;

/// Further into a song than this, Previous starts it over instead of going back.
const STARTS_OVER_AFTER: Duration = Duration::from_secs(3);

/// What decides whether a skip goes ahead, and how.
#[derive(Clone, Copy)]
pub struct Now {
    /// A jam's guest plays what the host does.
    pub jam_guest: bool,
    /// The song is ending by itself, and blends into the next whatever the settings for skips.
    pub ending: bool,
    pub automix: bool,
    /// AutoMix's own "when skipping" setting, used in place of crossfade's while it's on.
    pub automix_skips: bool,
    pub crossfade_skips: bool,
}

#[derive(Debug, PartialEq)]
pub enum Then {
    Nothing,
    /// The jam's host is asked to do it.
    AskHost,
    /// The song playing, from its start.
    StartOver,
    /// The queue has moved: its current song plays, blended into or cut to.
    Play { blend: bool },
    /// Playback stops until there's more in the queue to go on to.
    Wait,
}

impl Now {
    /// Next, or the end of a song. Moves `queue` past the songs in `hidden`.
    pub fn next(&self, queue: &mut Queue, hidden: &HashSet<String>) -> Then {
        if self.jam_guest {
            Then::AskHost
        } else if queue.advance_past(hidden) {
            Then::Play { blend: self.ending || if self.automix { self.automix_skips } else { self.crossfade_skips } }
        } else {
            Then::Nothing
        }
    }

    /// Previous, `position` into the song playing. Going back cuts, unlike Next.
    pub fn prev(&self, queue: &mut Queue, hidden: &HashSet<String>, position: Duration) -> Then {
        if self.jam_guest {
            Then::AskHost
        } else if position > STARTS_OVER_AFTER {
            Then::StartOver
        } else if queue.back_past(hidden) {
            Then::Play { blend: false }
        } else {
            Then::Nothing
        }
    }

    /// The song playing was disliked, and those are skipped: it stops even with none to go on to.
    pub fn disliked(&self, queue: &mut Queue, hidden: &HashSet<String>) -> Then {
        if self.jam_guest {
            return Then::Nothing;
        }
        // With just this track in the queue, Repeat all would play it again.
        if queue.repeat == Repeat::All && queue.entries.len() <= 1 && queue.fill.is_none() {
            return Then::Wait;
        }
        match self.next(queue, hidden) {
            Then::Nothing => Then::Wait,
            then => then,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Track;

    const PLAIN: Now = Now { jam_guest: false, ending: false, automix: false, automix_skips: false, crossfade_skips: false };
    const GUEST: Now = Now { jam_guest: true, ..PLAIN };
    const CUT: Then = Then::Play { blend: false };
    const BLEND: Then = Then::Play { blend: true };

    fn queue(ids: &[&str], at: usize, repeat: Repeat) -> Queue {
        let mut q = Queue::new(repeat);
        q.replace(ids.iter().map(|id| Track { id: id.to_string(), ..Default::default() }).collect(), at, None);
        q
    }

    fn hidden(ids: &[&str]) -> HashSet<String> {
        ids.iter().map(|id| id.to_string()).collect()
    }

    fn secs(s: f32) -> Duration {
        Duration::from_secs_f32(s)
    }

    #[test]
    fn next_and_previous_pass_hidden_songs() {
        let (mut q, h) = (queue(&["a", "b", "c"], 0, Repeat::Off), hidden(&["b"]));
        assert_eq!(PLAIN.next(&mut q, &h), CUT);
        assert_eq!(q.index, Some(2));
        assert_eq!(PLAIN.prev(&mut q, &h, secs(0.0)), CUT);
        assert_eq!(q.index, Some(0));
    }

    #[test]
    fn with_only_hidden_songs_or_none_left_nothing_happens() {
        let (mut q, h) = (queue(&["a", "b", "c"], 1, Repeat::Off), hidden(&["a", "c"]));
        assert_eq!(PLAIN.next(&mut q, &h), Then::Nothing);
        assert_eq!(PLAIN.prev(&mut q, &h, secs(0.0)), Then::Nothing);
        assert_eq!(q.index, Some(1));
        let mut q = queue(&["a"], 0, Repeat::Off);
        assert_eq!(PLAIN.next(&mut q, &hidden(&[])), Then::Nothing);
        assert_eq!(PLAIN.prev(&mut q, &hidden(&[]), secs(3.0)), Then::Nothing);
    }

    #[test]
    fn previous_starts_the_song_over_once_past_three_seconds() {
        let (mut q, h) = (queue(&["a", "b"], 1, Repeat::Off), hidden(&[]));
        assert_eq!(PLAIN.prev(&mut q, &h, secs(3.1)), Then::StartOver);
        assert_eq!(q.index, Some(1));
        assert_eq!(PLAIN.prev(&mut q, &h, secs(3.0)), CUT);
        assert_eq!(q.index, Some(0));
    }

    #[test]
    fn a_skip_blends_by_the_setting_of_what_is_on() {
        for (automix, automix_skips, crossfade_skips, then) in [
            (false, false, false, CUT),
            (false, true, false, CUT),
            (false, false, true, BLEND),
            (true, false, true, CUT),
            (true, true, false, BLEND),
        ] {
            let now = Now { automix, automix_skips, crossfade_skips, ..PLAIN };
            assert_eq!(now.next(&mut queue(&["a", "b"], 0, Repeat::Off), &hidden(&[])), then);
        }
    }

    #[test]
    fn a_song_ending_blends_whatever_the_settings_for_skips() {
        for automix in [false, true] {
            let now = Now { ending: true, automix, ..PLAIN };
            assert_eq!(now.next(&mut queue(&["a", "b"], 0, Repeat::Off), &hidden(&[])), BLEND);
        }
    }

    #[test]
    fn skipping_during_a_blend_goes_from_the_song_blending_in() {
        let (mut q, h) = (queue(&["a", "b", "c"], 0, Repeat::Off), hidden(&[]));
        // "a" ends: "b" blends in, and is the current song from then on.
        assert_eq!(Now { ending: true, ..PLAIN }.next(&mut q, &h), BLEND);
        assert_eq!(PLAIN.next(&mut q, &h), CUT);
        assert_eq!(q.index, Some(2));
        // Previous goes by the time into "b" too.
        q.index = Some(1);
        assert_eq!(PLAIN.prev(&mut q, &h, secs(1.0)), CUT);
        assert_eq!(q.index, Some(0));
    }

    #[test]
    fn a_guest_asks_the_host_and_keeps_a_disliked_song() {
        let (mut q, h) = (queue(&["a", "b", "c"], 1, Repeat::Off), hidden(&[]));
        assert_eq!(GUEST.next(&mut q, &h), Then::AskHost);
        assert_eq!(GUEST.prev(&mut q, &h, secs(9.0)), Then::AskHost);
        assert_eq!(GUEST.disliked(&mut q, &h), Then::Nothing);
        assert_eq!(q.index, Some(1));
    }

    #[test]
    fn a_disliked_song_stops_even_with_none_to_go_on_to() {
        let h = hidden(&[]);
        let blends = Now { crossfade_skips: true, ..PLAIN };
        assert_eq!(blends.disliked(&mut queue(&["a", "b"], 0, Repeat::Off), &h), BLEND);
        assert_eq!(PLAIN.disliked(&mut queue(&["a", "b"], 1, Repeat::Off), &h), Then::Wait);
        // Repeat all doesn't bring it back when it's the only one, but does go round.
        assert_eq!(PLAIN.disliked(&mut queue(&["a"], 0, Repeat::All), &h), Then::Wait);
        assert_eq!(PLAIN.disliked(&mut queue(&["a", "b"], 1, Repeat::All), &h), CUT);
    }
}
