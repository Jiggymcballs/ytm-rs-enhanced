//! The number each play goes by, how the current one stands, and the next song staged to
//! follow without a gap.

use std::collections::HashSet;
use std::sync::atomic::Ordering;
use std::time::Duration;

use crate::audio::AudioStatus;
use crate::model::Track;

use super::queue::Queue;

/// What decides whether a next song is staged, and which.
pub struct Now<'a> {
    /// Gapless is on, and nothing rules it out: crossfade, AutoMix or being a jam's guest.
    pub on: bool,
    /// Music videos play as their song versions.
    pub song_versions: bool,
    pub queue: &'a Queue,
    pub hidden: &'a HashSet<String>,
}

impl Now<'_> {
    fn wants_song(&self, t: &Track) -> bool {
        self.song_versions && t.music_video
    }
}

/// The next track staged into the audio engine for gapless handoff behind `after`.
pub struct Staged {
    pub after: u64,
    pub generation: u64,
    pub repeat_one: bool,
    pub want_song: bool,
    pub track: Track,
    /// The song version found for it.
    pub song: Option<Track>,
}

#[derive(Default)]
pub struct Plays {
    generation: u64,
    /// Numbers plays and staged songs alike, so none is given twice.
    counter: u64,
    staged: Option<Staged>,
    /// The current song waits, paused and not loaded: Play starts it from here.
    pub resume_at: Option<Duration>,
    /// Playing that song is a new play, not last session's going on.
    pub resume_counts: bool,
    /// The last song ended with nothing after it: radio carries on from there.
    pub ended: bool,
    /// The current song is still loading.
    pub buffering: bool,
    /// Whether the most recent track switch was an AutoMix blend (gates cover/Canvas bleed
    /// so manual skips and non-AutoMix playback switch cleanly without bleeding covers).
    pub last_change_automix: bool,
}

impl Plays {
    /// The current play: an answer or event for any other is stale.
    pub fn generation(&self) -> u64 {
        self.generation
    }

    pub fn staged(&self) -> Option<&Staged> {
        self.staged.as_ref()
    }

    fn alloc(&mut self) -> u64 {
        self.counter += 1;
        self.counter
    }

    /// A new play: whatever the audio still gets for the one before is dropped.
    pub fn begin(&mut self, status: &AudioStatus) {
        self.generation = self.alloc();
        status.wanted_gen.store(self.generation, Ordering::Relaxed);
    }

    /// `queue`'s current song starts loading, and is the current play. `automix_blend`:
    /// AutoMix blends it with the one before.
    pub fn start(&mut self, queue: &mut Queue, automix_blend: bool, status: &AudioStatus) {
        self.begin(status);
        queue.started();
        queue.expect_playback(self.generation);
        self.under_way(true, automix_blend);
    }

    /// The audio went on to the staged song by itself: it's the current play.
    pub fn went_on_to(&mut self, generation: u64) {
        self.generation = generation;
        self.under_way(false, false);
    }

    /// Another song is the current play: nothing of how the last one stood holds for it.
    fn under_way(&mut self, buffering: bool, automix_blend: bool) {
        self.resume_at = None;
        self.resume_counts = false;
        self.ended = false;
        self.buffering = buffering;
        self.last_change_automix = automix_blend;
    }

    /// Picks the song to follow play `after`, if one is to, for its decoder to be made
    /// ahead of the end.
    pub fn stage(&mut self, after: u64, now: &Now, status: &AudioStatus) -> Option<&Staged> {
        if after != self.generation || !now.on {
            return None;
        }
        let repeat_one = now.queue.repeats_one(now.hidden);
        let track = now.queue.gapless_next(repeat_one, now.hidden)?.clone();
        let generation = self.alloc();
        status.staged_gen.store(generation, Ordering::Release);
        Some(self.staged.insert(Staged { after, generation, repeat_one, want_song: now.wants_song(&track), track, song: None }))
    }

    /// Whether something is staged that no longer is what plays next.
    pub fn staged_outdated(&self, now: &Now) -> bool {
        let Some(staged) = &self.staged else { return false };
        let repeat_one = now.queue.repeats_one(now.hidden);
        !(now.on
            && staged.after == self.generation
            && staged.repeat_one == repeat_one
            && now.queue.gapless_next(repeat_one, now.hidden).is_some_and(|t| t.id == staged.track.id && now.wants_song(t) == staged.want_song))
    }

    /// Lets go of what's staged; whether anything was, for the audio to be told too.
    #[must_use]
    pub fn clear_staged(&mut self, status: &AudioStatus) -> bool {
        let had = self.staged.take().is_some();
        if had {
            status.staged_gen.store(0, Ordering::Release);
        }
        had
    }

    /// What was staged as `generation`, now that it plays. Anything else staged goes too.
    pub fn take_staged(&mut self, generation: u64) -> Option<Staged> {
        self.staged.take().filter(|s| s.generation == generation)
    }

    /// The song version of `listed`, staged as `generation`, was found.
    pub fn found_song(&mut self, generation: u64, listed: &str, song: Track) {
        if let Some(staged) = self.staged.as_mut().filter(|s| s.generation == generation && s.track.id == listed) {
            staged.song = Some(song);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::player::Repeat;

    fn track(id: &str) -> Track {
        Track { id: id.into(), ..Default::default() }
    }

    /// "a" (playing), then the music video "b", then "c".
    fn queue() -> Queue {
        let mut q = Queue::new(Repeat::Off);
        q.replace(vec![track("a"), Track { music_video: true, ..track("b") }, track("c")], 0, None);
        q
    }

    fn now<'a>(queue: &'a Queue, hidden: &'a HashSet<String>) -> Now<'a> {
        Now { on: true, song_versions: false, queue, hidden }
    }

    /// Play 1, with "b" staged as 2.
    fn staged(status: &AudioStatus) -> Plays {
        let mut p = Plays::default();
        p.begin(status);
        assert_eq!(p.stage(1, &now(&queue(), &HashSet::new()), status).unwrap().track.id, "b");
        p
    }

    fn gens(status: &AudioStatus) -> (u64, u64) {
        (status.wanted_gen.load(Ordering::Relaxed), status.staged_gen.load(Ordering::Relaxed))
    }

    #[test]
    fn a_number_is_never_given_twice() {
        let status = AudioStatus::default();
        let mut p = staged(&status);
        assert_eq!((p.generation(), gens(&status)), (1, (1, 2)));
        // The staged song took 2, dropped or not.
        assert!(p.clear_staged(&status));
        p.begin(&status);
        assert_eq!((p.generation(), gens(&status)), (3, (3, 0)));
    }

    #[test]
    fn nothing_is_staged_for_a_stale_play_or_while_ruled_out() {
        let (status, q, hidden) = (AudioStatus::default(), queue(), HashSet::new());
        let mut p = Plays::default();
        p.begin(&status);
        p.begin(&status);
        assert!(p.stage(1, &now(&q, &hidden), &status).is_none());
        assert!(p.stage(2, &Now { on: false, ..now(&q, &hidden) }, &status).is_none());
        assert!(p.stage(2, &now(&q, &HashSet::from(["b".to_owned()])), &status).is_none());
        assert!(p.staged().is_none());
        assert_eq!(gens(&status), (2, 0));
        assert_eq!(p.stage(2, &now(&q, &hidden), &status).unwrap().after, 2);
    }

    #[test]
    fn whatever_changes_what_plays_next_outdates_the_staged_song() {
        let (status, mut q, hidden) = (AudioStatus::default(), queue(), HashSet::new());
        let mut p = staged(&status);
        assert!(!p.staged_outdated(&now(&q, &hidden)));
        assert!(p.staged_outdated(&Now { on: false, ..now(&q, &hidden) }));
        assert!(p.staged_outdated(&Now { song_versions: true, ..now(&q, &hidden) }));
        assert!(p.staged_outdated(&now(&q, &HashSet::from(["b".to_owned()]))));
        q.repeat = Repeat::One;
        assert!(p.staged_outdated(&now(&q, &hidden)));
        q.repeat = Repeat::Off;
        assert!(q.advance());
        assert!(p.staged_outdated(&now(&q, &hidden)), "\"c\" is next now");
        // A new play leaves it behind, even with the same song next.
        p.begin(&status);
        assert!(p.staged_outdated(&now(&queue(), &hidden)));
        // Nothing staged, nothing outdated.
        assert!(p.clear_staged(&status) && !p.clear_staged(&status));
        assert!(!p.staged_outdated(&now(&q, &hidden)));
    }

    #[test]
    fn repeat_one_stages_the_song_itself() {
        let (status, mut q) = (AudioStatus::default(), queue());
        q.repeat = Repeat::One;
        let mut p = Plays::default();
        p.begin(&status);
        let s = p.stage(1, &now(&q, &HashSet::new()), &status).unwrap();
        assert!(s.repeat_one && s.track.id == "a");
    }

    #[test]
    fn only_the_staged_play_is_taken_over() {
        let status = AudioStatus::default();
        assert!(staged(&status).take_staged(7).is_none());
        let mut p = staged(&status);
        let s = p.take_staged(2).unwrap();
        p.went_on_to(s.generation);
        assert!(p.generation() == 2 && p.staged().is_none());
        p.begin(&status);
        assert_eq!(p.generation(), 3);
    }

    #[test]
    fn a_song_starting_or_going_on_leaves_nothing_of_how_the_last_one_stood() {
        let status = AudioStatus::default();
        let waiting = || Plays { resume_at: Some(Duration::from_secs(9)), resume_counts: true, ended: true, ..staged(&status) };
        let stands = |p: &Plays| (p.resume_at, p.resume_counts, p.ended, p.buffering, p.last_change_automix);
        for automix_blend in [false, true] {
            let mut p = waiting();
            p.start(&mut queue(), automix_blend, &status);
            assert_eq!((p.generation(), stands(&p)), (3, (None, false, false, true, automix_blend)));
        }
        // Gapless: it plays already, and nothing blended.
        let mut p = Plays { buffering: true, last_change_automix: true, ..waiting() };
        p.went_on_to(2);
        assert_eq!((p.generation(), stands(&p)), (2, (None, false, false, false, false)));
    }

    #[test]
    fn a_song_version_for_another_staging_is_dropped() {
        let status = AudioStatus::default();
        let mut p = staged(&status);
        p.found_song(1, "b", track("stale"));
        p.found_song(2, "c", track("other"));
        assert!(p.staged().unwrap().song.is_none());
        p.found_song(2, "b", track("song"));
        assert_eq!(p.staged().unwrap().song.as_ref().unwrap().id, "song");
    }
}
