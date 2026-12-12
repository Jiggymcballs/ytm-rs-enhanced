//! AI-driven AutoMix transition planner: turns neural beat/downbeat grids, vocal masks,
//! Camelot keys, and energy curves from `automix_ai` into a unique transition plan per
//! track pair (variable beat-aligned duration, cue-out/cue-in points, bass swap, and style).

use super::automix_ai::{CURVE_FPS, SectionAnalysis, TrackAnalysis};

/// Rendering strategy chosen by the AI planner for a specific track pair.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlanStyle {
    /// Beat-aligned equal-power blend with midpoint bass swap (matched/near tempi).
    DjBlend,
    /// Complementary LP/HP filter sweep (unmatched tempi or lower grid confidence).
    DjFilter,
    /// Filter melt with beat-synced tape echo-out tail (expressive vocal/melodic exit).
    EchoOut,
    /// Short clean equal-power handoff (key clash or heavy vocal clash).
    EqualPower,
}

impl PlanStyle {
    pub fn label(self) -> &'static str {
        match self {
            Self::DjBlend => crate::tr!("player-automix-style-blend"),
            Self::DjFilter => crate::tr!("player-automix-style-filter"),
            Self::EchoOut => crate::tr!("player-automix-style-echo"),
            Self::EqualPower => crate::tr!("player-automix-style-clean"),
        }
    }
}

/// Concrete transition plan for `(outgoing, incoming)` computed from neural + DSP analysis.
#[derive(Clone, Debug)]
pub struct TransitionPlan {
    /// Outgoing track timeline position where the blend opens (seconds).
    pub transition_start: f32,
    /// Total duration of the crossfade/blend (seconds). `0.0` means no blend.
    pub fade_secs: f32,
    /// Where to cue the incoming track when the blend begins (seconds, skips dead intro).
    pub incoming_cue_secs: f32,
    /// Count of beats spanned by the overlap (`0` when not beat-aligned).
    pub transition_beats: u32,
    /// Chosen DJ transition style.
    pub style: PlanStyle,
    /// Normalized midpoint `[0.35..0.72]` where the bass handoff occurs.
    pub bass_swap_frac: f32,
    /// Beat-synced echo delay (seconds) for `EchoOut` / filter tail, or `0.0` for none.
    pub echo_delay_secs: f32,
    /// Starting tempo multiplier for the incoming track to beatmatch the outgoing track's BPM
    /// (`1.0` = no tempo change). Smoothly glides back to `1.0` over `tempo_ramp_secs`.
    pub initial_tempo_ratio: f32,
    /// How long (seconds) the incoming track holds `initial_tempo_ratio` during the blend.
    pub tempo_hold_secs: f32,
    /// How long (seconds) the incoming track smoothly glides from `initial_tempo_ratio` back to `1.0`.
    pub tempo_ramp_secs: f32,
    /// True when produced with neural beat/vocal model evidence.
    pub neural: bool,
}

/// Snapshot exposed to the UI's AutoMix transition preview card & seekbar.
#[derive(Clone, Debug)]
pub struct MixSnapshot {
    pub generation: u64,
    pub outgoing: TrackAnalysis,
    pub incoming: Option<TrackAnalysis>,
    pub plan: TransitionPlan,
}

/// Returns true for spoken-word content (podcasts, audiobooks, skits) or live concert
/// recordings where DJ-blending applause or dialogue sounds unnatural.
pub fn should_skip_automix(title: &str, album: Option<&str>) -> bool {
    let check_live = |raw: &str| {
        let lower = raw.to_ascii_lowercase();
        let bytes = lower.as_bytes();
        // Match explicit live markers like "(Live)", "[Live at ...]", "- Live", "Live at ...",
        // "Live from ...", "MTV Unplugged", without catching titles like "Live Forever" or "Alive".
        lower.contains("(live")
            || lower.contains("[live")
            || lower.contains("- live")
            || lower.contains("– live")
            || lower.contains("live at ")
            || lower.contains("live from ")
            || lower.contains("live in ")
            || lower.contains("mtv unplugged")
            || (lower.ends_with(" live") && bytes.len() > 5 && matches!(bytes[bytes.len() - 6], b'-' | b'/' | b'|'))
    };
    let check_spoken = |raw: &str| {
        let lower = raw.to_ascii_lowercase();
        lower.contains("podcast")
            || lower.contains("audiobook")
            || lower.contains("(skit)")
            || lower.contains("[skit]")
            || lower.contains("(interlude)")
            || lower.contains("spoken word")
    };
    check_live(title)
        || check_spoken(title)
        || album.is_some_and(|a| check_live(a) || check_spoken(a))
}

/// Checks DJ Camelot wheel harmonic compatibility:
/// same key (`5A -> 5A`), ±1 around the wheel (`5A -> 4A / 6A`), or relative major/minor (`5A -> 5B`).
pub fn camelot_compatible(a: &str, b: &str) -> Option<bool> {
    let parse = |s: &str| -> Option<(i32, char)> {
        let s = s.trim();
        let mode = s.chars().last()?;
        if mode != 'A' && mode != 'B' {
            return None;
        }
        let num: i32 = s[..s.len() - 1].parse().ok()?;
        (1..=12).contains(&num).then_some((num, mode))
    };
    let (na, ma) = parse(a)?;
    let (nb, mb) = parse(b)?;
    let diff = (na - nb).rem_euclid(12);
    let wheel_dist = diff.min(12 - diff);
    if ma == mb {
        Some(wheel_dist <= 1)
    } else {
        Some(wheel_dist == 0)
    }
}

/// Folds `incoming_bpm` into the same octave as `outgoing_bpm` and returns `incoming / outgoing`.
pub fn octave_tempo_ratio(outgoing_bpm: f32, incoming_bpm: f32) -> f32 {
    if outgoing_bpm <= 1.0 || incoming_bpm <= 1.0 {
        return 1.0;
    }
    let mut ratio = incoming_bpm / outgoing_bpm;
    while ratio > 1.5 {
        ratio *= 0.5;
    }
    while ratio < 0.67 {
        ratio *= 2.0;
    }
    ratio
}

fn avg_curve(curve: &[f32], win_start: f32, from_s: f32, to_s: f32) -> Option<f32> {
    if curve.is_empty() || to_s <= from_s {
        return None;
    }
    let i0 = ((from_s - win_start) * CURVE_FPS).floor().max(0.0) as usize;
    let i1 = ((to_s - win_start) * CURVE_FPS).ceil().max(0.0) as usize;
    let i0 = i0.min(curve.len());
    let i1 = i1.min(curve.len());
    if i1 <= i0 {
        return None;
    }
    let sum: f32 = curve[i0..i1].iter().sum();
    Some(sum / (i1 - i0) as f32)
}

fn last_vocal_end(sec: &SectionAnalysis) -> Option<f32> {
    if sec.vocal_curve.is_empty() {
        return None;
    }
    for (i, &v) in sec.vocal_curve.iter().enumerate().rev() {
        if v >= 0.36 {
            return Some(sec.window_start + (i + 1) as f32 / CURVE_FPS);
        }
    }
    None
}

fn first_vocal_start(sec: &SectionAnalysis) -> Option<f32> {
    if sec.vocal_curve.is_empty() {
        return None;
    }
    for (i, &v) in sec.vocal_curve.iter().enumerate() {
        if v >= 0.36 {
            return Some(sec.window_start + i as f32 / CURVE_FPS);
        }
    }
    None
}

fn nearest_grid_point(grid: &[f32], target: f32, max_delta: f32, min_t: f32, max_t: f32) -> Option<f32> {
    grid.iter()
        .copied()
        .filter(|&t| t.is_finite() && t >= min_t && t <= max_t && (t - target).abs() <= max_delta)
        .min_by(|a, b| (a - target).abs().total_cmp(&(b - target).abs()))
}

/// Computes an AI transition plan for `(outgoing, incoming)` using the analyzed beat/downbeat
/// grids, neural vocal curves, Camelot keys, and energy contours.
pub fn plan_transition(outgoing: &TrackAnalysis, incoming: Option<&TrackAnalysis>) -> TransitionPlan {
    let dur = outgoing.duration_secs;
    if dur < 20.0 {
        return TransitionPlan {
            transition_start: dur,
            fade_secs: 0.0,
            incoming_cue_secs: 0.0,
            transition_beats: 0,
            style: PlanStyle::EqualPower,
            bass_swap_frac: 0.5,
            echo_delay_secs: 0.0,
            initial_tempo_ratio: 1.0,
            tempo_hold_secs: 0.0,
            tempo_ramp_secs: 0.0,
            neural: outgoing.neural,
        };
    }

    let out_sec = outgoing.outro.as_ref();
    let in_sec = incoming.and_then(|t| t.intro.as_ref());

    let out_bpm = out_sec.map(|s| s.bpm).filter(|&b| b > 40.0).unwrap_or(outgoing.bpm);
    let out_conf = out_sec.map(|s| s.beat_confidence).unwrap_or(outgoing.beat_confidence);
    let in_bpm = in_sec
        .map(|s| s.bpm)
        .filter(|&b| b > 40.0)
        .or_else(|| incoming.map(|t| t.bpm).filter(|&b| b > 40.0))
        .unwrap_or(0.0);
    let in_conf = in_sec
        .map(|s| s.beat_confidence)
        .or_else(|| incoming.map(|t| t.beat_confidence))
        .unwrap_or(0.0);

    let beat_secs = if out_bpm > 40.0 { 60.0 / out_bpm } else { 0.5 };
    let ratio = octave_tempo_ratio(out_bpm, in_bpm);
    let tempo_diff = (ratio - 1.0).abs();
    // Since the engine actively beatmatches up to ~16%, pairs within ±15% BPM can DJ-blend cleanly.
    let beat_matchable = out_bpm > 40.0 && in_bpm > 40.0 && out_conf >= 0.45 && in_conf >= 0.45 && tempo_diff <= 0.15;

    let harmonic = incoming
        .and_then(|inc| camelot_compatible(&outgoing.camelot, &inc.camelot))
        .unwrap_or(true);
    let explicit_key_clash = incoming
        .and_then(|inc| camelot_compatible(&outgoing.camelot, &inc.camelot))
        .is_some_and(|ok| !ok)
        && outgoing.key_confidence >= 0.35
        && incoming.is_some_and(|inc| inc.key_confidence >= 0.35);

    // 1. Incoming cue point: skip dead/quiet intro silence and snap onto the first clean
    // downbeat before vocals start (never jumping past the first 10 seconds or into singing).
    let raw_cue = incoming.map_or(0.0, |inc| inc.audible_start.clamp(0.0, 10.0));
    let in_vocal_first = in_sec.and_then(first_vocal_start).unwrap_or(12.0);
    let incoming_cue_secs = if let Some(sec) = in_sec {
        let max_cue = (in_vocal_first - 0.5).clamp(raw_cue, 10.0);
        let grid = if !sec.downbeats.is_empty() { &sec.downbeats } else { &sec.beats };
        nearest_grid_point(grid, raw_cue, (beat_secs * 2.0).max(1.2), raw_cue.max(0.0), max_cue)
            .unwrap_or(raw_cue)
    } else {
        raw_cue
    };

    // 2. Outgoing content end: never waste the mix on 10 seconds of dead silence at the tail.
    let content_end = outgoing.content_end.clamp((dur - 22.0).max(dur * 0.5), dur);
    let out_vocal_end = out_sec.and_then(last_vocal_end);

    // 3. Choose ideal musical beat count (4, 8, 12, or 16 beats) from tempo, harmony & vocals.
    let desired_beats: u32 = if dur < 60.0 {
        4
    } else if beat_matchable && harmonic {
        if out_bpm >= 118.0 { 16 } else { 12 }
    } else if beat_matchable || (!explicit_key_clash && out_bpm >= 100.0) {
        8
    } else {
        4
    };

    // Convert beats to seconds within natural musical rails (3.2s..13.0s).
    let mut fade_secs = if out_bpm > 40.0 {
        (desired_beats as f32 * beat_secs).clamp(3.2, 13.0)
    } else if dur >= 150.0 {
        7.5
    } else if dur >= 75.0 {
        5.5
    } else {
        3.5
    };

    // Don't stretch a fade longer than 25% of either track.
    fade_secs = fade_secs.min(dur * 0.22);
    if let Some(inc) = incoming && inc.duration_secs > 10.0 {
        fade_secs = fade_secs.min((inc.duration_secs - incoming_cue_secs) * 0.25).max(3.0);
    }

    // 4. Target outgoing transition start: aim to finish right around `content_end`, preferring
    // to begin after outgoing vocals have wrapped up if there is enough instrumental outro.
    let mut target_start = (content_end - fade_secs).max(dur - 28.0).max(dur * 0.5);
    if let Some(v_end) = out_vocal_end {
        let post_vocal_room = content_end - v_end;
        if post_vocal_room >= 3.6 && v_end > target_start {
            // Start cleanly right as vocals end and shorten fade to fit the instrumental tail!
            target_start = v_end.min(content_end - 3.2);
            fade_secs = (content_end - target_start).clamp(3.2, 13.0);
        }
    }

    // Snap `transition_start` onto the outgoing neural downbeat (or beat) grid.
    let transition_start = if let Some(sec) = out_sec {
        let min_s = (dur - 28.0).max(dur * 0.5);
        let max_s = (content_end - 3.0).max(min_s);
        let snapped = nearest_grid_point(&sec.downbeats, target_start, beat_secs * 2.2, min_s, max_s)
            .or_else(|| nearest_grid_point(&sec.beats, target_start, beat_secs * 1.1, min_s, max_s));
        if let Some(s) = snapped {
            // Re-quantize fade_secs to a clean integer number of beats fitting before content_end.
            if out_bpm > 40.0 {
                let avail = (content_end - s).max(3.0);
                let mut beats = (avail / beat_secs).round().clamp(4.0, 16.0) as u32;
                // Prefer 4-beat bar multiples when 6+ beats are available.
                if beats >= 6 {
                    beats = ((beats + 2) / 4) * 4;
                }
                fade_secs = (beats as f32 * beat_secs).min(dur - s - 0.15).clamp(3.0, 13.5);
            }
            s
        } else {
            target_start
        }
    } else {
        target_start
    };

    let fade_secs = fade_secs.min((dur - transition_start - 0.1).max(0.0));
    let transition_beats = if out_bpm > 40.0 && out_conf >= 0.4 {
        (fade_secs / beat_secs).round().max(1.0) as u32
    } else {
        0
    };

    // 5. Measure neural vocal overlap inside the planned window.
    let out_v = out_sec
        .and_then(|s| avg_curve(&s.vocal_curve, s.window_start, transition_start, transition_start + fade_secs))
        .unwrap_or(0.0);
    let in_v = in_sec
        .and_then(|s| avg_curve(&s.vocal_curve, s.window_start, incoming_cue_secs, incoming_cue_secs + fade_secs))
        .unwrap_or(0.0);
    let vocal_overlap = (out_v * in_v * 2.5).clamp(0.0, 1.0);

    // If heavy simultaneous singing is predicted, trim the overlap so vocals don't fight.
    let fade_secs = if vocal_overlap >= 0.42 && fade_secs > 5.0 {
        let trimmed = (fade_secs * 0.65).max(3.5);
        trimmed.min((dur - transition_start - 0.1).max(0.0))
    } else {
        fade_secs
    };
    let transition_start = (content_end - fade_secs).max(transition_start).min((dur - fade_secs - 0.1).max(0.0));

    // 6. Pick transition style + DSP parameters from tempo, vocal mask, bass energy, and key.
    let out_low = out_sec
        .and_then(|s| avg_curve(&s.low_energy_curve, s.window_start, transition_start, transition_start + fade_secs))
        .unwrap_or(0.5);
    let in_low = in_sec
        .and_then(|s| avg_curve(&s.low_energy_curve, s.window_start, incoming_cue_secs, incoming_cue_secs + fade_secs))
        .unwrap_or(0.5);

    let style = if explicit_key_clash && (!beat_matchable || vocal_overlap >= 0.35) {
        PlanStyle::EqualPower
    } else if beat_matchable && vocal_overlap < 0.48 {
        PlanStyle::DjBlend
    } else if out_v >= 0.30 && out_bpm > 40.0 && (dur - (transition_start + fade_secs)) >= 1.2 {
        PlanStyle::EchoOut
    } else {
        PlanStyle::DjFilter
    };

    // Shift the bass swap slightly earlier if incoming has stronger low-end energy, or later if outgoing leads.
    let bass_swap_frac = if in_low > out_low + 0.15 {
        0.44
    } else if out_low > in_low + 0.15 {
        0.58
    } else {
        0.50
    };

    // Dotted-eighth / 3/4-beat delay synced to outgoing BPM when echo-out is active.
    let echo_delay_secs = match style {
        PlanStyle::EchoOut => (beat_secs * 0.75).clamp(0.22, 0.55),
        PlanStyle::DjFilter if out_v >= 0.22 => (beat_secs * 0.75).clamp(0.24, 0.50),
        _ => 0.0,
    };

    // Compute beatmatch starting tempo ratio for the incoming track so it enters at the
    // outgoing track's BPM (octave-folded, clamped to transparent WSOLA bounds [0.84..1.18])
    // and smoothly glides back to its native 1.0x BPM.
    let (initial_tempo_ratio, tempo_hold_secs, tempo_ramp_secs) = if fade_secs > 0.5 && out_bpm > 40.0 && in_bpm > 40.0 {
        // Incoming speed multiplier needed to make `in_bpm` match `out_bpm`.
        let match_ratio = octave_tempo_ratio(in_bpm, out_bpm).clamp(0.84, 1.18);
        let delta = (match_ratio - 1.0).abs();
        if delta >= 0.008 {
            let hold = (fade_secs * 0.55).clamp(1.5, 6.0);
            let ramp = (fade_secs * 0.45 + delta * 42.0).clamp(4.0, 14.0);
            (match_ratio, hold, ramp)
        } else {
            (1.0, 0.0, 0.0)
        }
    } else {
        (1.0, 0.0, 0.0)
    };

    let neural = outgoing.neural || incoming.is_some_and(|i| i.neural);
    TransitionPlan {
        transition_start,
        fade_secs,
        incoming_cue_secs,
        transition_beats,
        style,
        bass_swap_frac,
        echo_delay_secs,
        initial_tempo_ratio,
        tempo_hold_secs,
        tempo_ramp_secs,
        neural,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mock_track(id: &str, dur: f32, bpm: f32, camelot: &str, vocal_out: f32, vocal_in: f32) -> TrackAnalysis {
        let beat = 60.0 / bpm;
        let out_start = (dur - 28.0).max(0.0);
        let mut out_beats = Vec::new();
        let mut out_downbeats = Vec::new();
        let mut t = out_start;
        let mut idx = 0;
        while t < dur {
            out_beats.push(t);
            if idx % 4 == 0 {
                out_downbeats.push(t);
            }
            t += beat;
            idx += 1;
        }
        let mut in_beats = Vec::new();
        let mut in_downbeats = Vec::new();
        let mut t = 0.4;
        let mut idx = 0;
        while t < 28.0 {
            in_beats.push(t);
            if idx % 4 == 0 {
                in_downbeats.push(t);
            }
            t += beat;
            idx += 1;
        }
        TrackAnalysis {
            version: 1,
            track_id: id.into(),
            duration_secs: dur,
            neural: true,
            bpm,
            beat_confidence: 0.85,
            camelot: camelot.into(),
            key_confidence: 0.75,
            audible_start: 0.4,
            content_end: dur - 1.0,
            intro: Some(SectionAnalysis {
                window_start: 0.0,
                window_dur: 28.0,
                beats: in_beats,
                downbeats: in_downbeats,
                bpm,
                beat_confidence: 0.85,
                vocal_curve: vec![vocal_in; 112],
                energy_curve: vec![0.7; 112],
                low_energy_curve: vec![0.6; 112],
                waveform: vec![[0.5; 3]; 72],
            }),
            outro: Some(SectionAnalysis {
                window_start: out_start,
                window_dur: 28.0,
                beats: out_beats,
                downbeats: out_downbeats,
                bpm,
                beat_confidence: 0.85,
                vocal_curve: vec![vocal_out; 112],
                energy_curve: vec![0.7; 112],
                low_energy_curve: vec![0.6; 112],
                waveform: vec![[0.5; 3]; 72],
            }),
        }
    }

    #[test]
    fn camelot_wheel_checks_same_adjacent_and_relative_keys() {
        assert_eq!(camelot_compatible("5A", "5A"), Some(true));
        assert_eq!(camelot_compatible("5A", "6A"), Some(true));
        assert_eq!(camelot_compatible("12A", "1A"), Some(true));
        assert_eq!(camelot_compatible("5A", "5B"), Some(true));
        assert_eq!(camelot_compatible("5A", "8A"), Some(false));
        assert_eq!(camelot_compatible("5A", "6B"), Some(false));
    }

    #[test]
    fn planner_varies_duration_and_style_by_tempo_harmony_and_vocals() {
        // Matched 128 BPM house pair, harmonic keys, clean instrumental outro/intro -> long DJ blend.
        let a = mock_track("a", 210.0, 128.0, "5A", 0.05, 0.05);
        let b = mock_track("b", 200.0, 126.0, "6A", 0.05, 0.05);
        let p_match = plan_transition(&a, Some(&b));
        assert_eq!(p_match.style, PlanStyle::DjBlend);
        assert!(p_match.fade_secs > 6.5 && p_match.fade_secs < 9.5, "got {}s", p_match.fade_secs);
        assert!(p_match.transition_beats >= 12);

        // Unmatched tempo + clashing key -> shorter EqualPower handoff (NOT stuck at 10s!).
        let c = mock_track("c", 220.0, 92.0, "5A", 0.65, 0.65);
        let d = mock_track("d", 205.0, 148.0, "10A", 0.65, 0.65);
        let p_clash = plan_transition(&c, Some(&d));
        assert_eq!(p_clash.style, PlanStyle::EqualPower);
        assert!(p_clash.fade_secs < 5.5, "clash fade should stay tight, got {}s", p_clash.fade_secs);
        assert!((p_match.fade_secs - p_clash.fade_secs).abs() > 1.5);
    }

    #[test]
    fn skip_guard_catches_live_and_spoken_without_false_positives() {
        assert!(should_skip_automix("Hotel California (Live on MTV, 1994)", None));
        assert!(should_skip_automix("Bohemian Rhapsody - Live at Wembley", None));
        assert!(should_skip_automix("Opening Monologue (Skit)", None));
        assert!(should_skip_automix("Episode 42", Some("Tech Podcast Weekly")));
        assert!(!should_skip_automix("Live Forever", Some("Definitely Maybe")));
        assert!(!should_skip_automix("Alive", Some("Ten")));
        assert!(!should_skip_automix("24K Magic", Some("24K Magic")));
    }

    #[test]
    fn planner_computes_beatmatch_tempo_ratio_and_clamps_wide_gaps() {
        // Close tempi: 118 -> 126 BPM => incoming starts at 118/126 ≈ 0.9365x and ramps smoothly back to 1.0x.
        let a = mock_track("a", 210.0, 118.0, "5A", 0.05, 0.05);
        let b = mock_track("b", 200.0, 126.0, "6A", 0.05, 0.05);
        let p = plan_transition(&a, Some(&b));
        assert!((p.initial_tempo_ratio - (118.0 / 126.0)).abs() < 0.005, "got {}", p.initial_tempo_ratio);
        assert!(p.tempo_hold_secs >= 1.5 && p.tempo_ramp_secs >= 4.0);

        // Wide gap: 92 -> 127 BPM (raw ratio 0.724) clamps cleanly to 0.84x (transparent WSOLA floor).
        let slow = mock_track("s", 160.0, 92.0, "7A", 0.1, 0.1);
        let fast = mock_track("f", 160.0, 127.0, "10A", 0.1, 0.1);
        let p_wide = plan_transition(&slow, Some(&fast));
        assert!((p_wide.initial_tempo_ratio - 0.84).abs() < 1e-4, "got {}", p_wide.initial_tempo_ratio);
        assert!(p_wide.tempo_ramp_secs >= 7.0);

        // Identical BPM -> 1.0x (no stretching).
        let same = mock_track("same", 200.0, 118.0, "5A", 0.05, 0.05);
        let p_same = plan_transition(&a, Some(&same));
        assert!((p_same.initial_tempo_ratio - 1.0).abs() < 1e-5);
    }
}
