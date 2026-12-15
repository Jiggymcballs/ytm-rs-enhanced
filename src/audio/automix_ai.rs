//! Neural AutoMix audio analyzer powered by `Beat This!` (`beat_this_final0_q8.onnx`)
//! and `Open-Unmix UMX-HQ Vocals` (`vocals_umxhq_int8.onnx`) over dynamically loaded
//! ONNX Runtime, plus Krumhansl-Schmuckler Camelot key detection and 3-band waveforms.
//!
//! Designed for strict memory discipline:
//! - Both ORT sessions disable the CPU memory arena and memory pattern retention.
//! - Sessions are created only during an analysis pass and dropped immediately afterward,
//!   returning RAM to baseline (~130 MB) between transitions.
//! - Completed per-track analyses (~4 KB JSON) are cached on disk so replayed tracks
//!   require zero inference CPU and zero ONNX RAM.

use std::f32::consts::{PI, TAU};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use ort::session::Session;
use ort::session::builder::GraphOptimizationLevel;
use ort::value::TensorRef;
use realfft::RealFftPlanner;
use serde::{Deserialize, Serialize};

use super::automix::{WAVEFORM_BINS, estimate_bpm};
use super::automix_models::{self, AutomixPerf, ModelPaths};

/// Beat This! mel-spectrogram contract (must match torchaudio training front-end).
const BEAT_SR: f64 = 22_050.0;
const BEAT_FFT: usize = 1024;
const BEAT_HOP: usize = 441; // 50.0 fps exactly
const BEAT_MELS: usize = 128;
const BEAT_MIN_HZ: f64 = 30.0;
const BEAT_MAX_HZ: f64 = 11_000.0;
const BEAT_CHUNK_FRAMES: usize = 1500;
const BEAT_BORDER_FRAMES: usize = 6;
const BEAT_PEAK_WINDOW: usize = 7;

/// Open-Unmix UMX-HQ stereo STFT contract.
const VOCAL_SR: f64 = 44_100.0;
const VOCAL_FFT: usize = 4096;
const VOCAL_HOP: usize = 1024;
const VOCAL_BINS: usize = VOCAL_FFT / 2 + 1; // 2049
const VOCAL_FIXED_FRAMES: usize = 960; // ~22.29 s
const VOCAL_LOW_HZ: f64 = 200.0;
const VOCAL_HIGH_HZ: f64 = 4_000.0;

/// Analysis window length (seconds) decoded at intro & outro of each track.
pub const ANALYSIS_WINDOW_SECS: f32 = 29.5;
/// Vocal model max window (seconds) so frames always stay <= VOCAL_FIXED_FRAMES.
const VOCAL_WINDOW_SECS: f32 = 21.8;
/// Compact curve rate (Hz) stored for energy & vocal activity masks.
pub const CURVE_FPS: f32 = 4.0;
const CACHE_SCHEMA_VERSION: u32 = 1;
const MAX_CACHE_FILES: usize = 400;

/// Compact per-section (intro or outro) neural + DSP analysis stored in `TrackAnalysis`.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct SectionAnalysis {
    /// Timeline start of this analyzed window inside the full track (seconds).
    pub window_start: f32,
    /// Duration of decoded audio actually analyzed (seconds).
    pub window_dur: f32,
    /// Beat timestamps on the full track's timeline (seconds).
    pub beats: Vec<f32>,
    /// Downbeat (bar-1) timestamps on the full track's timeline (seconds).
    pub downbeats: Vec<f32>,
    /// Estimated BPM from this section's beat grid (0 if unavailable).
    pub bpm: f32,
    /// Beat grid confidence in `0.0..=0.95`.
    pub beat_confidence: f32,
    /// Neural vocal presence curve at `CURVE_FPS` (values in `0.0..=1.0`), empty if unavailable.
    pub vocal_curve: Vec<f32>,
    /// Full-band RMS energy curve at `CURVE_FPS` (normalized `0.0..=1.0`).
    pub energy_curve: Vec<f32>,
    /// Sub-bass/kick (< 200 Hz) RMS energy curve at `CURVE_FPS` (normalized `0.0..=1.0`).
    pub low_energy_curve: Vec<f32>,
    /// 72-bin 3-band colored waveform `[low, mid, high]` for the visual AutoMix card.
    pub waveform: Vec<[f32; 3]>,
}

/// Complete cached analysis for one track (intro + outro windows).
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct TrackAnalysis {
    pub version: u32,
    pub track_id: String,
    pub duration_secs: f32,
    /// True when produced with the neural ONNX models (`Beat This!` + `UMX-HQ Vocals`).
    pub neural: bool,
    /// Best track-level BPM estimate (`0.0` if unknown).
    pub bpm: f32,
    /// Beat grid confidence (`0.0..=0.95`).
    pub beat_confidence: f32,
    /// Camelot key code (e.g. `"5A"`, `"8B"`), empty if low confidence.
    pub camelot: String,
    /// Key estimation confidence (`0.0..=1.0`).
    pub key_confidence: f32,
    /// First audible musical moment in the intro (seconds).
    pub audible_start: f32,
    /// Last audible musical moment before trailing silence/fadeout (seconds).
    pub content_end: f32,
    pub intro: Option<SectionAnalysis>,
    pub outro: Option<SectionAnalysis>,
}

/// Short-lived ONNX inference sessions created for one analysis pass and dropped right after.
pub struct NeuralSessions {
    beat: Option<Session>,
    vocal: Option<Session>,
}

impl NeuralSessions {
    /// Opens both quantized ONNX models with CPU arena disabled so no native heap is hoarded.
    pub fn open(paths: &ModelPaths, perf: AutomixPerf) -> Option<Self> {
        let env = match automix_models::ort_environment(&paths.runtime_lib) {
            Ok(e) => e,
            Err(e) => {
                log::warn!("automix: ONNX Runtime init failed: {e}");
                return None;
            }
        };
        let threads = perf.threads();
        let beat = open_session(&env, &paths.beat_model, threads);
        let vocal = open_session(&env, &paths.vocal_model, threads);
        if beat.is_none() && vocal.is_none() {
            return None;
        }
        Some(Self { beat, vocal })
    }
}

fn open_session(env: &ort::environment::Environment, model_path: &Path, threads: usize) -> Option<Session> {
    let try_build = |level: GraphOptimizationLevel| -> ort::Result<Session> {
        let mut builder = Session::builder(env)?
            .with_optimization_level(level)?
            .with_intra_threads(threads)?
            .with_inter_threads(1)?
            .with_memory_pattern(false)?;
        builder.commit_from_file(model_path)
    };
    match try_build(GraphOptimizationLevel::All) {
        Ok(s) => Some(s),
        Err(e) => {
            log::warn!("automix: {} failed at All opt ({e}); retrying Level1", model_path.display());
            match try_build(GraphOptimizationLevel::Level1) {
                Ok(s) => Some(s),
                Err(e2) => {
                    log::warn!("automix: {} failed to load: {e2}", model_path.display());
                    None
                }
            }
        }
    }
}

// ------------------------------------------------------------------ disk cache

fn cache_file(track_id: &str) -> Option<PathBuf> {
    let dir = automix_models::cache_dir()?;
    let safe: String = track_id
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '_' })
        .collect();
    if safe.is_empty() {
        return None;
    }
    Some(dir.join(format!("{safe}.json")))
}

pub fn load_cached(track_id: &str, require_neural: bool) -> Option<TrackAnalysis> {
    let path = cache_file(track_id)?;
    let raw = fs::read_to_string(&path).ok()?;
    let parsed: TrackAnalysis = serde_json::from_str(&raw).ok()?;
    if parsed.version != CACHE_SCHEMA_VERSION || parsed.track_id != track_id {
        return None;
    }
    if require_neural && !parsed.neural {
        return None;
    }
    Some(parsed)
}

pub fn save_cached(analysis: &TrackAnalysis) {
    let Some(path) = cache_file(&analysis.track_id) else { return };
    let Some(dir) = path.parent() else { return };
    if fs::create_dir_all(dir).is_err() {
        return;
    }
    if let Ok(json) = serde_json::to_vec(analysis) {
        let _ = fs::write(&path, json);
        prune_cache(dir);
    }
}

fn prune_cache(dir: &Path) {
    let Ok(rd) = fs::read_dir(dir) else { return };
    let mut entries: Vec<(PathBuf, std::time::SystemTime)> = rd
        .filter_map(|e| e.ok())
        .filter_map(|e| {
            let meta = e.metadata().ok()?;
            let mtime = meta.modified().ok()?;
            Some((e.path(), mtime))
        })
        .collect();
    if entries.len() <= MAX_CACHE_FILES {
        return;
    }
    entries.sort_by_key(|(_, t)| *t);
    let remove_n = entries.len().saturating_sub(MAX_CACHE_FILES);
    for (p, _) in entries.into_iter().take(remove_n) {
        let _ = fs::remove_file(p);
    }
}

// ------------------------------------------------------------------ full track analysis

/// Decodes a stereo window `[start_secs, start_secs + max_secs]` from a stream.
/// Seekable outro windows (`start_secs > 0.5`) require a completed buffer; non-seekable
/// intro windows (`start_secs <= 0.5`) can decode directly from a prefetched stream, which
/// automatically wakes the download workers for the first ~28 seconds.
/// Returns `(left, right, sample_rate, actual_duration_secs)`.
fn decode_stereo_window(
    shared: Arc<crate::stream::Shared>,
    start_secs: f32,
    max_secs: f32,
) -> Option<(Vec<f32>, Vec<f32>, u32, f32)> {
    let seekable = start_secs > 0.5;
    if max_secs <= 1.0 || shared.error().is_some() || (seekable && !shared.is_complete()) {
        return None;
    }
    let mut dec = crate::stream::peek_decoder(shared, seekable).ok()?;
    if seekable {
        let _ = rodio::Source::try_seek(&mut dec, std::time::Duration::from_secs_f32(start_secs));
    }
    let rate = rodio::Source::sample_rate(&dec).get().max(8_000);
    let channels = rodio::Source::channels(&dec).get().max(1) as usize;
    let max_frames = (max_secs * rate as f32).round() as usize;

    let mut left = Vec::with_capacity(max_frames.min(rate as usize * 32));
    let mut right = Vec::with_capacity(max_frames.min(rate as usize * 32));
    let mut frame = 0usize;
    let mut ch_idx = 0usize;
    let mut l_cur = 0.0f32;
    let mut r_cur = 0.0f32;

    for sample in dec {
        match ch_idx {
            0 => {
                l_cur = sample;
                if channels == 1 {
                    r_cur = sample;
                }
            }
            1 => r_cur = sample,
            _ => {}
        }
        ch_idx += 1;
        if ch_idx >= channels {
            ch_idx = 0;
            left.push(l_cur);
            right.push(r_cur);
            frame += 1;
            if frame >= max_frames {
                break;
            }
        }
    }
    if left.len() < rate as usize {
        return None;
    }
    let dur = left.len() as f32 / rate as f32;
    Some((left, right, rate, dur))
}

/// Analyzes either the intro (`is_outro = false`) or outro (`is_outro = true`) of a track,
/// merging into any cached `TrackAnalysis` so we never re-run neural inference twice for the
/// same section.
pub fn analyze_section(
    track_id: &str,
    duration_secs: f32,
    shared: Arc<crate::stream::Shared>,
    is_outro: bool,
    sessions: Option<&mut NeuralSessions>,
) -> Option<TrackAnalysis> {
    let want_neural = sessions.is_some();
    let mut analysis = load_cached(track_id, want_neural).unwrap_or_else(|| TrackAnalysis {
        version: CACHE_SCHEMA_VERSION,
        track_id: track_id.to_owned(),
        duration_secs,
        neural: false,
        audible_start: 0.0,
        content_end: duration_secs,
        ..Default::default()
    });
    if duration_secs > 0.0 {
        analysis.duration_secs = duration_secs;
    }

    let already_have = if is_outro { analysis.outro.is_some() } else { analysis.intro.is_some() };
    if already_have && (!want_neural || analysis.neural) {
        return Some(analysis);
    }

    let win_len = ANALYSIS_WINDOW_SECS.min(duration_secs.max(4.0));
    let start_secs = if is_outro { (duration_secs - win_len).max(0.0) } else { 0.0 };
    let (left, right, rate, actual_dur) = decode_stereo_window(shared, start_secs, win_len)?;
    let mono: Vec<f32> = left.iter().zip(right.iter()).map(|(&l, &r)| 0.5 * (l + r)).collect();

    // 1. 3-band visual waveform + 4 Hz energy / low-energy curves + onset BPM fallback.
    let (waveform, energy_curve, low_energy_curve, onset_bpm) = compute_dsp_curves(&mono, rate);

    // 2. Musical key & Camelot wheel (computed once when missing or low confidence).
    if (analysis.camelot.is_empty() || analysis.key_confidence < 0.25)
        && let Some((cam, conf)) = estimate_camelot_key(&mono, rate)
        && conf > analysis.key_confidence
    {
        analysis.camelot = cam;
        analysis.key_confidence = conf;
    }

    // 3. Audible start / content end boundaries from energy curves.
    if !is_outro {
        analysis.audible_start = detect_audible_start(&energy_curve, start_secs);
    } else {
        analysis.content_end = detect_content_end(&energy_curve, start_secs, start_secs + actual_dur);
    }

    // 4. Neural Beat This! (beats, downbeats, BPM, confidence) + UMX-HQ Vocals (vocal mask).
    let mut beats = Vec::new();
    let mut downbeats = Vec::new();
    let mut bpm = onset_bpm.map_or(0.0, |b| b as f32);
    let mut beat_confidence = if onset_bpm.is_some() { 0.32 } else { 0.0 };
    let mut vocal_curve = Vec::new();
    let mut used_neural = false;

    if let Some(sess) = sessions {
        if let Some(beat_sess) = sess.beat.as_mut() {
            let pcm22 = resample_mono_sinc(&mono, rate as f64, BEAT_SR);
            if let Some(grid) = run_beat_this(beat_sess, &pcm22, start_secs as f64) {
                beats = grid.beats;
                downbeats = grid.downbeats;
                bpm = grid.bpm;
                beat_confidence = grid.confidence;
                used_neural = true;
            }
        }
        if let Some(vocal_sess) = sess.vocal.as_mut() {
            // Focus the 21.8s vocal window on the part of the section nearest the mix boundary:
            // for outro, the last 21.8s; for intro, the first 21.8s.
            let max_samples = (VOCAL_WINDOW_SECS * rate as f32).round() as usize;
            let (vl, vr, v_offset_secs) = if is_outro && left.len() > max_samples {
                let skip = left.len() - max_samples;
                (&left[skip..], &right[skip..], skip as f32 / rate as f32)
            } else {
                let take = left.len().min(max_samples);
                (&left[..take], &right[..take], 0.0)
            };
            if let Some(mask) = run_vocal_tracker(vocal_sess, vl, vr, rate as f64, actual_dur, v_offset_secs) {
                vocal_curve = mask;
                used_neural = true;
            }
        }
    }

    let sec = SectionAnalysis {
        window_start: start_secs,
        window_dur: actual_dur,
        beats,
        downbeats,
        bpm,
        beat_confidence,
        vocal_curve,
        energy_curve,
        low_energy_curve,
        waveform,
    };

    if sec.bpm > 0.0 && (analysis.bpm <= 0.0 || sec.beat_confidence >= analysis.beat_confidence) {
        analysis.bpm = sec.bpm;
        analysis.beat_confidence = sec.beat_confidence;
    }
    if used_neural {
        analysis.neural = true;
    }
    if is_outro {
        analysis.outro = Some(sec);
    } else {
        analysis.intro = Some(sec);
    }

    save_cached(&analysis);
    Some(analysis)
}

// ------------------------------------------------------------------ Beat This! neural tracker

struct BeatGrid {
    beats: Vec<f32>,
    downbeats: Vec<f32>,
    bpm: f32,
    confidence: f32,
}

fn hz_to_mel_slaney(hz: f64) -> f64 {
    const F_SP: f64 = 200.0 / 3.0;
    const MIN_LOG_HZ: f64 = 1000.0;
    let min_log_mel = MIN_LOG_HZ / F_SP;
    let logstep = 6.4_f64.ln() / 27.0;
    if hz >= MIN_LOG_HZ {
        min_log_mel + (hz / MIN_LOG_HZ).ln() / logstep
    } else {
        hz / F_SP
    }
}

fn mel_to_hz_slaney(mel: f64) -> f64 {
    const F_SP: f64 = 200.0 / 3.0;
    const MIN_LOG_HZ: f64 = 1000.0;
    let min_log_mel = MIN_LOG_HZ / F_SP;
    let logstep = 6.4_f64.ln() / 27.0;
    if mel >= min_log_mel {
        MIN_LOG_HZ * (logstep * (mel - min_log_mel)).exp()
    } else {
        F_SP * mel
    }
}

struct MelFilter {
    first_bin: usize,
    weights: Vec<f64>,
}

fn build_mel_filterbank() -> Vec<MelFilter> {
    let bins = BEAT_FFT / 2 + 1;
    let mel_min = hz_to_mel_slaney(BEAT_MIN_HZ);
    let mel_max = hz_to_mel_slaney(BEAT_MAX_HZ);
    let edges: Vec<f64> = (0..=BEAT_MELS + 1)
        .map(|i| mel_to_hz_slaney(mel_min + (mel_max - mel_min) * i as f64 / (BEAT_MELS + 1) as f64))
        .collect();
    let mut filters = Vec::with_capacity(BEAT_MELS);
    for m in 0..BEAT_MELS {
        let left = edges[m];
        let centre = edges[m + 1];
        let right = edges[m + 2];
        let to_bin = |hz: f64| hz * BEAT_FFT as f64 / BEAT_SR;
        let first = to_bin(left).floor().max(0.0) as usize;
        let last = (to_bin(right).ceil() as usize).min(bins - 1);
        let mut weights = Vec::new();
        if last >= first {
            weights.reserve(last - first + 1);
            for bin in first..=last {
                let hz = bin as f64 * BEAT_SR / BEAT_FFT as f64;
                let rising = if centre > left { (hz - left) / (centre - left) } else { 0.0 };
                let falling = if right > centre { (right - hz) / (right - centre) } else { 0.0 };
                weights.push(rising.min(falling).max(0.0));
            }
        }
        filters.push(MelFilter { first_bin: first, weights });
    }
    filters
}

/// Computes the exact torchaudio log-mel spectrogram expected by `beat_this_final0_q8.onnx`.
/// Returns `(flat_values, frame_count)` in `[frames, 128]` row-major layout.
pub fn compute_beat_mel(samples: &[f32]) -> Option<(Vec<f32>, usize)> {
    let pad = BEAT_FFT / 2;
    if samples.len() <= pad + 1 {
        return None;
    }
    let mut padded = Vec::with_capacity(samples.len() + 2 * pad);
    for i in (1..=pad).rev() {
        padded.push(samples[i]);
    }
    padded.extend_from_slice(samples);
    for i in 1..=pad {
        padded.push(samples[samples.len() - 1 - i]);
    }
    if padded.len() < BEAT_FFT {
        return None;
    }
    let frames = (padded.len() - BEAT_FFT) / BEAT_HOP + 1;
    let bins = BEAT_FFT / 2 + 1;
    let norm = (BEAT_FFT as f64).sqrt();
    let window: Vec<f32> = (0..BEAT_FFT)
        .map(|i| (0.5 - 0.5 * (TAU as f64 * i as f64 / BEAT_FFT as f64).cos()) as f32)
        .collect();
    let filters = build_mel_filterbank();

    let mut planner = RealFftPlanner::<f32>::new();
    let fft = planner.plan_fft_forward(BEAT_FFT);
    let mut input = fft.make_input_vec();
    let mut spectrum = fft.make_output_vec();
    let mut scratch = fft.make_scratch_vec();
    let mut mag = vec![0.0f64; bins];
    let mut out = vec![0.0f32; frames * BEAT_MELS];

    for frame in 0..frames {
        let start = frame * BEAT_HOP;
        for i in 0..BEAT_FFT {
            input[i] = padded[start + i] * window[i];
        }
        if fft.process_with_scratch(&mut input, &mut spectrum, &mut scratch).is_err() {
            return None;
        }
        for b in 0..bins {
            let c = spectrum[b];
            mag[b] = ((c.re as f64).hypot(c.im as f64)) / norm;
        }
        let row = &mut out[frame * BEAT_MELS..(frame + 1) * BEAT_MELS];
        for (m, filter) in filters.iter().enumerate() {
            let mut energy = 0.0f64;
            for (off, &w) in filter.weights.iter().enumerate() {
                energy += mag[filter.first_bin + off] * w;
            }
            row[m] = (1000.0 * energy.max(1e-10)).ln_1p() as f32;
        }
    }
    Some((out, frames))
}

fn run_beat_this(session: &mut Session, pcm22: &[f32], offset_secs: f64) -> Option<BeatGrid> {
    let (mel, frames) = compute_beat_mel(pcm22)?;
    let mut beat_logits = vec![0.0f32; frames];
    let mut downbeat_logits = vec![0.0f32; frames];
    let input_name = session.inputs().first()?.name().to_owned();

    let stride = BEAT_CHUNK_FRAMES - 2 * BEAT_BORDER_FRAMES;
    let mut start = 0usize;
    while start < frames {
        let len = BEAT_CHUNK_FRAMES.min(frames - start);
        if len <= 2 * BEAT_BORDER_FRAMES && start > 0 {
            break;
        }
        let chunk = &mel[start * BEAT_MELS..(start + len) * BEAT_MELS];
        let tensor = TensorRef::from_array_view(([1usize, len, BEAT_MELS], chunk)).ok()?;
        let outputs = session.run(ort::inputs![input_name.as_str() => tensor]).ok()?;
        if outputs.len() < 2 {
            return None;
        }
        let (_, beat_slice) = outputs[0].try_extract_tensor::<f32>().ok()?;
        let (_, db_slice) = outputs[1].try_extract_tensor::<f32>().ok()?;

        let keep_from = if start == 0 { 0 } else { BEAT_BORDER_FRAMES };
        let keep_to = if start + len >= frames { len } else { len - BEAT_BORDER_FRAMES };
        for idx in keep_from..keep_to {
            let target = start + idx;
            if target >= frames || idx >= beat_slice.len() || idx >= db_slice.len() {
                break;
            }
            beat_logits[target] = beat_slice[idx];
            downbeat_logits[target] = db_slice[idx];
        }
        if start + len >= frames {
            break;
        }
        start += stride;
    }

    let fps = BEAT_SR / BEAT_HOP as f64;
    let beat_frames = pick_peaks(&beat_logits);
    if beat_frames.len() < 8 {
        return None;
    }
    let beats_f64: Vec<f64> = beat_frames.iter().map(|&f| f / fps + offset_secs).collect();
    let bpm = tempo_from_beats(&beats_f64)?;

    // Snap each downbeat peak onto its nearest detected beat so downbeats are a strict subset.
    let mut downbeats: Vec<f32> = pick_peaks(&downbeat_logits)
        .into_iter()
        .map(|f| f / fps + offset_secs)
        .map(|t| {
            beats_f64
                .iter()
                .copied()
                .min_by(|a, b| (a - t).abs().total_cmp(&(b - t).abs()))
                .unwrap_or(beats_f64[0]) as f32
        })
        .collect();
    downbeats.sort_by(f32::total_cmp);
    downbeats.dedup_by(|a, b| (*a - *b).abs() < 0.01);

    let peak_logits: Vec<f64> = beat_frames
        .iter()
        .map(|&f| beat_logits.get(f.round() as usize).copied().unwrap_or(0.0) as f64)
        .collect();
    let confidence = grid_confidence(&beats_f64, &peak_logits) as f32;
    let beats = beats_f64.into_iter().map(|b| b as f32).collect();

    Some(BeatGrid {
        beats,
        downbeats,
        bpm: bpm as f32,
        confidence,
    })
}

/// Parabolic sub-frame peak picking over Beat This! logits (matches BitChord `BeatTracker::pickPeaks`).
pub fn pick_peaks(logits: &[f32]) -> Vec<f64> {
    let half = BEAT_PEAK_WINDOW / 2;
    let mut raw = Vec::new();
    for (i, &val) in logits.iter().enumerate() {
        if val <= 0.0 {
            continue;
        }
        let lo = i.saturating_sub(half);
        let hi = (i + half).min(logits.len() - 1);
        if (lo..=hi).all(|j| logits[j] <= val) {
            raw.push(i);
        }
    }
    let mut deduped = Vec::new();
    let mut i = 0;
    while i < raw.len() {
        let mut mean = raw[i] as f64;
        let mut count = 1.0;
        while i + 1 < raw.len() && (raw[i + 1] as f64 - mean) <= 1.0 {
            i += 1;
            count += 1.0;
            mean += (raw[i] as f64 - mean) / count;
        }
        deduped.push(mean.round() as usize);
        i += 1;
    }
    deduped
        .into_iter()
        .map(|frame| {
            if frame == 0 || frame + 1 >= logits.len() {
                return frame as f64;
            }
            let l = logits[frame - 1] as f64;
            let c = logits[frame] as f64;
            let r = logits[frame + 1] as f64;
            let denom = l - 2.0 * c + r;
            if denom.abs() <= 1e-9 {
                frame as f64
            } else {
                frame as f64 + (0.5 * (l - r) / denom).clamp(-0.5, 0.5)
            }
        })
        .collect()
}

fn median(values: &[f64]) -> f64 {
    if values.is_empty() {
        return 0.0;
    }
    let mut s = values.to_vec();
    s.sort_by(f64::total_cmp);
    s[s.len() / 2]
}

fn tempo_from_beats(beats: &[f64]) -> Option<f64> {
    if beats.len() < 8 {
        return None;
    }
    let gaps: Vec<f64> = beats.windows(2).map(|w| w[1] - w[0]).collect();
    let rough = median(&gaps);
    if rough <= 0.0 {
        return None;
    }
    let kept: Vec<f64> = gaps.iter().copied().filter(|&g| (g - rough).abs() <= rough * 0.2).collect();
    let interval = median(if kept.len() >= 4 { &kept } else { &gaps });
    if interval <= 0.0 {
        return None;
    }
    let bpm = 60.0 / interval;
    (40.0..=220.0).contains(&bpm).then_some(bpm)
}

fn grid_confidence(beats: &[f64], peak_logits: &[f64]) -> f64 {
    if beats.len() < 8 {
        return 0.0;
    }
    let gaps: Vec<f64> = beats.windows(2).map(|w| w[1] - w[0]).collect();
    let interval = median(&gaps);
    if interval <= 0.0 {
        return 0.0;
    }
    let regular = gaps.iter().filter(|&&g| (g - interval).abs() <= interval * 0.1).count() as f64 / gaps.len() as f64;
    let strength = 1.0 / (1.0 + (-(median(peak_logits) - 0.5)).exp());
    (0.35 + 0.4 * regular + 0.25 * strength).clamp(0.0, 0.95)
}

// ------------------------------------------------------------------ Open-Unmix UMX-HQ Vocals

fn run_vocal_tracker(
    session: &mut Session,
    left: &[f32],
    right: &[f32],
    rate: f64,
    full_window_dur: f32,
    sub_offset_secs: f32,
) -> Option<Vec<f32>> {
    let l44 = resample_mono_sinc(left, rate, VOCAL_SR);
    let r44 = resample_mono_sinc(right, rate, VOCAL_SR);
    let pad = VOCAL_FFT / 2;
    if l44.len() <= pad + 1 || r44.len() != l44.len() {
        return None;
    }
    let padded_len = l44.len() + 2 * pad;
    let frames = ((padded_len - VOCAL_FFT) / VOCAL_HOP + 1).min(VOCAL_FIXED_FRAMES);
    if frames < 4 {
        return None;
    }

    let window: Vec<f32> = (0..VOCAL_FFT)
        .map(|i| (0.5 - 0.5 * (TAU as f64 * i as f64 / VOCAL_FFT as f64).cos()) as f32)
        .collect();
    let mut planner = RealFftPlanner::<f32>::new();
    let fft = planner.plan_fft_forward(VOCAL_FFT);
    let mut input = fft.make_input_vec();
    let mut spectrum = fft.make_output_vec();
    let mut scratch = fft.make_scratch_vec();

    // Direct [1, 2, VOCAL_BINS, VOCAL_FIXED_FRAMES] tensor buffer (zero-padded tail).
    let mut mix = vec![0.0f32; 2 * VOCAL_BINS * VOCAL_FIXED_FRAMES];
    let channels = [&l44, &r44];
    for (ch, src) in channels.iter().enumerate() {
        let mut padded = Vec::with_capacity(padded_len);
        for i in (1..=pad).rev() {
            padded.push(src[i]);
        }
        padded.extend_from_slice(src);
        for i in 1..=pad {
            padded.push(src[src.len() - 1 - i]);
        }
        let ch_base = ch * VOCAL_BINS * VOCAL_FIXED_FRAMES;
        for f in 0..frames {
            let start = f * VOCAL_HOP;
            for i in 0..VOCAL_FFT {
                input[i] = padded[start + i] * window[i];
            }
            if fft.process_with_scratch(&mut input, &mut spectrum, &mut scratch).is_err() {
                return None;
            }
            // Raw unnormalized DFT magnitude (matches torch.stft(normalized=False)).
            for b in 0..VOCAL_BINS {
                let c = spectrum[b];
                mix[ch_base + b * VOCAL_FIXED_FRAMES + f] = c.re.hypot(c.im);
            }
        }
    }

    let input_name = session.inputs().first()?.name().to_owned();
    let tensor = TensorRef::from_array_view(([1usize, 2, VOCAL_BINS, VOCAL_FIXED_FRAMES], mix.as_slice())).ok()?;
    let outputs = session.run(ort::inputs![input_name.as_str() => tensor]).ok()?;
    let (_, target) = outputs[0].try_extract_tensor::<f32>().ok()?;
    if target.len() < mix.len() {
        return None;
    }

    let low_bin = (VOCAL_LOW_HZ * VOCAL_FFT as f64 / VOCAL_SR).floor().max(0.0) as usize;
    let high_bin = (VOCAL_HIGH_HZ * VOCAL_FFT as f64 / VOCAL_SR).ceil().min((VOCAL_BINS - 1) as f64) as usize;
    let mut raw_curve = vec![0.0f32; frames];
    for (f, out_slot) in raw_curve.iter_mut().enumerate() {
        let mut sum = 0.0f64;
        let mut count = 0u32;
        for ch in 0..2 {
            let ch_base = ch * VOCAL_BINS * VOCAL_FIXED_FRAMES;
            for b in low_bin..=high_bin {
                let idx = ch_base + b * VOCAL_FIXED_FRAMES + f;
                let m = mix[idx];
                if m <= 1e-6 {
                    continue;
                }
                sum += (target[idx] / m).clamp(0.0, 1.0) as f64;
                count += 1;
            }
        }
        *out_slot = if count > 0 { (sum / count as f64) as f32 } else { 0.0 };
    }

    // Resample STFT frame curve (~43.066 fps) onto the section's compact CURVE_FPS timeline.
    let out_len = ((full_window_dur * CURVE_FPS).ceil() as usize).max(1);
    let mut curve = vec![0.0f32; out_len];
    let stft_fps = (VOCAL_SR / VOCAL_HOP as f64) as f32;
    for (k, slot) in curve.iter_mut().enumerate() {
        let t_sec = (k as f32 + 0.5) / CURVE_FPS;
        let rel = t_sec - sub_offset_secs;
        if rel < 0.0 {
            continue;
        }
        let f_lo = ((rel - 0.125) * stft_fps).floor().max(0.0) as usize;
        let f_hi = (((rel + 0.125) * stft_fps).ceil() as usize).min(frames);
        if f_hi > f_lo {
            let sum: f32 = raw_curve[f_lo..f_hi].iter().sum();
            *slot = (sum / (f_hi - f_lo) as f32).clamp(0.0, 1.0);
        }
    }
    Some(curve)
}

// ------------------------------------------------------------------ windowed-sinc resampler

/// Fast anti-aliased polyphase windowed-sinc mono resampler (256-phase × 17-tap Hann-windowed
/// kernel LUT with linear phase interpolation) so downsampling to 22,050 Hz / 44,100 Hz never
/// aliases high frequencies into Beat This! or UMX-HQ while avoiding per-sample trig (~25× faster).
pub fn resample_mono_sinc(samples: &[f32], in_rate: f64, out_rate: f64) -> Vec<f32> {
    if samples.is_empty() || (in_rate - out_rate).abs() < 1.0 {
        return samples.to_vec();
    }
    const HALF_TAPS: usize = 8;
    const TAPS: usize = HALF_TAPS * 2 + 1;
    const PHASES: usize = 256;

    let ratio = out_rate / in_rate;
    let out_len = ((samples.len() as f64 * ratio).round() as usize).max(1);
    let cutoff = ratio.min(1.0) * 0.92;
    let win_scale = PI as f64 / (HALF_TAPS as f64 + 1.0);

    // Precompute PHASES + 1 fractional offset rows [0.0 ..= 1.0] (17.5 KB total), each DC-normalized.
    let mut lut = vec![[0.0f32; TAPS]; PHASES + 1];
    for (p, row) in lut.iter_mut().enumerate() {
        let frac = p as f64 / PHASES as f64;
        let mut wsum = 0.0f64;
        let mut tmp = [0.0f64; TAPS];
        for (t, slot) in tmp.iter_mut().enumerate() {
            let k = t as isize - HALF_TAPS as isize;
            let d = frac - k as f64;
            let x = PI as f64 * cutoff * d;
            let sinc = if x.abs() < 1e-9 { cutoff } else { cutoff * x.sin() / x };
            let win = 0.5 * (1.0 + (d * win_scale).cos());
            let w = sinc * win;
            *slot = w;
            wsum += w;
        }
        let inv = if wsum.abs() > 1e-9 { 1.0 / wsum } else { 1.0 };
        for (dst, &w) in row.iter_mut().zip(&tmp) {
            *dst = (w * inv) as f32;
        }
    }

    let n = samples.len();
    let inv_ratio = 1.0 / ratio;
    let mut out = Vec::with_capacity(out_len);
    for i in 0..out_len {
        let src = i as f64 * inv_ratio;
        let center = src.floor() as isize;
        let frac = (src - center as f64).clamp(0.0, 1.0);
        let p_f = frac * PHASES as f64;
        let p0 = (p_f as usize).min(PHASES - 1);
        let alpha = (p_f - p0 as f64) as f32;
        let k0 = &lut[p0];
        let k1 = &lut[p0 + 1];

        if center >= HALF_TAPS as isize && (center as usize + HALF_TAPS) < n {
            // Fast branchless interior path (handles >99.9% of all samples).
            let base = (center - HALF_TAPS as isize) as usize;
            let slice = &samples[base..base + TAPS];
            let mut acc0 = 0.0f32;
            let mut acc1 = 0.0f32;
            for t in 0..TAPS {
                let s = slice[t];
                acc0 += s * k0[t];
                acc1 += s * k1[t];
            }
            out.push(acc0 + (acc1 - acc0) * alpha);
        } else {
            let mut acc = 0.0f32;
            let mut wsum = 0.0f32;
            for t in 0..TAPS {
                let idx = center + t as isize - HALF_TAPS as isize;
                if idx < 0 || idx as usize >= n {
                    continue;
                }
                let w = k0[t] + (k1[t] - k0[t]) * alpha;
                acc += samples[idx as usize] * w;
                wsum += w;
            }
            out.push(if wsum.abs() > 1e-6 { acc / wsum } else { 0.0 });
        }
    }
    out
}

// ------------------------------------------------------------------ DSP curves & Camelot key

fn compute_dsp_curves(mono: &[f32], rate: u32) -> (Vec<[f32; 3]>, Vec<f32>, Vec<f32>, Option<u16>) {
    let rate_f = rate as f32;
    let total_frames = mono.len().max(WAVEFORM_BINS);
    let frames_per_bin = (total_frames / WAVEFORM_BINS).max(1);
    let frames_per_curve = (rate_f / CURVE_FPS).round().max(1.0) as usize;
    let curve_len = (mono.len() / frames_per_curve).max(1);

    let lp200_a = 1.0 - (-TAU * 200.0 / rate_f).exp();
    let lp250_a = 1.0 - (-TAU * 250.0 / rate_f).exp();
    let lp2500_a = 1.0 - (-TAU * 2500.0 / rate_f).exp();
    let (mut lp200, mut lp250, mut lp2500) = (0.0f32, 0.0f32, 0.0f32);

    let mut raw_bins = vec![[0.0f32; 3]; WAVEFORM_BINS];
    let mut bin_counts = vec![0u32; WAVEFORM_BINS];
    let mut e_sum = vec![0.0f32; curve_len];
    let mut low_sum = vec![0.0f32; curve_len];
    let mut c_counts = vec![0u32; curve_len];

    let hop = ((rate_f * 0.01).round() as usize).max(1);
    let mut onsets = Vec::with_capacity(mono.len() / hop + 1);
    let mut hop_energy = 0.0f32;
    let mut hop_n = 0usize;

    for (idx, &s) in mono.iter().enumerate() {
        lp200 += lp200_a * (s - lp200);
        lp250 += lp250_a * (s - lp250);
        lp2500 += lp2500_a * (s - lp2500);
        let low = lp250;
        let mid = lp2500 - lp250;
        let high = s - lp2500;

        let b = (idx / frames_per_bin).min(WAVEFORM_BINS - 1);
        raw_bins[b][0] += low * low;
        raw_bins[b][1] += mid * mid;
        raw_bins[b][2] += high * high;
        bin_counts[b] += 1;

        let ci = (idx / frames_per_curve).min(curve_len - 1);
        e_sum[ci] += s * s;
        low_sum[ci] += lp200 * lp200;
        c_counts[ci] += 1;

        hop_energy += s * s;
        hop_n += 1;
        if hop_n >= hop {
            onsets.push((hop_energy / hop_n as f32).sqrt());
            hop_energy = 0.0;
            hop_n = 0;
        }
    }

    let mut peak = 1e-4f32;
    let mut bins = vec![[0.0f32; 3]; WAVEFORM_BINS];
    for i in 0..WAVEFORM_BINS {
        let n = bin_counts[i].max(1) as f32;
        for c in 0..3 {
            let rms = (raw_bins[i][c] / n).sqrt();
            bins[i][c] = rms;
            peak = peak.max(rms);
        }
    }
    for b in &mut bins {
        for v in b.iter_mut() {
            *v = (*v / peak).powf(0.75).clamp(0.0, 1.0);
        }
    }

    let norm_curve = |sums: Vec<f32>| -> Vec<f32> {
        let rms: Vec<f32> = sums
            .into_iter()
            .zip(c_counts.iter())
            .map(|(s, &n)| (s / n.max(1) as f32).sqrt())
            .collect();
        let p = rms.iter().copied().fold(1e-4f32, f32::max);
        rms.into_iter().map(|v| (v / p).clamp(0.0, 1.0)).collect()
    };

    let energy_curve = norm_curve(e_sum);
    let low_energy_curve = norm_curve(low_sum);
    let onset_bpm = estimate_bpm(&onsets, 100.0);
    (bins, energy_curve, low_energy_curve, onset_bpm)
}

fn detect_audible_start(energy: &[f32], window_start: f32) -> f32 {
    for (i, &e) in energy.iter().enumerate() {
        if e >= 0.08 {
            return window_start + i as f32 / CURVE_FPS;
        }
    }
    window_start
}

fn detect_content_end(energy: &[f32], window_start: f32, window_end: f32) -> f32 {
    for (i, &e) in energy.iter().enumerate().rev() {
        if e >= 0.07 {
            return (window_start + (i + 1) as f32 / CURVE_FPS).min(window_end);
        }
    }
    window_end
}

/// Estimates musical key using a 12-bin FFT chroma profile correlated against the
/// Krumhansl-Schmuckler major/minor key templates, mapped onto the DJ Camelot wheel.
pub fn estimate_camelot_key(mono: &[f32], rate: u32) -> Option<(String, f32)> {
    const N_FFT: usize = 4096;
    const HOP: usize = 2048;
    if mono.len() < N_FFT {
        return None;
    }
    let mut planner = RealFftPlanner::<f32>::new();
    let fft = planner.plan_fft_forward(N_FFT);
    let mut input = fft.make_input_vec();
    let mut spec = fft.make_output_vec();
    let mut scratch = fft.make_scratch_vec();
    let win: Vec<f32> = (0..N_FFT)
        .map(|i| 0.5 - 0.5 * (TAU * i as f32 / N_FFT as f32).cos())
        .collect();

    let mut chroma = [0.0f64; 12];
    let min_bin = ((65.0 * N_FFT as f32 / rate as f32).ceil() as usize).max(1);
    let max_bin = ((2000.0 * N_FFT as f32 / rate as f32).floor() as usize).min(N_FFT / 2);

    let mut pos = 0usize;
    let mut frames = 0u32;
    while pos + N_FFT <= mono.len() {
        for i in 0..N_FFT {
            input[i] = mono[pos + i] * win[i];
        }
        if fft.process_with_scratch(&mut input, &mut spec, &mut scratch).is_ok() {
            for (b, c) in spec.iter().enumerate().take(max_bin + 1).skip(min_bin) {
                let hz = b as f64 * rate as f64 / N_FFT as f64;
                let midi = 69.0 + 12.0 * (hz / 440.0).log2();
                let pc = ((midi.round() as i32).rem_euclid(12)) as usize;
                let mag = (c.re as f64).hypot(c.im as f64);
                chroma[pc] += mag * mag;
            }
            frames += 1;
        }
        pos += HOP * 2; // stride every ~90ms for fast low-CPU key estimation
    }
    if frames == 0 {
        return None;
    }
    let total: f64 = chroma.iter().sum();
    if total <= 1e-9 {
        return None;
    }
    for c in &mut chroma {
        *c /= total;
    }

    // Krumhansl-Schmuckler major & minor pitch-class profiles (C = 0).
    const MAJOR: [f64; 12] = [6.35, 2.23, 3.48, 2.33, 4.38, 4.09, 2.52, 5.19, 2.39, 3.66, 2.29, 2.88];
    const MINOR: [f64; 12] = [6.33, 2.68, 3.52, 5.38, 2.60, 3.53, 2.54, 4.75, 3.98, 2.69, 3.34, 3.17];
    // Pitch class (C=0..B=11) -> Camelot wheel notation (B = Major, A = Minor).
    const CAMELOT_MAJ: [&str; 12] = ["8B", "3B", "10B", "5B", "12B", "7B", "2B", "9B", "4B", "11B", "6B", "1B"];
    const CAMELOT_MIN: [&str; 12] = ["5A", "12A", "7A", "2A", "9A", "4A", "11A", "6A", "1A", "8A", "3A", "10A"];

    let pearson = |profile: &[f64; 12], shift: usize| -> f64 {
        let mut mean_x = 0.0;
        let mut mean_y = 0.0;
        for i in 0..12 {
            mean_x += chroma[(i + shift) % 12];
            mean_y += profile[i];
        }
        mean_x /= 12.0;
        mean_y /= 12.0;
        let (mut num, mut dx, mut dy) = (0.0, 0.0, 0.0);
        for i in 0..12 {
            let x = chroma[(i + shift) % 12] - mean_x;
            let y = profile[i] - mean_y;
            num += x * y;
            dx += x * x;
            dy += y * y;
        }
        let denom = (dx * dy).sqrt();
        if denom > 1e-9 { num / denom } else { 0.0 }
    };

    let mut best_corr = -2.0f64;
    let mut second_corr = -2.0f64;
    let mut best_cam = "";

    for shift in 0..12 {
        for (profile, table) in [(&MAJOR, &CAMELOT_MAJ), (&MINOR, &CAMELOT_MIN)] {
            let corr = pearson(profile, shift);
            if corr > best_corr {
                second_corr = best_corr;
                best_corr = corr;
                best_cam = table[shift];
            } else if corr > second_corr {
                second_corr = corr;
            }
        }
    }
    let margin = (best_corr - second_corr).max(0.0);
    let conf = (best_corr.max(0.0) * 0.65 + (margin * 3.0).min(0.35)).clamp(0.0, 1.0) as f32;
    if best_cam.is_empty() || conf < 0.25 {
        return None;
    }
    Some((best_cam.to_owned(), conf))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn beat_mel_has_exact_50fps_shape_and_finite_values() {
        // 3 seconds of 440 Hz sine at 22,050 Hz -> ~151 frames x 128 mels.
        let n = (BEAT_SR * 3.0) as usize;
        let pcm: Vec<f32> = (0..n).map(|i| (TAU * 440.0 * i as f32 / BEAT_SR as f32).sin() * 0.4).collect();
        let (vals, frames) = compute_beat_mel(&pcm).expect("mel spectrogram");
        assert!((149..=152).contains(&frames), "frames={frames}");
        assert_eq!(vals.len(), frames * BEAT_MELS);
        assert!(vals.iter().all(|v| v.is_finite() && *v >= 0.0));
    }

    #[test]
    fn peak_picker_recovers_subframe_120_bpm_grid() {
        // 120 BPM = 0.5 s = 25.0 frames at 50 fps.
        let mut logits = vec![-4.0f32; 400];
        for k in 0..15 {
            let f = 20 + k * 25;
            if f + 1 < logits.len() {
                logits[f - 1] = 1.0;
                logits[f] = 3.5;
                logits[f + 1] = 1.0;
            }
        }
        let peaks = pick_peaks(&logits);
        assert_eq!(peaks.len(), 15);
        let times: Vec<f64> = peaks.iter().map(|&p| p / 50.0).collect();
        let bpm = tempo_from_beats(&times).expect("120 bpm");
        assert!((bpm - 120.0).abs() < 0.5, "got {bpm}");
    }

    #[test]
    fn camelot_key_identifies_c_major_chord() {
        // C4 (261.63), E4 (329.63), G4 (392.00) sustained triad -> 8B (C Major).
        let rate = 22_050u32;
        let n = rate as usize * 3;
        let pcm: Vec<f32> = (0..n)
            .map(|i| {
                let t = i as f32 / rate as f32;
                0.35 * (TAU * 261.63 * t).sin() + 0.30 * (TAU * 329.63 * t).sin() + 0.30 * (TAU * 392.00 * t).sin()
            })
            .collect();
        let (cam, conf) = estimate_camelot_key(&pcm, rate).expect("key");
        assert_eq!(cam, "8B", "expected C major (8B), got {cam} (conf={conf})");
        assert!(conf > 0.3);
    }

    #[test]
    fn polyphase_sinc_preserves_passband_and_rejects_nyquist_aliasing() {
        let in_rate = 48_000.0;
        let out_rate = 22_050.0;
        let n = 48_000;
        // 1 kHz tone well inside passband should survive with near-unity RMS.
        let low: Vec<f32> = (0..n).map(|i| (TAU * 1000.0 * i as f32 / in_rate as f32).sin()).collect();
        let low_rs = resample_mono_sinc(&low, in_rate, out_rate);
        assert!((low_rs.len() as isize - 22_050).abs() <= 2);
        let low_rms = (low_rs[200..low_rs.len() - 200].iter().map(|s| s * s).sum::<f32>() / (low_rs.len() - 400) as f32).sqrt();
        assert!(low_rms > 0.65 && low_rms < 0.74, "passband rms={low_rms}");

        // 18 kHz tone above target Nyquist (11.025 kHz) must be strongly attenuated.
        let high: Vec<f32> = (0..n).map(|i| (TAU * 18_000.0 * i as f32 / in_rate as f32).sin()).collect();
        let high_rs = resample_mono_sinc(&high, in_rate, out_rate);
        let high_rms = (high_rs[200..high_rs.len() - 200].iter().map(|s| s * s).sum::<f32>() / (high_rs.len() - 400) as f32).sqrt();
        assert!(high_rms < 0.05, "alias rms should be < 0.05, got {high_rms}");
    }
}
