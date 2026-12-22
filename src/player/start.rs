//! Where the current song starts from, as which version, and whether it blends in.

use std::time::Duration;

#[derive(Clone, Copy, PartialEq)]
pub enum Start {
    Usual,
    /// The same play going on as its song version or its music video.
    Swap,
    /// From a playlist kept offline.
    Kept,
}

/// What decides how the current song starts.
#[derive(Clone, Copy)]
pub struct Now {
    pub start: Start,
    /// Where it's asked to start from.
    pub at: Duration,
    /// A new play for the account's history, not the same one going on.
    pub report: bool,
    /// Picked by the listener, rather than come to by Next, the queue or radio.
    pub picked: bool,
    /// Song was picked on a music video's switch while it was paused.
    pub as_song: bool,
    /// Where it was left last time, for a long one.
    pub left: Option<Duration>,
    /// Another version of it is what plays now.
    pub stand_in: bool,
    pub jam: bool,
    /// A jam's guest plays what the host does.
    pub jam_guest: bool,
    /// It's to blend with the song before it.
    pub blend: bool,
    pub automix: bool,
}

#[derive(Debug, PartialEq)]
pub struct Then {
    pub from: Duration,
    /// Where it picks up from last time, for the listener to be told.
    pub resumed: Option<Duration>,
    /// The version playing in its place goes on.
    pub carries: bool,
    /// It plays as its song version, if it's a music video and the listener wants songs.
    pub song_version: bool,
    /// Blended into, rather than cut to.
    pub blend: bool,
    pub automix_blend: bool,
}

impl Now {
    /// `linked`: where the link that was opened says to start. Only asked when it counts,
    /// since asking uses it up.
    pub fn then(&self, linked: impl FnOnce() -> Option<Duration>) -> Then {
        let kept = self.start == Start::Kept;
        let swap = (self.as_song && !kept) || self.start == Start::Swap;
        // A link's time goes before where it was left (#597).
        let linked = if self.at.is_zero() && !swap && !kept { linked() } else { None };
        // A long track picked again picks up where it was left (not in a jam, which plays
        // at the host's position). Come to by Next, the queue or radio, it starts over.
        let resumed = self.left.filter(|_| linked.is_none() && self.picked && self.at.is_zero() && self.report && !swap && !self.jam);
        let at = resumed.unwrap_or(self.at);
        // Picking up mid-song (a resume, a download that broke off): the position is the
        // song version's when one was playing, so that goes on; a music video stays one.
        // Likewise a song's music video.
        let carries = self.stand_in && !kept && (swap || !at.is_zero()) && !self.jam;
        // A link's time is a new play starting partway in: no picking up, as from 0:00.
        let from = linked.unwrap_or(at);
        Then {
            from,
            resumed,
            carries,
            // A carried song version goes with its music video, which plays if the song won't.
            // A kept row uses the current preference even when its play starts partway in.
            song_version: !carries && (at.is_zero() || swap || kept),
            // A song running into the next crossfades (so does Next, when that's switched
            // on); going back or picking a song cuts over. A jam's guest starts the next
            // song where the host is in it, a little past its start.
            blend: self.blend && (from.is_zero() || self.jam_guest),
            automix_blend: self.automix && self.blend && from.is_zero(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ZERO: Duration = Duration::ZERO;
    const MID: Duration = Duration::from_secs(90);
    const LEFT: Duration = Duration::from_secs(1500);
    /// Next, or the queue running on.
    const PLAIN: Now = Now {
        start: Start::Usual,
        at: ZERO,
        report: true,
        picked: false,
        as_song: false,
        left: None,
        stand_in: false,
        jam: false,
        jam_guest: false,
        blend: false,
        automix: false,
    };
    const FRESH: Then = Then { from: ZERO, resumed: None, carries: false, song_version: true, blend: false, automix_blend: false };

    fn unlinked(now: Now) -> Then {
        now.then(|| None)
    }

    #[test]
    fn a_new_play_starts_at_zero_and_leaves_the_last_stand_in_behind() {
        assert_eq!(unlinked(PLAIN), FRESH);
        assert_eq!(unlinked(Now { stand_in: true, ..PLAIN }), FRESH);
    }

    #[test]
    fn a_song_picked_up_partway_goes_on_as_the_version_that_played() {
        // Last session's song, or a download that broke off.
        let now = Now { at: MID, report: false, ..PLAIN };
        assert_eq!(unlinked(now), Then { from: MID, song_version: false, ..FRESH });
        assert_eq!(unlinked(Now { stand_in: true, ..now }), Then { from: MID, carries: true, song_version: false, ..FRESH });
        // Everyone in a jam plays the host's upload.
        assert_eq!(unlinked(Now { stand_in: true, jam: true, ..now }), Then { from: MID, song_version: false, ..FRESH });
    }

    #[test]
    fn a_long_track_picks_up_where_it_was_left_only_when_picked() {
        let now = Now { left: Some(LEFT), picked: true, ..PLAIN };
        assert_eq!(unlinked(now), Then { from: LEFT, resumed: Some(LEFT), song_version: false, ..FRESH });
        for now in [Now { picked: false, ..now }, Now { jam: true, ..now }, Now { report: false, ..now }] {
            assert_eq!(unlinked(now), FRESH);
        }
        assert_eq!(unlinked(Now { at: MID, ..now }).from, MID);
        assert_eq!(unlinked(Now { start: Start::Swap, ..now }).resumed, None);
    }

    #[test]
    fn a_links_time_goes_before_where_it_was_left_and_is_used_up_only_by_a_new_play() {
        let now = Now { left: Some(LEFT), picked: true, stand_in: true, ..PLAIN };
        assert_eq!(now.then(|| Some(MID)), Then { from: MID, ..FRESH });
        for now in [Now { at: MID, ..now }, Now { start: Start::Swap, ..now }, Now { start: Start::Kept, ..now }, Now { as_song: true, ..now }] {
            now.then(|| panic!("the link was asked"));
        }
    }

    #[test]
    fn swapping_versions_keeps_the_place_and_looks_the_song_up_unless_a_video_stands_in() {
        for at in [ZERO, MID] {
            let to_song = Now { start: Start::Swap, at, report: false, ..PLAIN };
            assert_eq!(unlinked(to_song), Then { from: at, ..FRESH });
            assert_eq!(unlinked(Now { stand_in: true, ..to_song }), Then { from: at, carries: true, song_version: false, ..FRESH });
            // Song picked while paused, then Play.
            assert_eq!(unlinked(Now { start: Start::Usual, as_song: true, ..to_song }), Then { from: at, ..FRESH });
        }
    }

    #[test]
    fn a_kept_song_is_never_a_swap_but_can_pick_up_where_it_was_left() {
        let now = Now { start: Start::Kept, as_song: true, stand_in: true, picked: true, left: Some(LEFT), ..PLAIN };
        assert_eq!(unlinked(now), Then { from: LEFT, resumed: Some(LEFT), ..FRESH });
    }

    #[test]
    fn only_a_song_starting_from_its_beginning_blends_except_for_a_guest() {
        let now = Now { blend: true, automix: true, ..PLAIN };
        assert_eq!(unlinked(now), Then { blend: true, automix_blend: true, ..FRESH });
        assert_eq!(unlinked(Now { automix: false, ..now }), Then { blend: true, ..FRESH });
        assert_eq!(unlinked(Now { blend: false, ..now }), FRESH);
        let partway = unlinked(Now { at: MID, ..now });
        assert!(!partway.blend && !partway.automix_blend);
        let linked = now.then(|| Some(MID));
        assert!(!linked.blend && !linked.automix_blend);
        let guest = unlinked(Now { at: MID, jam: true, jam_guest: true, ..now });
        assert!(guest.blend && !guest.automix_blend);
    }
}
