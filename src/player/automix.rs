//! When AutoMix analyzes the current song and the next one, and how songs blend.

use std::collections::HashSet;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use crate::audio::automix_models::{self, AutomixPerf, ModelPaths};
use crate::audio::{AudioHandle, AudioStatus, CrossfadeStyle, automix_ai, automix_plan};
use crate::stream::Shared;

use super::queue::Queue;

/// The current song's stream and the prefetched next one's, each with its song's id.
type Streams = [Option<(String, Arc<Shared>)>; 2];

/// What's playing as the trigger looks at it.
pub struct Now<'a> {
    pub on: bool,
    pub perf: AutomixPerf,
    pub generation: u64,
    pub queue: &'a Queue,
    pub hidden: &'a HashSet<String>,
    /// What the audio plays, when that's another version of the current song.
    pub playing_id: Option<&'a str>,
}

#[derive(Default)]
pub struct AutomixTrigger {
    /// `(generation, cur_id, analyzed_next_id, used_neural)` last analyzed.
    analyzed: Option<(u64, String, Option<String>, bool)>,
    busy: Arc<AtomicBool>,
}

/// One analysis pass, ready to run.
struct Job {
    cur_id: String,
    cur_dur: f32,
    cur_shared: Arc<Shared>,
    /// The next song's id, listed length (s) and stream.
    next_ready: Option<(String, f32, Arc<Shared>)>,
    /// The next song, when only its saved analysis is at hand.
    next_cached_id: Option<String>,
    models: Option<ModelPaths>,
    skip_mix: bool,
}

impl AutomixTrigger {
    /// An analysis is under way.
    pub fn busy(&self) -> bool {
        self.busy.load(Ordering::Relaxed)
    }

    /// AutoMix, the plain crossfade (`crossfade_secs`, 0 when off) or neither: AutoMix
    /// wins. The caller drops a staged gapless track first.
    pub fn set_crossfade(&mut self, audio: &AudioHandle, automix: bool, perf: AutomixPerf, crossfade_secs: u32, style: CrossfadeStyle) {
        self.analyzed = None;
        if automix {
            automix_models::start_download();
            audio.set_automix_perf(perf);
            audio.set_automix(true);
            audio.set_crossfade(0);
            audio.set_crossfade_style(CrossfadeStyle::AutoMix);
        } else {
            audio.set_automix(false);
            audio.set_crossfade(crossfade_secs);
            audio.set_crossfade_style(style);
        }
    }

    /// Runs on-demand background AI analysis (`Beat This!` + `UMX-HQ Vocals` + Camelot key)
    /// for `(current, upcoming)` when AutoMix is enabled. Opens ONNX sessions only for the
    /// active analysis pass and drops them immediately afterward so idle RAM stays near baseline.
    pub fn tick(&mut self, now: &Now, status: &Arc<AudioStatus>, streams: impl FnOnce() -> Streams) {
        let cached_intro = |id: &str, neural: bool| automix_ai::load_cached(id, neural).is_some_and(|a| a.intro.is_some());
        let Some(job) = self.due(now, streams, || status.duration(), automix_models::paths, cached_intro) else { return };
        self.run(job, now, status.clone());
    }

    /// The pass to run now, if any; it's then taken as under way. The closures are only
    /// called once the checks before them pass, since this runs every frame.
    fn due(
        &mut self,
        now: &Now,
        streams: impl FnOnce() -> Streams,
        heard_duration: impl FnOnce() -> Option<Duration>,
        models: impl FnOnce() -> Option<ModelPaths>,
        cached_intro: impl FnOnce(&str, bool) -> bool,
    ) -> Option<Job> {
        if !now.on || self.busy.load(Ordering::Acquire) {
            return None;
        }
        let cur_track = now.queue.current()?;
        // On Repeat one the song blends into itself, so it's its own next song.
        let repeat_one = now.queue.repeats_one(now.hidden);
        let next_track = if repeat_one { Some(cur_track) } else { now.queue.upcoming() };
        let [cur_slot, next_slot] = streams();
        let (_, cur_shared) = cur_slot.filter(|(id, s)| (*id == cur_track.id || now.playing_id == Some(id.as_str())) && s.is_complete() && !s.feed)?;
        let next_slot = if repeat_one { Some((cur_track.id.clone(), cur_shared.clone())) } else { next_slot };
        // Prefetched streams start in `head_only` mode (~10s buffered until a reader opens
        // them). Opening a non-seekable decoder for the incoming intro wakes the stream
        // download automatically, so we do NOT wait for `is_complete()` on `next_slot`!
        let next_ready = next_track.and_then(|nt| {
            next_slot
                .filter(|(id, s)| *id == nt.id && s.error().is_none() && !s.feed && (s.is_complete() || s.head_in_memory() >= Duration::from_secs(2)))
                .map(|(_, s)| (nt.id.clone(), nt.duration.map_or(0.0, |d| d as f32), s))
        });
        let cur_dur = if cur_shared.duration_ms > 0 {
            cur_shared.duration_ms as f32 / 1000.0
        } else {
            heard_duration().map(|d| d.as_secs_f32()).or_else(|| cur_track.duration.map(|d| d as f32)).unwrap_or(0.0)
        };
        // Wait until duration is known before analyzing so we never cache a poisoned 0s plan.
        if cur_dur < 1.0 {
            return None;
        }
        let models = models();
        let want_neural = models.is_some();
        let next_cached_id = if next_ready.is_none() {
            next_track.filter(|nt| cached_intro(&nt.id, want_neural)).map(|nt| nt.id.clone())
        } else {
            None
        };
        let next_key_id = next_ready.as_ref().map(|(id, _, _)| id.clone()).or(next_cached_id.clone());
        let key = (now.generation, cur_track.id.clone(), next_key_id, want_neural);
        if self.analyzed.as_ref() == Some(&key) {
            return None;
        }
        self.analyzed = Some(key);
        self.busy.store(true, Ordering::Release);

        let skip_mix = [Some(cur_track), next_track]
            .into_iter()
            .flatten()
            .any(|t| automix_plan::should_skip_automix(&t.title, t.album.as_ref().map(|a| a.name.as_str())));
        Some(Job { cur_id: cur_track.id.clone(), cur_dur, cur_shared, next_ready, next_cached_id, models, skip_mix })
    }

    fn run(&self, job: Job, now: &Now, status: Arc<AudioStatus>) {
        let Job { cur_id, cur_dur, cur_shared, next_ready, next_cached_id, models, skip_mix } = job;
        let (generation, perf) = (now.generation, now.perf);
        let want_neural = models.is_some();
        let busy = self.busy.clone();

        std::thread::Builder::new()
            .name("automix-ai".into())
            .spawn(move || {
                struct BusyReset(Arc<AtomicBool>);
                impl Drop for BusyReset {
                    fn drop(&mut self) {
                        self.0.store(false, Ordering::Release);
                    }
                }
                let _guard = BusyReset(busy);

                // Check disk cache first so already-analyzed tracks skip loading ONNX entirely.
                let need_out_neural = automix_ai::load_cached(&cur_id, want_neural)
                    .and_then(|a| a.outro)
                    .is_none();
                let need_in_neural = next_ready.as_ref().is_some_and(|(nid, _, _)| {
                    automix_ai::load_cached(nid, want_neural)
                        .and_then(|a| a.intro)
                        .is_none()
                });

                let mut sessions = if need_out_neural || need_in_neural {
                    models.as_ref().and_then(|p| automix_ai::NeuralSessions::open(p, perf))
                } else {
                    None
                };

                let out_a = automix_ai::analyze_section(
                    &cur_id,
                    cur_dur,
                    cur_shared,
                    true,
                    sessions.as_mut(),
                );
                let inc_a = next_ready
                    .and_then(|(nid, ndur, nshared)| {
                        let eff_dur = if nshared.duration_ms > 0 { nshared.duration_ms as f32 / 1000.0 } else { ndur };
                        automix_ai::analyze_section(&nid, eff_dur, nshared, false, sessions.as_mut())
                    })
                    .or_else(|| next_cached_id.and_then(|nid| automix_ai::load_cached(&nid, want_neural)));

                // Immediately drop ONNX sessions so native inference RAM returns to baseline.
                drop(sessions);

                if let Some(outgoing) = out_a
                    && status.wanted_gen.load(Ordering::Relaxed) == generation
                {
                    let mut plan = automix_plan::plan_transition(&outgoing, inc_a.as_ref());
                    if skip_mix {
                        plan.fade_secs = 0.0;
                        plan.transition_beats = 0;
                        plan.transition_start = outgoing.duration_secs;
                        plan.style = automix_plan::PlanStyle::EqualPower;
                        plan.initial_tempo_ratio = 1.0;
                        plan.tempo_hold_secs = 0.0;
                        plan.tempo_ramp_secs = 0.0;
                    }
                    log::info!(
                        "automix: planned {:?} {:.1}s ({} beats) at {:.1}s -> cue {:.1}s tempo={:.3}x [out {}bpm/{} in {}bpm/{}] neural={}",
                        plan.style,
                        plan.fade_secs,
                        plan.transition_beats,
                        plan.transition_start,
                        plan.incoming_cue_secs,
                        plan.initial_tempo_ratio,
                        outgoing.bpm.round(),
                        if outgoing.camelot.is_empty() { "-" } else { &outgoing.camelot },
                        inc_a.as_ref().map_or(0.0, |i| i.bpm.round()),
                        inc_a.as_ref().and_then(|i| (!i.camelot.is_empty()).then_some(i.camelot.as_str())).unwrap_or("-"),
                        plan.neural,
                    );
                    status.set_mix_snapshot(Some(automix_plan::MixSnapshot {
                        generation,
                        outgoing,
                        incoming: inc_a,
                        plan,
                    }));
                }
            })
            .ok();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Track;
    use crate::player::Repeat;

    fn queue(repeat: Repeat) -> Queue {
        let track = |id: &str| Track { id: id.into(), title: id.into(), ..Default::default() };
        let mut q = Queue::new(repeat);
        q.replace(vec![track("a"), track("b")], 0, None);
        q
    }

    /// A whole song in memory, 200 s long.
    fn whole() -> Arc<Shared> {
        Shared::from_bytes(vec![0; 64], 200_000, None)
    }

    fn slot(id: &str, s: Arc<Shared>) -> Option<(String, Arc<Shared>)> {
        Some((id.into(), s))
    }

    fn models() -> Option<ModelPaths> {
        Some(ModelPaths { runtime_lib: "r".into(), beat_model: "b".into(), vocal_model: "v".into() })
    }

    /// `due` with AutoMix on, no models and nothing saved; a pass it starts ends at once.
    fn due(t: &mut AutomixTrigger, q: &Queue, generation: u64, streams: Streams) -> Option<Job> {
        let now = Now { on: true, perf: AutomixPerf::default(), generation, queue: q, hidden: &HashSet::new(), playing_id: None };
        let job = t.due(&now, || streams, || None, || None, |_, _| false);
        t.busy.store(false, Ordering::Release);
        job
    }

    #[test]
    fn off_busy_or_an_empty_queue_never_looks_at_the_streams() {
        let (q, empty, hidden) = (queue(Repeat::Off), Queue::new(Repeat::Off), HashSet::new());
        for (on, busy, queue) in [(false, false, &q), (true, true, &q), (true, false, &empty)] {
            let mut t = AutomixTrigger::default();
            t.busy.store(busy, Ordering::Release);
            let now = Now { on, perf: AutomixPerf::default(), generation: 1, queue, hidden: &hidden, playing_id: None };
            assert!(t.due(&now, || panic!("looked"), || None, || None, |_, _| false).is_none());
        }
    }

    #[test]
    fn waits_for_the_whole_current_song() {
        let q = queue(Repeat::Off);
        let mut t = AutomixTrigger::default();
        assert!(due(&mut t, &q, 1, [None, None]).is_none());
        assert!(due(&mut t, &q, 1, [slot("a", Shared::new(1_000_000, 200_000, None, false, false)), None]).is_none());
        assert!(due(&mut t, &q, 1, [slot("other", whole()), None]).is_none());
        // Its length isn't known by anyone yet.
        assert!(due(&mut t, &q, 1, [slot("a", Shared::from_bytes(vec![0; 64], 0, None)), None]).is_none());
        assert!(due(&mut t, &q, 1, [slot("a", whole()), None]).is_some());
    }

    #[test]
    fn a_podcast_feed_is_never_analyzed() {
        // No bytes: whole from the start, so only being a feed holds it back.
        let feed = Shared::feed(0, 200_000, false);
        assert!(feed.is_complete());
        assert!(due(&mut AutomixTrigger::default(), &queue(Repeat::Off), 1, [slot("a", feed), None]).is_none());
    }

    #[test]
    fn another_version_playing_counts_as_the_current_song() {
        let (q, hidden) = (queue(Repeat::Off), HashSet::new());
        let now = Now { on: true, perf: AutomixPerf::default(), generation: 1, queue: &q, hidden: &hidden, playing_id: Some("song") };
        let job = AutomixTrigger::default().due(&now, || [slot("song", whole()), None], || None, || None, |_, _| false).unwrap();
        assert_eq!(job.cur_id, "a");
    }

    #[test]
    fn runs_once_a_song_and_again_when_something_changed() {
        let q = queue(Repeat::Off);
        let mut t = AutomixTrigger::default();
        let alone = || [slot("a", whole()), None];
        let both = || [slot("a", whole()), slot("b", whole())];
        assert!(due(&mut t, &q, 1, alone()).unwrap().next_ready.is_none());
        assert!(due(&mut t, &q, 1, alone()).is_none());
        // The next song arrived, then the same pair again, then a new play of it.
        assert_eq!(due(&mut t, &q, 1, both()).unwrap().next_ready.unwrap().0, "b");
        assert!(due(&mut t, &q, 1, both()).is_none());
        assert!(due(&mut t, &q, 2, both()).is_some());
        // The models finished downloading.
        let hidden = HashSet::new();
        let now = Now { on: true, perf: AutomixPerf::default(), generation: 2, queue: &q, hidden: &hidden, playing_id: None };
        assert!(t.due(&now, both, || None, models, |_, _| false).is_some());
        assert!(t.busy());
    }

    #[test]
    fn a_next_song_not_ready_is_left_out() {
        let q = queue(Repeat::Off);
        // Nothing of it in memory yet, or a stream prefetched for another song.
        for next in [slot("b", Shared::new(1_000_000, 200_000, None, false, true)), slot("c", whole())] {
            assert!(due(&mut AutomixTrigger::default(), &q, 1, [slot("a", whole()), next]).unwrap().next_ready.is_none());
        }
        // Its saved analysis stands in.
        let hidden = HashSet::new();
        let now = Now { on: true, perf: AutomixPerf::default(), generation: 1, queue: &q, hidden: &hidden, playing_id: None };
        let job = AutomixTrigger::default().due(&now, || [slot("a", whole()), None], || None, || None, |id, _| id == "b").unwrap();
        assert_eq!(job.next_cached_id.as_deref(), Some("b"));
    }

    #[test]
    fn repeat_one_blends_the_song_into_itself() {
        let job = due(&mut AutomixTrigger::default(), &queue(Repeat::One), 1, [slot("a", whole()), slot("b", whole())]).unwrap();
        assert_eq!(job.next_ready.unwrap().0, "a");
    }
}
