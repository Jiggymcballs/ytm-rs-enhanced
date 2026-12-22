//! What follows when the playing song ends, or comes close enough to blend into the next.

/// What's playing, and what decides how it ends.
#[derive(Clone, Copy)]
pub struct Now {
    /// The current play: an event for any other is stale.
    pub generation: u64,
    /// A jam's guest plays what the host does.
    pub jam_guest: bool,
    /// The sleep timer is set to the song's end.
    pub sleep_at_end: bool,
    /// Where the A-B loop playing starts, in seconds.
    pub loop_start: Option<f64>,
    pub repeats_one: bool,
}

#[derive(Debug, PartialEq)]
pub enum Then {
    Nothing,
    Sleep,
    /// Back to the A-B loop's start, in seconds.
    LoopBack(f64),
    Again,
    Next,
}

impl Now {
    /// Play `generation` ran out.
    pub fn finished(&self, generation: u64) -> Then {
        if generation != self.generation || self.jam_guest {
            Then::Nothing
        } else if self.sleep_at_end {
            Then::Sleep
        } else if let Some(start) = self.loop_start {
            // A-B repeat comes before the next song: a song that ran out (or began
            // fading out) inside its loop goes back to the loop's start.
            Then::LoopBack(start)
        } else if self.repeats_one {
            Then::Again
        } else {
            Then::Next
        }
    }

    /// Play `generation` is where it would crossfade into the next song, or into itself again
    /// on Repeat one. `sought`: a seek landed past that point.
    pub fn ending(&self, generation: u64, sought: bool) -> Then {
        // With the sleep timer set to the song's end, it plays out instead (`finished`).
        // Looping a stretch, `keep_looping` goes back at its end: a song whose music
        // ends before its length asks for the next one before that end (and asks
        // again after the seek back). Missed, `finished` goes back.
        if generation != self.generation || self.jam_guest || self.sleep_at_end || self.loop_start.is_some() {
            Then::Nothing
        } else if !self.repeats_one {
            Then::Next
        } else if sought {
            // Sought into the blend: the end plays out, and `finished` starts it again.
            Then::Nothing
        } else {
            Then::Again
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PLAIN: Now = Now { generation: 2, jam_guest: false, sleep_at_end: false, loop_start: None, repeats_one: false };
    const ALL: Now = Now { generation: 2, jam_guest: true, sleep_at_end: true, loop_start: Some(30.0), repeats_one: true };

    #[test]
    fn a_song_goes_on_to_the_next_even_when_sought_into_the_blend() {
        assert_eq!(PLAIN.finished(2), Then::Next);
        assert_eq!(PLAIN.ending(2, false), Then::Next);
        assert_eq!(PLAIN.ending(2, true), Then::Next);
    }

    #[test]
    fn a_stale_play_changes_nothing() {
        for now in [PLAIN, Now { jam_guest: false, ..ALL }, Now { repeats_one: true, ..PLAIN }] {
            for generation in [1, 3] {
                assert_eq!(now.finished(generation), Then::Nothing);
                assert_eq!(now.ending(generation, false), Then::Nothing);
            }
        }
    }

    #[test]
    fn repeat_one_plays_again_but_not_before_the_end_when_sought_there() {
        let now = Now { repeats_one: true, ..PLAIN };
        assert_eq!(now.finished(2), Then::Again);
        assert_eq!(now.ending(2, false), Then::Again);
        assert_eq!(now.ending(2, true), Then::Nothing);
    }

    #[test]
    fn a_guest_then_the_sleep_timer_then_the_loop_come_before_repeat_one() {
        assert_eq!(ALL.finished(2), Then::Nothing);
        let host = Now { jam_guest: false, ..ALL };
        assert_eq!(host.finished(2), Then::Sleep);
        let awake = Now { sleep_at_end: false, ..host };
        assert_eq!(awake.finished(2), Then::LoopBack(30.0));
        assert_eq!(Now { loop_start: None, ..awake }.finished(2), Then::Again);
    }

    #[test]
    fn a_guest_the_sleep_timer_and_a_loop_each_rule_out_the_blend() {
        for now in [Now { jam_guest: true, ..PLAIN }, Now { sleep_at_end: true, ..PLAIN }, Now { loop_start: Some(0.0), ..PLAIN }] {
            assert_eq!(now.ending(2, false), Then::Nothing);
            assert_eq!(Now { repeats_one: true, ..now }.ending(2, false), Then::Nothing);
        }
    }
}
