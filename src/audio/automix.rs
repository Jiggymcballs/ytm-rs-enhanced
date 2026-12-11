//! AutoMix transition DSP: equal-power crossfading with smooth headroom trim, 24 dB/octave
//! Butterworth state-variable low-pass/high-pass filter sweeps for a clean midpoint bass swap,
//! and a warm filtered tape echo-out tail on the outgoing track.

use std::f32::consts::{FRAC_PI_2, PI, TAU};

use super::automix_plan::PlanStyle;

/// Cutoff at or above which the low-pass filter is parked (bypassed).
pub const OPEN_LP_HZ: f32 = 20_000.0;
/// Cutoff at or below which the high-pass filter is parked (bypassed).
pub const OFF_HP_HZ: f32 = 20.0;
/// High-pass cutoff used to carve out sub-bass/kick during the midpoint bass swap.
const SWAP_HP_HZ: f32 = 340.0;
/// Warm low-pass floor reached as the outgoing track melts away.
const OUT_LP_END_HZ: f32 = 720.0;
/// Initial low-pass opening for the incoming track so highs bloom smoothly.
const IN_LP_START_HZ: f32 = 4_200.0;
/// Two cascaded second-order sections -> 24 dB/octave Butterworth response.
const STAGES: usize = 2;
const BUTTERWORTH_Q: [f32; STAGES] = [0.54120, 1.30656];
/// Frames between filter coefficient glides (~1.3 ms at 48 kHz).
const GLIDE_FRAMES: u32 = 64;
const GLIDE_RATE: f32 = 0.05;
const SETTLED_HZ: f32 = 1.0;

// Tape echo-out constants (each repeat darker & thinner, decaying cleanly).
const ECHO_FEEDBACK: f32 = 0.40;
const ECHO_WET: f32 = 0.48;
const ECHO_LP_HZ: f32 = 3_500.0;
const ECHO_HP_HZ: f32 = 250.0;

/// Equal-power gains with smooth headroom trim (`1 / sqrt(in + out)`), holding constant
/// perceived loudness while preventing peak sum clipping in the mixer.
pub fn equal_power_gain(t: f32, incoming: bool) -> f32 {
    let t = t.clamp(0.0, 1.0);
    let in_g = (t * FRAC_PI_2).sin();
    let out_g = (t * FRAC_PI_2).cos();
    let headroom = 1.0 / (in_g + out_g).max(1.0).sqrt();
    (if incoming { in_g } else { out_g }) * headroom
}

fn smoothstep(edge0: f32, edge1: f32, x: f32) -> f32 {
    let u = ((x - edge0) / (edge1 - edge0)).clamp(0.0, 1.0);
    u * u * (3.0 - 2.0 * u)
}

fn log_lerp(from_hz: f32, to_hz: f32, u: f32) -> f32 {
    let a = from_hz.max(10.0).ln();
    let b = to_hz.max(10.0).ln();
    (a + (b - a) * u.clamp(0.0, 1.0)).exp()
}

/// Style- and bass-swap-aware `(low_pass_hz, high_pass_hz)` targets for AI-planned blends.
pub fn filter_targets_for(t: f32, incoming: bool, style: PlanStyle, bass_swap_frac: f32) -> (f32, f32) {
    let t = t.clamp(0.0, 1.0);
    if style == PlanStyle::EqualPower {
        return (OPEN_LP_HZ, OFF_HP_HZ);
    }
    let half = 0.11;
    let s0 = (bass_swap_frac - half).clamp(0.18, 0.72);
    let s1 = (bass_swap_frac + half).clamp(s0 + 0.08, 0.88);
    if incoming {
        let swap = smoothstep(s0, s1, t);
        let hp = log_lerp(SWAP_HP_HZ, OFF_HP_HZ, swap);
        let bloom_end = if style == PlanStyle::DjFilter { 0.55 } else { 0.32 };
        let bloom = smoothstep(0.0, bloom_end, t);
        let lp = log_lerp(IN_LP_START_HZ, OPEN_LP_HZ, bloom);
        (lp, hp)
    } else {
        let swap = smoothstep(s0, s1, t);
        let hp = log_lerp(OFF_HP_HZ, SWAP_HP_HZ, swap);
        let melt_end = match style {
            PlanStyle::DjFilter | PlanStyle::EchoOut => OUT_LP_END_HZ,
            PlanStyle::DjBlend => 1_800.0,
            PlanStyle::EqualPower => OPEN_LP_HZ,
        };
        let melt = smoothstep(0.28, 0.95, t);
        let lp = log_lerp(OPEN_LP_HZ, melt_end, melt);
        (lp, hp)
    }
}

/// Target `(send, dry)` for the outgoing tape echo-out tail at progress `t ∈ [0, 1]`.
fn echo_targets(t: f32) -> (f32, f32) {
    if t < 0.62 {
        return (0.0, 1.0);
    }
    let u = smoothstep(0.62, 0.86, t);
    let tail_off = 1.0 - smoothstep(0.88, 1.0, t);
    let send = 0.55 * u * tail_off;
    let dry = 1.0 - 0.55 * smoothstep(0.70, 0.98, t);
    (send, dry)
}

/// Two cascaded second-order topology-preserving state-variable filters (24 dB/oct Butterworth).
struct Svf24 {
    channels: usize,
    sample_rate: f32,
    cur_lp: f32,
    cur_hp: f32,
    low_state: Vec<[f32; 2]>,
    high_state: Vec<[f32; 2]>,
    low_a: [[f32; 3]; STAGES],
    high_a: [[f32; 4]; STAGES],
    frames_since_update: u32,
    dirty: bool,
}

impl Svf24 {
    fn new(channels: usize, sample_rate: u32, init_lp: f32, init_hp: f32) -> Self {
        let ch = channels.max(1);
        let mut s = Self {
            channels: ch,
            sample_rate: sample_rate.max(8_000) as f32,
            cur_lp: init_lp,
            cur_hp: init_hp,
            low_state: vec![[0.0; 2]; ch * STAGES],
            high_state: vec![[0.0; 2]; ch * STAGES],
            low_a: [[0.0; 3]; STAGES],
            high_a: [[0.0; 4]; STAGES],
            frames_since_update: GLIDE_FRAMES,
            dirty: false,
        };
        s.update_low_coeffs();
        s.update_high_coeffs();
        s
    }

    fn usable_cutoff(&self, hz: f32) -> f32 {
        hz.clamp(10.0, self.sample_rate * 0.45)
    }

    fn update_low_coeffs(&mut self) {
        let g = (PI * self.usable_cutoff(self.cur_lp) / self.sample_rate).tan();
        for (stage, &q) in BUTTERWORTH_Q.iter().enumerate() {
            let k = 1.0 / q;
            let a1 = 1.0 / (1.0 + g * (g + k));
            self.low_a[stage] = [a1, g * a1, g * g * a1];
        }
    }

    fn update_high_coeffs(&mut self) {
        let g = (PI * self.usable_cutoff(self.cur_hp) / self.sample_rate).tan();
        for (stage, &q) in BUTTERWORTH_Q.iter().enumerate() {
            let k = 1.0 / q;
            let a1 = 1.0 / (1.0 + g * (g + k));
            self.high_a[stage] = [a1, g * a1, g * g * a1, k];
        }
    }

    fn maybe_glide(&mut self, target_lp: f32, target_hp: f32) {
        self.frames_since_update += 1;
        if self.frames_since_update < GLIDE_FRAMES {
            return;
        }
        self.frames_since_update = 0;
        self.cur_lp = log_lerp(self.cur_lp, target_lp, GLIDE_RATE);
        self.cur_hp = log_lerp(self.cur_hp, target_hp, GLIDE_RATE);
        if self.cur_lp < OPEN_LP_HZ - SETTLED_HZ {
            self.update_low_coeffs();
        }
        if self.cur_hp > OFF_HP_HZ + SETTLED_HZ {
            self.update_high_coeffs();
        }
    }

    fn process(&mut self, channel: usize, mut sample: f32, target_lp: f32, target_hp: f32) -> f32 {
        if channel == 0 {
            self.maybe_glide(target_lp, target_hp);
        }
        let low_on = self.cur_lp < OPEN_LP_HZ - SETTLED_HZ;
        let high_on = self.cur_hp > OFF_HP_HZ + SETTLED_HZ;
        if !low_on && !high_on && target_lp >= OPEN_LP_HZ && target_hp <= OFF_HP_HZ {
            if self.dirty {
                self.low_state.fill([0.0; 2]);
                self.high_state.fill([0.0; 2]);
                self.dirty = false;
            }
            return sample;
        }
        self.dirty = true;
        let c = channel.min(self.channels - 1);
        if low_on {
            for stage in 0..STAGES {
                let st = &mut self.low_state[c * STAGES + stage];
                let [a1, a2, a3] = self.low_a[stage];
                let v3 = sample - st[1];
                let v1 = a1 * st[0] + a2 * v3;
                let v2 = st[1] + a2 * st[0] + a3 * v3;
                st[0] = 2.0 * v1 - st[0];
                st[1] = 2.0 * v2 - st[1];
                sample = v2;
            }
        }
        if high_on {
            for stage in 0..STAGES {
                let st = &mut self.high_state[c * STAGES + stage];
                let [a1, a2, a3, k] = self.high_a[stage];
                let v3 = sample - st[1];
                let v1 = a1 * st[0] + a2 * v3;
                let v2 = st[1] + a2 * st[0] + a3 * v3;
                st[0] = 2.0 * v1 - st[0];
                st[1] = 2.0 * v2 - st[1];
                sample -= k * v1 + v2;
            }
        }
        sample
    }
}

/// Warm filtered feedback delay for the outgoing AutoMix echo-out tail.
struct TapeEcho {
    channels: usize,
    ring: Vec<f32>,
    delay_frames: usize,
    pos: usize,
    lp: Vec<f32>,
    hp: Vec<f32>,
    lp_coeff: f32,
    hp_coeff: f32,
    send: f32,
    dry: f32,
}

impl TapeEcho {
    fn new(channels: usize, sample_rate: u32, delay_secs: f32) -> Self {
        let ch = channels.max(1);
        let rate = sample_rate.max(8_000) as f32;
        let delay_frames = ((delay_secs.clamp(0.15, 0.75) * rate).round() as usize).max(1);
        let one_pole = |hz: f32| 1.0 - (-TAU * hz / rate).exp();
        Self {
            channels: ch,
            ring: vec![0.0; delay_frames * ch],
            delay_frames,
            pos: 0,
            lp: vec![0.0; ch],
            hp: vec![0.0; ch],
            lp_coeff: one_pole(ECHO_LP_HZ),
            hp_coeff: one_pole(ECHO_HP_HZ),
            send: 0.0,
            dry: 1.0,
        }
    }

    fn process(&mut self, channel: usize, input: f32, target_send: f32, target_dry: f32) -> f32 {
        if channel == 0 {
            self.send += (target_send - self.send) * 0.002;
            self.dry += (target_dry - self.dry) * 0.002;
        }
        let c = channel.min(self.channels - 1);
        let idx = self.pos * self.channels + c;
        let delayed = self.ring[idx];
        let darker = self.lp[c] + self.lp_coeff * (delayed - self.lp[c]);
        self.lp[c] = darker;
        let rumble = self.hp[c] + self.hp_coeff * (darker - self.hp[c]);
        self.hp[c] = rumble;
        self.ring[idx] = input * self.send + (darker - rumble) * ECHO_FEEDBACK;
        let out = input * self.dry + delayed * ECHO_WET;
        if c + 1 == self.channels {
            self.pos += 1;
            if self.pos >= self.delay_frames {
                self.pos = 0;
            }
        }
        out
    }
}

/// Adaptive AutoMix transition duration (in seconds) chosen automatically from a track's
/// total length so manual crossfade duration is never required when AutoMix is active.
pub fn blend_secs_for(duration_secs: f32) -> f32 {
    if duration_secs >= 150.0 {
        10.0
    } else if duration_secs >= 90.0 {
        8.0
    } else if duration_secs >= 45.0 {
        6.0
    } else if duration_secs >= 16.0 {
        3.5
    } else {
        0.0
    }
}

/// Number of horizontal bins in the 3-band AutoMix transition waveform preview.
pub const WAVEFORM_BINS: usize = 72;

/// Estimates tempo (70..=170 BPM) via positive-difference onset autocorrelation.
pub fn estimate_bpm(envelope: &[f32], env_hz: f32) -> Option<u16> {
    if envelope.len() < (env_hz * 4.0) as usize {
        return None;
    }
    let mut onset = Vec::with_capacity(envelope.len());
    onset.push(0.0f32);
    for w in envelope.windows(2) {
        onset.push((w[1] - w[0]).max(0.0));
    }
    let mean = onset.iter().sum::<f32>() / onset.len() as f32;
    if mean < 1e-4 {
        return None;
    }
    for v in &mut onset {
        *v = (*v - mean).max(0.0);
    }

    let min_lag = ((env_hz * 60.0 / 170.0).round() as usize).max(1);
    let max_lag = ((env_hz * 60.0 / 70.0).round() as usize).min(onset.len() / 2);
    if min_lag >= max_lag {
        return None;
    }

    let mut best_lag = 0usize;
    let mut best_score = 0.0f32;
    let mut sum_score = 0.0f32;
    let mut count = 0usize;
    for lag in min_lag..=max_lag {
        let mut acc = 0.0f32;
        let len = onset.len() - lag;
        for i in 0..len {
            acc += onset[i] * onset[i + lag];
        }
        let mut score = acc / len as f32;
        // Include harmonic reinforcement at 2x lag to favor true beat periods over subdivisions.
        if lag * 2 < onset.len() {
            let mut h2 = 0.0f32;
            let len2 = onset.len() - lag * 2;
            for i in 0..len2 {
                h2 += onset[i] * onset[i + lag * 2];
            }
            score += 0.35 * (h2 / len2 as f32);
        }
        // Gentle perceptual weighting centered around 115 BPM.
        let bpm = 60.0 * env_hz / lag as f32;
        let prior = 1.0 - 0.15 * ((bpm - 115.0) / 55.0).powi(2);
        let weighted = score * prior.max(0.7);
        sum_score += weighted;
        count += 1;
        if weighted > best_score {
            best_score = weighted;
            best_lag = lag;
        }
    }
    let avg = sum_score / count.max(1) as f32;
    if best_lag == 0 || best_score < avg * 1.25 {
        return None;
    }
    let bpm = (60.0 * env_hz / best_lag as f32).round() as u16;
    (70..=170).contains(&bpm).then_some(bpm)
}

/// Per-source AutoMix DSP processor attached lazily to a `Meter<S>` during an AutoMix blend.
pub struct AutoMixDsp {
    incoming: bool,
    style: PlanStyle,
    bass_swap_frac: f32,
    filter: Svf24,
    echo: Option<TapeEcho>,
}

impl AutoMixDsp {
    pub fn new(incoming: bool, channels: usize, sample_rate: u32, style: PlanStyle, bass_swap_frac: f32, echo_delay_secs: f32) -> Self {
        let (init_lp, init_hp) = filter_targets_for(0.0, incoming, style, bass_swap_frac);
        let use_echo = !incoming && echo_delay_secs > 0.05 && matches!(style, PlanStyle::EchoOut | PlanStyle::DjFilter);
        Self {
            incoming,
            style,
            bass_swap_frac,
            filter: Svf24::new(channels, sample_rate, init_lp, init_hp),
            echo: use_echo.then(|| TapeEcho::new(channels, sample_rate, echo_delay_secs)),
        }
    }

    /// Processes one interleaved sample at normalized blend progress `t ∈ [0.0, 1.0]`.
    pub fn process(&mut self, channel: usize, t: f32, sample: f32) -> f32 {
        let (lp, hp) = filter_targets_for(t, self.incoming, self.style, self.bass_swap_frac);
        let mut s = if self.style == PlanStyle::EqualPower {
            sample
        } else {
            self.filter.process(channel, sample, lp, hp)
        };
        if let Some(echo) = &mut self.echo {
            let (send, dry) = echo_targets(t);
            if send > 1e-4 || echo.send > 1e-4 || dry < 0.999 || echo.dry < 0.999 {
                s = echo.process(channel, s, send, dry);
            }
        }
        s * equal_power_gain(t, self.incoming)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn equal_power_with_headroom_keeps_unity_ends_and_caps_midpoint_sum() {
        assert!((equal_power_gain(0.0, true) - 0.0).abs() < 1e-6);
        assert!((equal_power_gain(1.0, true) - 1.0).abs() < 1e-6);
        assert!((equal_power_gain(0.0, false) - 1.0).abs() < 1e-6);
        assert!((equal_power_gain(1.0, false) - 0.0).abs() < 1e-6);
        let mid_in = equal_power_gain(0.5, true);
        let mid_out = equal_power_gain(0.5, false);
        assert!((mid_in - mid_out).abs() < 1e-6);
        // Combined sum at midpoint stays bounded near ~1.19 instead of ~1.41.
        assert!(mid_in + mid_out < 1.20 && mid_in + mid_out > 1.15);
    }

    #[test]
    fn butterworth_filters_shape_low_and_high_frequencies() {
        let rate = 48_000u32;
        let mut lp = Svf24::new(1, rate, 400.0, OFF_HP_HZ);
        let mut hp = Svf24::new(1, rate, OPEN_LP_HZ, 400.0);
        // High-frequency 8 kHz sine: attenuated by 400 Hz LP, passed by 400 Hz HP.
        let mut lp_energy = 0.0f32;
        let mut hp_energy = 0.0f32;
        for i in 0..2048 {
            let x = (TAU * 8_000.0 * i as f32 / rate as f32).sin();
            let y_lp = lp.process(0, x, 400.0, OFF_HP_HZ);
            let y_hp = hp.process(0, x, OPEN_LP_HZ, 400.0);
            if i >= 512 {
                lp_energy += y_lp * y_lp;
                hp_energy += y_hp * y_hp;
            }
        }
        assert!(lp_energy < 0.05, "400 Hz LP should attenuate 8 kHz: {lp_energy}");
        assert!(hp_energy > 500.0, "400 Hz HP should pass 8 kHz: {hp_energy}");
    }

    #[test]
    fn tape_echo_repeats_and_decays_cleanly() {
        let mut echo = TapeEcho::new(1, 8_000, 0.375);
        let delay = echo.delay_frames;
        let mut peak_after_delay = 0.0f32;
        for i in 0..delay * 4 {
            let x = if i < 64 { 0.8 } else { 0.0 };
            let y = echo.process(0, x, 0.8, 0.5);
            assert!(y.is_finite());
            if i >= delay && i < delay * 2 {
                peak_after_delay = peak_after_delay.max(y.abs());
            }
        }
        assert!(peak_after_delay > 0.01, "expected audible echo repeat after delay");
    }

    #[test]
    fn adaptive_blend_length_scales_with_track_duration() {
        assert_eq!(blend_secs_for(220.0), 10.0);
        assert_eq!(blend_secs_for(120.0), 8.0);
        assert_eq!(blend_secs_for(60.0), 6.0);
        assert_eq!(blend_secs_for(30.0), 3.5);
        assert_eq!(blend_secs_for(10.0), 0.0);
    }

    #[test]
    fn bpm_estimator_finds_periodic_120_bpm_pulse_train() {
        // 120 BPM = 2 beats/sec -> 1 impulse every 50 frames at 100 Hz envelope rate.
        let mut env = vec![0.02f32; 1000];
        for i in (0..1000).step_by(50) {
            env[i] = 1.0;
            if i + 1 < 1000 {
                env[i + 1] = 0.6;
            }
        }
        let bpm = estimate_bpm(&env, 100.0).expect("120 BPM pulse should be detected");
        assert!((118..=122).contains(&bpm), "expected ~120 BPM, got {bpm}");
    }
}
