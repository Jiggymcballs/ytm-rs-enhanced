//! Reactive keyword-driven lyric effects for the Canvas Stage karaoke bar.
//!
//! Pure logic (keyword classification, per-line priority and cooldown selection,
//! split-gap layout math, fixed-cap particle simulation, and one-shot burst gating)
//! lives alongside the egui foreground/scrim painters so every rule is unit-tested
//! without a GUI.

use egui::{Color32, Mesh, Pos2, Rect, Shape, Stroke, Vec2, pos2, vec2};

use crate::theme;

/// Minimum non-effect lyric lines required after an effect line before another may fire.
pub const COOLDOWN_LINES: usize = 2;
/// Minimum song time (seconds) elapsed after an effect line starts before another may fire.
pub const COOLDOWN_SECS: f64 = 8.0;
/// Hard cap on live particles in the fixed-capacity pool.
pub const MAX_PARTICLES: usize = 120;

/// Desired width (px) of the mid-line split gap for Sun, Heart, and World lines.
pub const GAP_DESIRED: f32 = 38.0;
/// Minimum width (px) of the mid-line split gap before skipping the split entirely.
pub const GAP_MIN: f32 = 24.0;

/// Horizontal shear tangent (`dx / dy`) used to italicize `"rush"` in the Wave effect.
pub const RUSH_SKEW_TAN: f32 = 0.24;
/// Maximum total width expansion (px) applied by Disintegrate letter separation so letters
/// stay clear of the next word on tight lines.
const DISINTEGRATE_MAX_TOTAL_SPREAD_PX: f32 = 2.4;
/// Maximum per-step gap increase between adjacent letters during Disintegrate.
const DISINTEGRATE_MAX_STEP_PX: f32 = 0.85;

/// Visual effect categories driven by English keywords on synced lines.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum EffectKind {
    Heart,
    Sun,
    World,
    Moon,
    Crown,
    Lightning,
    Fire,
    Glitch,
    Crimson,
    Stars,
    Wave,
    Rain,
    Snow,
    Float,
    Disintegrate,
}

impl EffectKind {
    /// All fifteen effect kinds in display / preview order.
    #[cfg(any(debug_assertions, test))]
    pub const ALL: [EffectKind; 15] = [
        EffectKind::Sun,
        EffectKind::Wave,
        EffectKind::Stars,
        EffectKind::Heart,
        EffectKind::Disintegrate,
        EffectKind::Float,
        EffectKind::World,
        EffectKind::Fire,
        EffectKind::Lightning,
        EffectKind::Rain,
        EffectKind::Snow,
        EffectKind::Moon,
        EffectKind::Glitch,
        EffectKind::Crimson,
        EffectKind::Crown,
    ];

    /// Fixed priority used to pick one effect per line:
    /// Split-gap center-motif effects stay highest (Heart > Sun > World > Moon > Crown),
    /// followed by non-gap effects (Lightning > Fire > Glitch > Crimson > Stars > Wave >
    /// Rain > Snow > Float > Disintegrate).
    pub const fn priority(self) -> u8 {
        match self {
            Self::Heart => 14,
            Self::Sun => 13,
            Self::World => 12,
            Self::Moon => 11,
            Self::Crown => 10,
            Self::Lightning => 9,
            Self::Fire => 8,
            Self::Glitch => 7,
            Self::Crimson => 6,
            Self::Stars => 5,
            Self::Wave => 4,
            Self::Rain => 3,
            Self::Snow => 2,
            Self::Float => 1,
            Self::Disintegrate => 0,
        }
    }

    /// Unique small tag used to isolate effect glow cache keys from normal karaoke glows.
    pub const fn glow_tag(self) -> u32 {
        match self {
            Self::Heart => 1,
            Self::Sun => 2,
            Self::World => 3,
            Self::Stars => 4,
            Self::Wave => 5,
            Self::Float => 6,
            Self::Disintegrate => 7,
            Self::Fire => 8,
            Self::Lightning => 9,
            Self::Rain => 10,
            Self::Snow => 11,
            Self::Moon => 12,
            Self::Glitch => 13,
            Self::Crimson => 14,
            Self::Crown => 15,
        }
    }

    /// Only center-motif effects (Sun, Heart, World, Moon, Crown) open a mid-line split gap.
    pub const fn uses_split_gap(self) -> bool {
        matches!(self, Self::Sun | Self::Heart | Self::World | Self::Moon | Self::Crown)
    }

    /// Subtle tint blended into the dark readability scrim behind the active effect line.
    const fn scrim_hue(self) -> Color32 {
        match self {
            Self::Sun => Color32::from_rgb(255, 190, 80),
            Self::Wave => Color32::from_rgb(76, 224, 238),
            Self::Stars => Color32::from_rgb(255, 228, 138),
            Self::Heart => Color32::from_rgb(255, 108, 162),
            Self::Disintegrate => Color32::from_rgb(160, 168, 184),
            Self::Float => Color32::from_rgb(255, 178, 214),
            Self::World => Color32::from_rgb(96, 186, 255),
            Self::Fire => Color32::from_rgb(255, 128, 36),
            Self::Lightning => Color32::from_rgb(112, 228, 255),
            Self::Rain => Color32::from_rgb(112, 164, 212),
            Self::Snow => Color32::from_rgb(196, 232, 255),
            Self::Moon => Color32::from_rgb(192, 184, 252),
            Self::Glitch => Color32::from_rgb(212, 82, 232),
            Self::Crimson => Color32::from_rgb(196, 28, 52),
            Self::Crown => Color32::from_rgb(246, 212, 128),
        }
    }
}

/// Normalizes a raw word token: strips surrounding punctuation, lowercases, and strips
/// apostrophe suffixes (`'s`, `'ll`, trailing `'`, curly `’`).
pub fn normalize_word(raw: &str) -> String {
    let trimmed = raw.trim_matches(|c: char| !c.is_alphanumeric());
    if trimmed.is_empty() {
        return String::new();
    }
    let lower = trimmed.to_lowercase();
    let stem = match lower.find(['\'', '\u{2019}']) {
        Some(idx) => &lower[..idx],
        None => lower.as_str(),
    };
    stem.trim_matches(|c: char| !c.is_alphanumeric()).to_owned()
}

/// Exact English keyword classification after normalization. Never performs substring matching.
pub fn classify_word(raw: &str) -> Option<EffectKind> {
    let norm = normalize_word(raw);
    match norm.as_str() {
        "sun" | "shine" | "shining" | "sunlight" | "golden" | "bright" => Some(EffectKind::Sun),
        "sea" | "ocean" | "wave" | "waves" | "shore" | "tide" | "rush" | "water" => Some(EffectKind::Wave),
        "star" | "stars" | "glow" | "sparkle" | "night" | "sky" => Some(EffectKind::Stars),
        "love" | "heart" | "darling" | "kiss" => Some(EffectKind::Heart),
        "end" | "fade" | "ash" | "burn" | "dust" | "break" | "gone" => Some(EffectKind::Disintegrate),
        "bird" | "birds" | "fly" | "wing" | "wings" | "sing" | "singing" | "float" => Some(EffectKind::Float),
        "world" | "earth" | "blue" | "cold" | "ice" => Some(EffectKind::World),
        "fire" | "flame" | "flames" | "blaze" | "ignite" | "inferno" | "ember" | "embers" | "wildfire" => Some(EffectKind::Fire),
        "lightning" | "thunder" | "storm" | "electric" | "bolt" | "shock" | "voltage" | "spark" | "sparks" => Some(EffectKind::Lightning),
        "rain" | "raindrop" | "raindrops" | "drizzle" | "downpour" | "cry" | "crying" | "tear" | "tears" => Some(EffectKind::Rain),
        "snow" | "snowflake" | "snowflakes" | "winter" | "frost" | "frozen" | "freeze" | "chill" => Some(EffectKind::Snow),
        "moon" | "moonlight" | "lunar" | "crescent" | "midnight" | "eclipse" => Some(EffectKind::Moon),
        "neon" | "glitch" | "static" | "cyber" | "laser" | "pulse" | "synth" | "echo" => Some(EffectKind::Glitch),
        "blood" | "crimson" | "bleed" | "bleeding" | "scar" | "scars" | "venom" | "poison" => Some(EffectKind::Crimson),
        "crown" | "king" | "queen" | "throne" | "royal" | "diamond" | "diamonds" => Some(EffectKind::Crown),
        _ => None,
    }
}

/// Returns `true` when lyric language metadata is absent or English (`"en"`, `"en-US"`, etc.).
/// When a source explicitly tags a non-English language (e.g. `"ja"`, `"fr"`), skip matching.
pub fn language_allows_english(language: Option<&str>) -> bool {
    match language.map(str::trim).filter(|s| !s.is_empty()) {
        None => true,
        Some(lang) => {
            let lower = lang.to_ascii_lowercase();
            lower == "en" || lower.starts_with("en-") || lower.starts_with("en_")
        }
    }
}

/// Picks at most one effect for a line by fixed priority, returning the winning effect and
/// the indices of all words matching that effect (words of other kinds are ignored).
pub fn select_line_effect(words: &[&str]) -> Option<(EffectKind, Vec<usize>)> {
    let mut best: Option<EffectKind> = None;
    let mut classified: Vec<Option<EffectKind>> = Vec::with_capacity(words.len());
    for &w in words {
        let kind = classify_word(w);
        if let Some(k) = kind
            && best.is_none_or(|b| k.priority() > b.priority())
        {
            best = Some(k);
        }
        classified.push(kind);
    }
    let chosen = best?;
    let indices = classified.iter().enumerate().filter_map(|(i, k)| (*k == Some(chosen)).then_some(i)).collect();
    Some((chosen, indices))
}

/// Tracks line-count and song-time cooldown between effect lines.
#[derive(Clone, Copy, Debug)]
pub struct Cooldown {
    lines_since: usize,
    last_song_t: Option<f64>,
}

impl Default for Cooldown {
    fn default() -> Self {
        Self { lines_since: COOLDOWN_LINES, last_song_t: None }
    }
}

impl Cooldown {
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    /// Evaluates whether a newly active lyric line with `candidate` effect may trigger.
    /// Updates internal counters accordingly.
    pub fn decide(&mut self, candidate: Option<EffectKind>, song_t: f64, bypass: bool) -> Option<EffectKind> {
        let ready = bypass || (self.lines_since >= COOLDOWN_LINES && self.last_song_t.is_none_or(|prev| song_t - prev >= COOLDOWN_SECS));
        if ready && let Some(kind) = candidate {
            self.lines_since = 0;
            self.last_song_t = Some(song_t);
            Some(kind)
        } else {
            self.lines_since = self.lines_since.saturating_add(1);
            None
        }
    }
}

/// Result of computing a mid-line split gap for a single visual row.
#[derive(Clone, Debug, PartialEq)]
pub struct SplitGapPlan {
    /// Index of the first word shifted right (`None` if no split).
    pub split_index: Option<usize>,
    /// Opened gap width in points (`0.0` when skipped).
    pub gap_width: f32,
    /// Per-word horizontal offset (`0.0` before gap, `gap_width` from `split_index` onward).
    pub offsets: Vec<f32>,
    /// Center X of the opened gap relative to the row's left edge (`0.0` when skipped).
    pub gap_center_x: f32,
}

/// Computes the split-gap layout for a row of words.
///
/// Chooses the word boundary nearest the row's own horizontal midpoint. If the row plus
/// `desired_gap` exceeds `bar_width`, the gap shrinks down to `min_gap`; if even `min_gap`
/// does not fit, the split is skipped (offsets stay zero).
pub fn plan_split_gap(word_widths: &[f32], space_w: f32, bar_width: f32, desired_gap: f32, min_gap: f32) -> SplitGapPlan {
    let n = word_widths.len();
    let empty = || SplitGapPlan { split_index: None, gap_width: 0.0, offsets: vec![0.0; n], gap_center_x: 0.0 };
    if n < 2 || desired_gap <= 0.0 || bar_width <= 0.0 {
        return empty();
    }
    let space = space_w.max(0.0);
    let mut right_edges = Vec::with_capacity(n);
    let mut cursor = 0.0f32;
    for (i, &w) in word_widths.iter().enumerate() {
        if i > 0 {
            cursor += space;
        }
        cursor += w.max(0.0);
        right_edges.push(cursor);
    }
    let total_w = cursor;
    let avail = (bar_width - total_w).max(0.0);
    let min_g = min_gap.max(0.0).min(desired_gap);
    let gap_width = if avail >= desired_gap {
        desired_gap
    } else if avail >= min_g && min_g > 0.0 {
        avail
    } else {
        return empty();
    };

    let midpoint = total_w * 0.5;
    let mut best_idx = 1usize;
    let mut best_dist = f32::INFINITY;
    for i in 1..n {
        let boundary_x = right_edges[i - 1] + space * 0.5;
        let dist = (boundary_x - midpoint).abs();
        if dist < best_dist - 1e-4 {
            best_dist = dist;
            best_idx = i;
        }
    }
    let mut offsets = vec![0.0; n];
    for off in &mut offsets[best_idx..] {
        *off = gap_width;
    }
    let gap_center_x = right_edges[best_idx - 1] + (space + gap_width) * 0.5;
    SplitGapPlan { split_index: Some(best_idx), gap_width, offsets, gap_center_x }
}

/// Visual shape of a pooled particle.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ParticleShape {
    Dot,
    Sparkle4,
    Heart,
    Dust,
    Raindrop,
    Droplet,
}

/// One live particle inside [`ParticlePool`].
#[derive(Clone, Copy, Debug)]
pub struct Particle {
    pub pos: Pos2,
    pub vel: Vec2,
    pub accel: Vec2,
    pub age: f32,
    pub life: f32,
    pub size: f32,
    pub color: Color32,
    pub shape: ParticleShape,
    pub phase: f32,
    pub twinkle: f32,
    pub sway: f32,
}

/// Fixed-capacity particle pool (`MAX_PARTICLES`) with zero per-frame allocations.
#[derive(Clone, Debug)]
pub struct ParticlePool {
    items: Vec<Particle>,
    rng: u64,
}

impl Default for ParticlePool {
    fn default() -> Self {
        Self { items: Vec::with_capacity(MAX_PARTICLES), rng: 0x9E37_79B9_7F4A_7C15 }
    }
}

impl ParticlePool {
    pub fn len(&self) -> usize {
        self.items.len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub fn clear(&mut self) {
        self.items.clear();
    }

    pub fn items(&self) -> &[Particle] {
        &self.items
    }

    /// Attempts to add a particle; silently drops if at [`MAX_PARTICLES`] cap.
    pub fn spawn(&mut self, p: Particle) -> bool {
        if self.items.len() >= MAX_PARTICLES {
            return false;
        }
        self.items.push(p);
        true
    }

    /// Advances particles by `dt` seconds. When `playing` is false, positions freeze and
    /// particles fade cleanly out over ~0.35 s with no new movement.
    pub fn step(&mut self, dt: f32, playing: bool) {
        let dt = dt.clamp(0.0, 0.05);
        if dt <= 0.0 || self.items.is_empty() {
            return;
        }
        let mut i = 0;
        while i < self.items.len() {
            let p = &mut self.items[i];
            if playing {
                p.age += dt;
                p.vel += p.accel * dt;
                p.pos += p.vel * dt;
                if p.sway != 0.0 {
                    p.pos.x += (p.age * 3.2 + p.phase).sin() * p.sway * dt;
                }
            } else {
                // Freeze position and fade cleanly away while paused.
                p.age += dt * (p.life / 0.35).max(1.0);
            }
            if p.age >= p.life {
                self.items.swap_remove(i);
            } else {
                i += 1;
            }
        }
    }

    fn next_f32(&mut self) -> f32 {
        // xorshift64*
        let mut x = self.rng;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.rng = x;
        let bits = x.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 40;
        (bits as f32) / ((1u32 << 24) as f32)
    }

    fn range(&mut self, lo: f32, hi: f32) -> f32 {
        lo + (hi - lo) * self.next_f32()
    }
}

/// One-shot trigger tracker for `(line_index, word_index)` pairs.
#[derive(Clone, Debug, Default)]
pub struct BurstGate {
    line: Option<usize>,
    fired: Vec<usize>,
}

impl BurstGate {
    pub fn reset(&mut self) {
        self.line = None;
        self.fired.clear();
    }

    /// Prepares the gate for `line_index`. Clears previous line entries when the line changes.
    pub fn enter_line(&mut self, line_index: usize) {
        if self.line != Some(line_index) {
            self.line = Some(line_index);
            self.fired.clear();
        }
    }

    /// Marks words already passed by a seek so they never fire retroactive bursts.
    pub fn mark_skipped(&mut self, line_index: usize, skipped_words: impl IntoIterator<Item = usize>) {
        self.enter_line(line_index);
        for w in skipped_words {
            if !self.fired.contains(&w) {
                self.fired.push(w);
            }
        }
    }

    /// Returns `true` at most once per `(line_index, word_index)` until reset.
    pub fn try_fire(&mut self, line_index: usize, word_index: usize) -> bool {
        self.enter_line(line_index);
        if self.fired.contains(&word_index) {
            return false;
        }
        self.fired.push(word_index);
        true
    }
}

/// Per-word visual overrides consumed by `karaoke.rs`'s `word_glyphs` and `paint_words`.
#[derive(Clone, Copy, Debug, Default)]
pub struct WordOverride {
    /// Horizontal offset from the active split gap (px, content coordinates).
    pub gap_dx: f32,
    /// Vertical lift above baseline (negative moves up, px, content coordinates).
    pub lift_y: f32,
    /// Additional horizontal separation per letter relative to word center (px).
    pub letter_spread: f32,
    /// Gentle downward letter drift for Disintegrate (px).
    pub letter_drop: f32,
    /// Horizontal shear tangent (`dx / dy`) for italicizing `"rush"`.
    pub skew_tan: f32,
    /// Leftward motion smear intensity `0..1` for `"rush"`.
    pub smear_alpha: f32,
    /// Horizontal RGB-split offset (px) for Glitch chromatic copies behind the lit word.
    pub rgb_split: f32,
    /// Replacement lit color for the word (None = keep theme color).
    pub lit_color: Option<Color32>,
    /// Optional bottom gradient color for vertical gradient words (Float).
    pub grad_bottom: Option<Color32>,
    /// Alpha multiplier applied to lit & dim text (e.g. Disintegrate softening).
    pub alpha_mul: f32,
    /// Blend toward muted gray on unsung/dim layer (Disintegrate).
    pub gray_mix: f32,
    /// Effect-colored Gaussian glow: `(color, radius_px, alpha, cache_tag)`.
    pub glow: Option<(Color32, f32, f32, u32)>,
}

impl WordOverride {
    fn plain_offset(gap_dx: f32) -> Self {
        Self { gap_dx, alpha_mul: 1.0, ..Default::default() }
    }
}

/// Input descriptor for one logical word group on the active visual row.
pub struct RowGroup<'a> {
    /// Concatenated text of the group's tokens.
    pub text: &'a str,
    /// First token index in `block.words`.
    pub first_word: usize,
    /// Exclusive end token index in `block.words`.
    pub end_word: usize,
    /// Group start time (seconds).
    pub start: f64,
    /// Group duration (seconds).
    pub dur: f64,
    /// Whether this group is line-synced (no per-word timing).
    pub line_synced: bool,
    /// Left X coordinate in block content space.
    pub left: f32,
    /// Width in block content space.
    pub width: f32,
}

#[derive(Clone, Debug)]
struct ActiveLineFx {
    line_index: usize,
    kind: EffectKind,
    line_synced: bool,
    /// Matched logical group indices within the active row.
    matched_groups: Vec<usize>,
    /// Which matched group indices correspond to `"rush"` (Wave effect).
    rush_groups: Vec<usize>,
    /// Mapping from token index (`block.words` index) -> row group index.
    word_to_group: Vec<Option<usize>>,
    /// Per-group start & dur for timing calculations.
    group_times: Vec<(f64, f64)>,
    /// Per-group character counts (for capping Disintegrate spread).
    group_chars: Vec<usize>,
    /// Split-gap plan for this row (only populated for Sun/Heart/World).
    gap_plan: SplitGapPlan,
    /// Screen-space bounding boxes of matched groups captured during `paint_words`.
    keyword_rects: Vec<Option<Rect>>,
    /// First time (song time) any matched keyword in this line became sung.
    ignited_at: Option<f64>,
    /// Cached row geometry captured during `paint_words` (left, right, baseline_y, row_top, row_bottom).
    row_bounds: Option<(f32, f32, f32, f32, f32)>,
    /// Screen-space center of the opened split gap captured during `paint_words`.
    gap_screen_center: Option<Pos2>,
}

/// Per-`karaoke::View` reactive effects runtime state.
#[derive(Default)]
pub struct State {
    cooldown: Cooldown,
    gate: BurstGate,
    particles: ParticlePool,
    active: Option<ActiveLineFx>,
    /// Last scanned `(line_index, row_key)` so we classify each active line/row once.
    scanned: Option<(usize, i32)>,
    /// Current eased split-gap progress `0.0..=1.0`.
    gap_eased: f32,
    /// Current eased scrim visibility `0.0..=1.0`.
    scrim_alpha: f32,
    /// Last active effect hue for scrim fade-out tail.
    scrim_hue: Color32,
    /// Eased motif ignition `0.0..=1.0` (ignites when the first keyword is sung).
    motif_ignite: f32,
    /// Running phase clock (seconds, advances only while playing & motion enabled).
    phase: f32,
    /// Latest song time passed to `tick`, used by short-window foreground accents (Lightning).
    last_song_t: f64,
    /// Wall clock of the last `tick` for `dt` calculation.
    last_wall: f64,
    /// Set on `on_seek`; consumed on the next active-line evaluation to suppress retroactive bursts.
    pending_seek_t: Option<f64>,
    /// Whether playback was active this frame.
    playing: bool,
    /// Whether `theme::anim_off()` was active this frame.
    reduced_motion: bool,
    /// Debug preview bypasses cooldown.
    bypass_cooldown: bool,
    /// Ambient star/wave respawn accumulator.
    ambient_accum: f32,
    /// Screen-space row baseline Y from last paint, for foreground overlays.
    last_bar_rect: Option<Rect>,
    /// Pending one-shot bursts queued during `tick` and spawned once screen rects are known.
    pending_bursts: Vec<usize>,
}

impl State {
    /// Clears all visual state immediately on track change.
    pub fn on_track_change(&mut self) {
        self.cooldown.reset();
        self.gate.reset();
        self.particles.clear();
        self.active = None;
        self.scanned = None;
        self.gap_eased = 0.0;
        self.scrim_alpha = 0.0;
        self.motif_ignite = 0.0;
        self.pending_seek_t = None;
        self.pending_bursts.clear();
        self.ambient_accum = 0.0;
    }

    /// Snaps the gap closed, clears all particles, resets one-shot gating, and records
    /// `song_t` so words skipped over by the seek will not trigger bursts.
    pub fn on_seek(&mut self, song_t: f64) {
        self.cooldown.reset();
        self.gate.reset();
        self.particles.clear();
        self.active = None;
        self.scanned = None;
        self.gap_eased = 0.0;
        self.scrim_alpha = 0.0;
        self.motif_ignite = 0.0;
        self.pending_seek_t = Some(song_t);
        self.pending_bursts.clear();
        self.ambient_accum = 0.0;
    }

    /// Enables or disables cooldown bypass (used only by the debug preview).
    #[cfg(debug_assertions)]
    pub fn set_bypass_cooldown(&mut self, bypass: bool) {
        self.bypass_cooldown = bypass;
    }

    /// True whenever particles, gap transitions, scrim transitions, or an active effect
    /// animation needs another frame. Returns `false` when inert or under `anim_off`.
    pub fn is_animating(&self) -> bool {
        if self.reduced_motion {
            return false;
        }
        if !self.particles.is_empty() {
            return true;
        }
        let target_gap = self.target_gap_open();
        if (self.gap_eased - target_gap).abs() > 0.005 {
            return true;
        }
        let target_scrim = if self.active.is_some() { 1.0 } else { 0.0 };
        if (self.scrim_alpha - target_scrim).abs() > 0.005 {
            return true;
        }
        if self.playing && self.active.is_some() {
            return true;
        }
        false
    }

    fn target_gap_open(&self) -> f32 {
        match &self.active {
            Some(a) if a.gap_plan.split_index.is_some() => 1.0,
            _ => 0.0,
        }
    }

    /// Updates state for the current frame. Call once per frame from `View::show` when
    /// `self.effects && cfg.single_line`.
    #[allow(clippy::too_many_arguments)]
    pub fn tick(
        &mut self,
        now: f64,
        song_t: f64,
        playing: bool,
        reduced_motion: bool,
        language: Option<&str>,
        active_line: Option<(usize, i32, usize, &[RowGroup<'_>], f32)>,
        is_instrumental: bool,
    ) {
        let dt = if self.last_wall == 0.0 { 0.0 } else { ((now - self.last_wall) as f32).clamp(0.0, 0.05) };
        self.last_wall = now;
        self.last_song_t = song_t;
        self.playing = playing;
        self.reduced_motion = reduced_motion;

        if reduced_motion {
            self.particles.clear();
            self.pending_bursts.clear();
        } else {
            self.particles.step(dt, playing);
            if playing {
                self.phase = (self.phase + dt) % std::f32::consts::TAU.mul_add(16.0, 0.0);
            }
        }

        let lang_ok = language_allows_english(language);
        match active_line {
            Some((line_idx, row_key, total_words, groups, bar_width)) if !is_instrumental && lang_ok => {
                if self.scanned != Some((line_idx, row_key)) {
                    let prev_line = self.scanned.map(|(l, _)| l);
                    self.scanned = Some((line_idx, row_key));
                    self.activate_row(line_idx, total_words, groups, bar_width, song_t, prev_line != Some(line_idx));
                }
            }
            _ => {
                self.active = None;
                self.scanned = None;
                self.pending_seek_t = None;
            }
        }

        // Advance eased scrim, split-gap, and motif ignition.
        let target_scrim = if self.active.is_some() { 1.0 } else { 0.0 };
        let target_gap = self.target_gap_open();
        if reduced_motion {
            self.scrim_alpha = target_scrim;
            self.gap_eased = target_gap;
        } else {
            let scrim_rate = if target_scrim > self.scrim_alpha { 1.0 / 0.28 } else { 1.0 / 0.24 };
            self.scrim_alpha = move_toward(self.scrim_alpha, target_scrim, dt * scrim_rate);
            let gap_rate = if target_gap > self.gap_eased { 1.0 / 0.34 } else { 1.0 / 0.22 };
            self.gap_eased = move_toward(self.gap_eased, target_gap, dt * gap_rate);
        }

        // Evaluate keyword triggers and ignition for the active effect line.
        if let Some(active) = &mut self.active {
            let mut any_sung = false;
            for &gi in &active.matched_groups {
                let (w_start, _) = active.group_times[gi];
                let sung = active.line_synced || song_t >= w_start;
                if sung {
                    any_sung = true;
                    if active.ignited_at.is_none() {
                        active.ignited_at = Some(song_t);
                    }
                    if playing && !reduced_motion && self.gate.try_fire(active.line_index, gi) {
                        self.pending_bursts.push(gi);
                    }
                }
            }
            let target_ignite = if any_sung { 1.0 } else { 0.0 };
            if reduced_motion {
                self.motif_ignite = target_ignite;
            } else {
                let rate = if target_ignite > self.motif_ignite { 1.0 / 0.22 } else { 1.0 / 0.20 };
                self.motif_ignite = move_toward(self.motif_ignite, target_ignite, dt * rate);
            }
            if playing && !reduced_motion && any_sung {
                self.ambient_accum += dt;
            }
        } else {
            self.motif_ignite = if reduced_motion { 0.0 } else { move_toward(self.motif_ignite, 0.0, dt * 5.0) };
            self.ambient_accum = 0.0;
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn activate_row(
        &mut self,
        line_idx: usize,
        total_words: usize,
        groups: &[RowGroup<'_>],
        bar_width: f32,
        song_t: f64,
        is_new_line: bool,
    ) {
        let seek_t = self.pending_seek_t.take();
        let texts: Vec<&str> = groups.iter().map(|g| g.text).collect();
        let selected = select_line_effect(&texts);

        let chosen = if is_new_line {
            let cand = selected.as_ref().map(|(k, _)| *k);
            self.cooldown.decide(cand, song_t, self.bypass_cooldown)
        } else {
            // Wrapped to a subsequent row of the same line: keep active effect only if
            // this row also contains keywords of the already-chosen kind.
            self.active.as_ref().map(|a| a.kind).filter(|k| selected.as_ref().is_some_and(|(sk, _)| sk == k))
        };

        let Some(kind) = chosen else {
            self.active = None;
            return;
        };
        let matched_groups = match selected {
            Some((k, idxs)) if k == kind => idxs,
            _ => {
                self.active = None;
                return;
            }
        };

        let rush_groups: Vec<usize> = if kind == EffectKind::Wave {
            matched_groups.iter().copied().filter(|&gi| normalize_word(groups[gi].text) == "rush").collect()
        } else {
            Vec::new()
        };

        let line_synced = groups.iter().all(|g| g.line_synced);
        let mut word_to_group = vec![None; total_words];
        let mut group_times = Vec::with_capacity(groups.len());
        let mut group_chars = Vec::with_capacity(groups.len());
        for (gi, g) in groups.iter().enumerate() {
            for slot in word_to_group.iter_mut().take(g.end_word.min(total_words)).skip(g.first_word) {
                *slot = Some(gi);
            }
            group_times.push((g.start, g.dur));
            group_chars.push(g.text.chars().count().max(1));
        }

        // Compute split gap only for Sun / Heart / World.
        let gap_plan = if kind.uses_split_gap() {
            let widths: Vec<f32> = groups.iter().map(|g| g.width).collect();
            let space_w = estimate_space_width(groups);
            plan_split_gap(&widths, space_w, bar_width, GAP_DESIRED, GAP_MIN)
        } else {
            SplitGapPlan { split_index: None, gap_width: 0.0, offsets: vec![0.0; groups.len()], gap_center_x: 0.0 }
        };

        // If we just landed here via seek, suppress retroactive bursts for skipped words.
        if let Some(st) = seek_t {
            let skipped = groups.iter().enumerate().filter(|(_, g)| !g.line_synced && g.start < st).map(|(gi, _)| gi);
            self.gate.mark_skipped(line_idx, skipped);
        } else {
            self.gate.enter_line(line_idx);
        }

        self.scrim_hue = kind.scrim_hue();
        self.motif_ignite = 0.0;
        self.ambient_accum = 0.0;
        // Snap gap back to 0 when transitioning onto a fresh split line so it eases open cleanly.
        if is_new_line {
            self.gap_eased = 0.0;
        }
        self.active = Some(ActiveLineFx {
            line_index: line_idx,
            kind,
            line_synced,
            matched_groups,
            rush_groups,
            word_to_group,
            group_times,
            group_chars,
            gap_plan,
            keyword_rects: vec![None; groups.len()],
            ignited_at: None,
            row_bounds: None,
            gap_screen_center: None,
        });
    }

    /// Computes the per-word visual override for token index `word_idx` on the active line.
    /// Returns `None` if no effect is active on this line.
    pub fn word_override(&self, word_idx: usize, song_t: f64) -> Option<WordOverride> {
        let active = self.active.as_ref()?;
        let gi = active.word_to_group.get(word_idx).copied().flatten()?;
        let gap_scale = ease_out_cubic(self.gap_eased);
        let gap_dx = active.gap_plan.offsets.get(gi).copied().unwrap_or(0.0) * gap_scale;

        if !active.matched_groups.contains(&gi) {
            return if gap_dx.abs() > 1e-3 { Some(WordOverride::plain_offset(gap_dx)) } else { None };
        }

        let (w_start, w_dur) = active.group_times[gi];
        let sung = active.line_synced || song_t >= w_start;
        if !sung {
            return if gap_dx.abs() > 1e-3 { Some(WordOverride::plain_offset(gap_dx)) } else { None };
        }

        let elapsed = if active.line_synced { 0.4 } else { (song_t - w_start).max(0.0) as f32 };
        let is_first_kw = active.matched_groups.first() == Some(&gi);
        let tag = active.kind.glow_tag();

        match active.kind {
            EffectKind::Sun => {
                let tint = if is_first_kw { Color32::from_rgb(255, 198, 88) } else { Color32::from_rgb(255, 224, 134) };
                let glow = Color32::from_rgb(255, 174, 52);
                Some(WordOverride {
                    gap_dx,
                    lit_color: Some(tint),
                    alpha_mul: 1.0,
                    glow: Some((glow, 7.5, 0.78, tag)),
                    ..Default::default()
                })
            }
            EffectKind::Wave => {
                let is_rush = active.rush_groups.contains(&gi);
                let tint = if is_rush { Color32::from_rgb(208, 248, 255) } else { Color32::from_rgb(108, 238, 246) };
                let glow = Color32::from_rgb(64, 214, 236);
                Some(WordOverride {
                    gap_dx,
                    skew_tan: if is_rush { RUSH_SKEW_TAN } else { 0.0 },
                    smear_alpha: if is_rush && !self.reduced_motion { 1.0 } else { 0.0 },
                    lit_color: Some(tint),
                    alpha_mul: 1.0,
                    glow: Some((glow, 7.0, 0.72, tag)),
                    ..Default::default()
                })
            }
            EffectKind::Stars => {
                let shimmer = if self.reduced_motion { 1.0 } else { 0.88 + 0.12 * (self.phase * 5.2 + gi as f32 * 1.3).sin() };
                let tint = theme::lerp_color(Color32::from_rgb(255, 228, 146), Color32::from_rgb(255, 248, 214), (shimmer - 0.88) / 0.12);
                let glow = Color32::from_rgb(255, 220, 120);
                Some(WordOverride {
                    gap_dx,
                    lit_color: Some(tint),
                    alpha_mul: 1.0,
                    glow: Some((glow, 6.5, 0.65 * shimmer, tag)),
                    ..Default::default()
                })
            }
            EffectKind::Heart => {
                let tint = Color32::from_rgb(255, 118, 168);
                let glow = Color32::from_rgb(255, 84, 148);
                Some(WordOverride {
                    gap_dx,
                    lit_color: Some(tint),
                    alpha_mul: 1.0,
                    glow: Some((glow, 7.5, 0.76, tag)),
                    ..Default::default()
                })
            }
            EffectKind::Disintegrate => {
                let dur = (w_dur as f32).clamp(0.45, 1.3);
                let p = if self.reduced_motion { 0.65 } else { ease_out_cubic((elapsed / dur).clamp(0.0, 1.0)) };
                let chars = active.group_chars[gi].saturating_sub(1).max(1) as f32;
                let max_step = (DISINTEGRATE_MAX_TOTAL_SPREAD_PX / chars).min(DISINTEGRATE_MAX_STEP_PX);
                let spread = if self.reduced_motion { 0.0 } else { p * max_step };
                let drop = if self.reduced_motion { 0.0 } else { p * 1.4 };
                let gray = Color32::from_rgb(174, 180, 192);
                Some(WordOverride {
                    gap_dx,
                    letter_spread: spread,
                    letter_drop: drop,
                    lit_color: Some(theme::lerp_color(Color32::WHITE, gray, p * 0.88)),
                    alpha_mul: 1.0 - 0.40 * p,
                    gray_mix: p * 0.85,
                    glow: None,
                    ..Default::default()
                })
            }
            EffectKind::Float => {
                let rise = if self.reduced_motion { 1.0 } else { ease_out_cubic((elapsed / 0.36).clamp(0.0, 1.0)) };
                let bob = if self.reduced_motion { 0.0 } else { (self.phase * 2.4 + gi as f32).sin() * 0.55 * rise };
                let lift_y = -(5.2 * rise) + bob;
                Some(WordOverride {
                    gap_dx,
                    lift_y,
                    lit_color: Some(Color32::from_rgb(255, 248, 252)),
                    grad_bottom: Some(Color32::from_rgb(255, 162, 206)),
                    alpha_mul: 1.0,
                    glow: Some((Color32::from_rgb(255, 174, 214), 5.5, 0.55, tag)),
                    ..Default::default()
                })
            }
            EffectKind::World => {
                let tint = Color32::from_rgb(122, 206, 255);
                let glow = Color32::from_rgb(76, 176, 255);
                Some(WordOverride {
                    gap_dx,
                    lit_color: Some(tint),
                    alpha_mul: 1.0,
                    glow: Some((glow, 8.0, 0.80, tag)),
                    ..Default::default()
                })
            }
            EffectKind::Fire => {
                let flicker = if self.reduced_motion { 1.0 } else { 0.90 + 0.10 * (self.phase * 11.0 + gi as f32 * 1.7).sin() };
                Some(WordOverride {
                    gap_dx,
                    lit_color: Some(Color32::from_rgb(255, 236, 112)),
                    grad_bottom: Some(Color32::from_rgb(255, 114, 32)),
                    alpha_mul: 1.0,
                    glow: Some((Color32::from_rgb(255, 108, 24), 7.5, 0.78 * flicker, tag)),
                    ..Default::default()
                })
            }
            EffectKind::Lightning => {
                let flash = if self.reduced_motion { 0.0 } else { (1.0 - elapsed / 0.28).clamp(0.0, 1.0) };
                let (jx, jy) = if !self.reduced_motion && elapsed < 0.24 {
                    let env = 1.0 - elapsed / 0.24;
                    let step = (elapsed * 48.0).floor();
                    let sx = ((step * 12.9898 + gi as f32 * 7.13).sin() * 43_758.547).fract() * 2.0 - 1.0;
                    let sy = ((step * 78.233 + gi as f32 * 3.91).sin() * 19_283.123).fract() * 2.0 - 1.0;
                    (sx * 1.35 * env, sy * 0.85 * env)
                } else {
                    (0.0, 0.0)
                };
                let tint = theme::lerp_color(Color32::from_rgb(156, 236, 255), Color32::from_rgb(240, 252, 255), flash);
                let glow = Color32::from_rgb(96, 214, 255);
                Some(WordOverride {
                    gap_dx: gap_dx + jx,
                    lift_y: jy,
                    lit_color: Some(tint),
                    alpha_mul: 1.0,
                    glow: Some((glow, 7.0 + 2.0 * flash, 0.72 + 0.18 * flash, tag)),
                    ..Default::default()
                })
            }
            EffectKind::Rain => {
                let tint = Color32::from_rgb(144, 190, 226);
                let glow = Color32::from_rgb(96, 152, 204);
                Some(WordOverride {
                    gap_dx,
                    lit_color: Some(tint),
                    alpha_mul: 1.0,
                    glow: Some((glow, 6.5, 0.64, tag)),
                    ..Default::default()
                })
            }
            EffectKind::Snow => {
                let tint = Color32::from_rgb(224, 244, 255);
                let glow = Color32::from_rgb(168, 218, 255);
                Some(WordOverride {
                    gap_dx,
                    lit_color: Some(tint),
                    alpha_mul: 1.0,
                    glow: Some((glow, 7.0, 0.68, tag)),
                    ..Default::default()
                })
            }
            EffectKind::Moon => {
                let tint = Color32::from_rgb(228, 224, 255);
                let glow = Color32::from_rgb(174, 166, 248);
                Some(WordOverride {
                    gap_dx,
                    lit_color: Some(tint),
                    alpha_mul: 1.0,
                    glow: Some((glow, 7.5, 0.74, tag)),
                    ..Default::default()
                })
            }
            EffectKind::Glitch => {
                let trigger_pulse = if !self.reduced_motion && elapsed < 0.26 { 1.0 - elapsed / 0.26 } else { 0.0 };
                let flicker_dx = if trigger_pulse > 0.0 {
                    let step = (elapsed * 42.0).floor();
                    let s = ((step * 31.7 + gi as f32 * 5.3).sin() * 9123.7).fract();
                    if s > 0.66 { 1.6 * trigger_pulse } else if s < 0.33 { -1.6 * trigger_pulse } else { 0.0 }
                } else {
                    0.0
                };
                let split = if self.reduced_motion { 1.4 } else { 1.5 + 0.9 * trigger_pulse };
                Some(WordOverride {
                    gap_dx: gap_dx + flicker_dx,
                    rgb_split: split,
                    lit_color: Some(Color32::from_rgb(236, 252, 255)),
                    alpha_mul: 1.0,
                    glow: Some((Color32::from_rgb(168, 92, 255), 6.5, 0.64, tag)),
                    ..Default::default()
                })
            }
            EffectKind::Crimson => {
                let tint = Color32::from_rgb(226, 52, 76);
                let glow = Color32::from_rgb(168, 18, 38);
                Some(WordOverride {
                    gap_dx,
                    lit_color: Some(tint),
                    alpha_mul: 1.0,
                    glow: Some((glow, 7.5, 0.78, tag)),
                    ..Default::default()
                })
            }
            EffectKind::Crown => {
                let glint = if self.reduced_motion { 1.0 } else { 0.90 + 0.10 * (self.phase * 4.2 + gi as f32).sin() };
                let tint = theme::lerp_color(Color32::from_rgb(244, 214, 134), Color32::from_rgb(255, 244, 204), (glint - 0.90) / 0.10);
                let glow = Color32::from_rgb(236, 192, 86);
                Some(WordOverride {
                    gap_dx,
                    lit_color: Some(tint),
                    alpha_mul: 1.0,
                    glow: Some((glow, 7.2, 0.74 * glint, tag)),
                    ..Default::default()
                })
            }
        }
    }

    /// Resets per-frame screen geometry before `paint_words` runs.
    pub fn begin_paint(&mut self) {
        if let Some(active) = &mut self.active {
            active.keyword_rects.fill(None);
            active.row_bounds = None;
            active.gap_screen_center = None;
        }
    }

    /// Records a rendered token's screen rect during `paint_words`.
    pub fn record_word_rect(&mut self, word_idx: usize, screen_rect: Rect) {
        let Some(active) = &mut self.active else { return };
        let Some(gi) = active.word_to_group.get(word_idx).copied().flatten() else { return };
        active.row_bounds = Some(match active.row_bounds {
            None => (screen_rect.left(), screen_rect.right(), screen_rect.bottom(), screen_rect.top(), screen_rect.bottom()),
            Some((l, r, base, top, bot)) => (l.min(screen_rect.left()), r.max(screen_rect.right()), base.max(screen_rect.bottom()), top.min(screen_rect.top()), bot.max(screen_rect.bottom())),
        });
        if active.matched_groups.contains(&gi) {
            active.keyword_rects[gi] = Some(match active.keyword_rects[gi] {
                None => screen_rect,
                Some(prev) => prev.union(screen_rect),
            });
        }
    }

    /// Records the gap center position in screen space from `paint_words`.
    pub fn record_gap_center(&mut self, content_to_screen: impl Fn(Pos2) -> Pos2, row_center_y: f32) {
        let Some(active) = &mut self.active else { return };
        if active.gap_plan.split_index.is_some() {
            let gx = active.gap_plan.gap_center_x;
            active.gap_screen_center = Some(content_to_screen(pos2(gx, row_center_y)));
        }
    }

    /// Paints the subtle feathered readability scrim behind `bar` when an effect line is active.
    pub fn paint_scrim(&self, painter: &egui::Painter, bar: Rect) -> Shape {
        if self.scrim_alpha <= 0.004 {
            return Shape::Noop;
        }
        let a = ease_out_cubic(self.scrim_alpha);
        let base = theme::lerp_color(Color32::from_rgb(8, 10, 16), self.scrim_hue, 0.06);
        let mid = theme::with_alpha(base, 0.38 * a);
        let edge = Color32::TRANSPARENT;
        // Horizontally feathered 3-band strip (no pill border).
        let feather = (bar.width() * 0.08).clamp(12.0, 26.0);
        let xs = [bar.left(), bar.left() + feather, bar.right() - feather, bar.right()];
        let ys = [bar.top(), bar.top() + 4.0, bar.bottom() - 4.0, bar.bottom()];
        let mut mesh = Mesh::default();
        for (yi, &y) in ys.iter().enumerate() {
            let vy = if yi == 0 || yi == 3 { 0.0 } else { 1.0 };
            for (xi, &x) in xs.iter().enumerate() {
                let vx = if xi == 0 || xi == 3 { 0.0 } else { 1.0 };
                let c = if vx * vy > 0.0 { mid } else { edge };
                mesh.colored_vertex(pos2(x, y), c);
            }
        }
        for yi in 0..3u32 {
            for xi in 0..3u32 {
                let i0 = yi * 4 + xi;
                let i1 = i0 + 1;
                let i2 = i0 + 4;
                let i3 = i2 + 1;
                mesh.add_triangle(i0, i1, i3);
                mesh.add_triangle(i0, i3, i2);
            }
        }
        let _ = painter;
        Shape::mesh(mesh)
    }

    /// Spawns queued one-shot bursts & subtle ambient particles, then paints motifs,
    /// wave lines, speed lines, and particles on `painter` clipped to `fx_clip`.
    pub fn paint_foreground(&mut self, painter: &egui::Painter, bar: Rect, fx_clip: Rect) {
        self.last_bar_rect = Some(bar);
        let clipped = painter.with_clip_rect(fx_clip.intersect(painter.clip_rect()));

        // Drain queued one-shot bursts now that keyword screen rects are known.
        if !self.pending_bursts.is_empty() {
            let bursts = std::mem::take(&mut self.pending_bursts);
            for gi in bursts {
                self.spawn_burst(gi, bar);
            }
        }

        // Gentle ambient particle top-up while an effect line is singing (capped by MAX_PARTICLES).
        if self.playing && !self.reduced_motion && self.ambient_accum >= 0.16 {
            self.ambient_accum -= 0.16;
            self.spawn_ambient(bar, fx_clip);
        }

        // Paint effect-specific foreground motifs & lines.
        if let Some(active) = &self.active {
            let ignite = ease_out_cubic(self.motif_ignite);
            let gap_open = ease_out_cubic(self.gap_eased);
            let phase = self.phase;
            let reduced = self.reduced_motion;
            match active.kind {
                EffectKind::Sun => {
                    if let Some(c) = active.gap_screen_center
                        && gap_open > 0.05
                    {
                        paint_sun_motif(&clipped, c, gap_open, ignite, phase, reduced);
                    }
                }
                EffectKind::Heart => {
                    if let Some(c) = active.gap_screen_center
                        && gap_open > 0.05
                    {
                        paint_heart_motif(&clipped, c, gap_open, ignite, phase, reduced);
                    }
                }
                EffectKind::World => {
                    if let Some(c) = active.gap_screen_center
                        && gap_open > 0.05
                    {
                        paint_world_motif(&clipped, c, gap_open, ignite, phase, reduced);
                    }
                }
                EffectKind::Moon => {
                    if let Some(c) = active.gap_screen_center
                        && gap_open > 0.05
                    {
                        paint_moon_motif(&clipped, c, gap_open, ignite, phase, reduced);
                    }
                }
                EffectKind::Crown => {
                    if let Some(c) = active.gap_screen_center
                        && gap_open > 0.05
                    {
                        paint_crown_motif(&clipped, c, gap_open, ignite, phase, reduced);
                    }
                }
                EffectKind::Wave => {
                    if ignite > 0.01 {
                        let base_y = active.row_bounds.map_or(bar.bottom() - 4.0, |(_, _, b, _, _)| b + 2.5);
                        paint_wave_overlay(&clipped, bar, base_y, ignite, phase, reduced);
                    }
                }
                EffectKind::Lightning => {
                    for &gi in &active.matched_groups {
                        let Some(kw_rect) = active.keyword_rects.get(gi).copied().flatten() else { continue };
                        let (w_start, _) = active.group_times[gi];
                        let elapsed = if active.line_synced {
                            active.ignited_at.map_or(1.0, |t0| (self.last_song_t - t0).max(0.0) as f32)
                        } else if self.last_song_t >= w_start {
                            (self.last_song_t - w_start) as f32
                        } else {
                            continue;
                        };
                        if elapsed <= 0.44 || reduced {
                            paint_lightning_arc(&clipped, kw_rect, fx_clip, elapsed, gi, reduced);
                        }
                    }
                }
                EffectKind::Stars
                | EffectKind::Disintegrate
                | EffectKind::Float
                | EffectKind::Fire
                | EffectKind::Rain
                | EffectKind::Snow
                | EffectKind::Glitch
                | EffectKind::Crimson => {}
            }
        }

        // Paint live particles with smooth fade near top/bottom clip edges.
        let fade_band = 6.0f32;
        for p in self.particles.items() {
            let life_t = (p.age / p.life.max(0.001)).clamp(0.0, 1.0);
            let env = if life_t < 0.15 { life_t / 0.15 } else { 1.0 - (life_t - 0.15) / 0.85 };
            let twinkle = if p.twinkle > 0.0 {
                let s = (p.age * p.twinkle + p.phase).sin();
                0.35 + 0.65 * s * s
            } else {
                1.0
            };
            let top_fade = ((p.pos.y - fx_clip.top()) / fade_band).clamp(0.0, 1.0);
            let bot_fade = ((fx_clip.bottom() - p.pos.y) / fade_band).clamp(0.0, 1.0);
            let alpha = (env * twinkle * top_fade * bot_fade).clamp(0.0, 1.0);
            if alpha <= 0.01 {
                continue;
            }
            let col = p.color.gamma_multiply(alpha);
            match p.shape {
                ParticleShape::Dot => {
                    clipped.circle_filled(p.pos, p.size, col);
                }
                ParticleShape::Dust => {
                    clipped.circle_filled(p.pos, p.size * 1.4, col.gamma_multiply(0.28));
                    clipped.circle_filled(p.pos, p.size, col);
                }
                ParticleShape::Sparkle4 => {
                    paint_four_point_star(&clipped, p.pos, p.size, col);
                }
                ParticleShape::Heart => {
                    paint_mini_heart(&clipped, p.pos, p.size, col);
                }
                ParticleShape::Raindrop => {
                    let dir = p.vel.normalized();
                    let len = p.size.max(4.0);
                    clipped.line_segment([p.pos - dir * (len * 0.5), p.pos + dir * (len * 0.5)], Stroke::new(1.1, col));
                }
                ParticleShape::Droplet => {
                    paint_droplet(&clipped, p.pos, p.size, col);
                }
            }
        }
    }

    fn spawn_burst(&mut self, gi: usize, bar: Rect) {
        let Some(active) = &self.active else { return };
        let kind = active.kind;
        let kw_rect = active.keyword_rects.get(gi).copied().flatten().unwrap_or_else(|| Rect::from_center_size(bar.center(), vec2(48.0, 18.0)));
        let gap_c = active.gap_screen_center.unwrap_or_else(|| kw_rect.center());

        match kind {
            EffectKind::Sun => {
                for _ in 0..16 {
                    let ang = self.particles.range(0.0, std::f32::consts::TAU);
                    let spd = self.particles.range(10.0, 28.0);
                    let origin = if self.particles.next_f32() < 0.6 { gap_c } else { kw_rect.center() };
                    let p = Particle {
                        pos: origin + vec2(ang.cos(), ang.sin()) * self.particles.range(4.0, 12.0),
                        vel: vec2(ang.cos() * spd, ang.sin() * spd * 0.65 - 4.0),
                        accel: vec2(0.0, -3.0),
                        age: 0.0,
                        life: self.particles.range(0.7, 1.35),
                        size: self.particles.range(2.2, 4.4),
                        color: Color32::from_rgb(255, 224, 128),
                        shape: if self.particles.next_f32() < 0.55 { ParticleShape::Sparkle4 } else { ParticleShape::Dot },
                        phase: self.particles.range(0.0, std::f32::consts::TAU),
                        twinkle: 7.0,
                        sway: 0.0,
                    };
                    self.particles.spawn(p);
                }
            }
            EffectKind::Wave => {
                for _ in 0..14 {
                    let x = self.particles.range(kw_rect.left() - 12.0, kw_rect.right() + 16.0);
                    let y = kw_rect.bottom() + self.particles.range(-2.0, 4.0);
                    let p = Particle {
                        pos: pos2(x, y),
                        vel: vec2(self.particles.range(-10.0, 18.0), self.particles.range(4.0, 14.0)),
                        accel: vec2(0.0, 8.0),
                        age: 0.0,
                        life: self.particles.range(0.55, 1.05),
                        size: self.particles.range(1.1, 2.2),
                        color: Color32::from_rgb(156, 244, 255),
                        shape: ParticleShape::Dot,
                        phase: self.particles.range(0.0, std::f32::consts::TAU),
                        twinkle: 5.0,
                        sway: 0.0,
                    };
                    self.particles.spawn(p);
                }
            }
            EffectKind::Stars => {
                for _ in 0..20 {
                    let x = self.particles.range(bar.left() + 6.0, bar.right() - 28.0);
                    let y = self.particles.range(bar.top() - 5.0, bar.bottom() + 5.0);
                    let warm = self.particles.next_f32() < 0.55;
                    let color = if warm { Color32::from_rgb(255, 240, 184) } else { Color32::from_rgb(240, 246, 255) };
                    let p = Particle {
                        pos: pos2(x, y),
                        vel: vec2(self.particles.range(-3.0, 3.0), self.particles.range(-4.0, 2.0)),
                        accel: Vec2::ZERO,
                        age: 0.0,
                        life: self.particles.range(1.1, 2.1),
                        size: self.particles.range(2.6, 5.4),
                        color,
                        shape: ParticleShape::Sparkle4,
                        phase: self.particles.range(0.0, std::f32::consts::TAU),
                        twinkle: self.particles.range(4.5, 8.5),
                        sway: 0.0,
                    };
                    self.particles.spawn(p);
                }
            }
            EffectKind::Heart => {
                for i in 0..15 {
                    let from_gap = i % 3 != 0;
                    let origin = if from_gap { gap_c } else { kw_rect.center() };
                    let p = Particle {
                        pos: origin + vec2(self.particles.range(-12.0, 12.0), self.particles.range(-4.0, 4.0)),
                        vel: vec2(self.particles.range(-10.0, 10.0), self.particles.range(-24.0, -11.0)),
                        accel: vec2(0.0, -4.0),
                        age: 0.0,
                        life: self.particles.range(0.75, 1.35),
                        size: self.particles.range(2.6, 4.4),
                        color: Color32::from_rgb(255, 138, 184),
                        shape: if i % 2 == 0 { ParticleShape::Heart } else { ParticleShape::Dot },
                        phase: self.particles.range(0.0, std::f32::consts::TAU),
                        twinkle: 3.5,
                        sway: 0.0,
                    };
                    self.particles.spawn(p);
                }
            }
            EffectKind::Disintegrate => {
                for _ in 0..22 {
                    let x = self.particles.range(kw_rect.left(), kw_rect.right());
                    let y = self.particles.range(kw_rect.top() + 2.0, kw_rect.bottom());
                    let p = Particle {
                        pos: pos2(x, y),
                        vel: vec2(self.particles.range(-10.0, 16.0), self.particles.range(6.0, 20.0)),
                        accel: vec2(self.particles.range(-4.0, 6.0), 10.0),
                        age: 0.0,
                        life: self.particles.range(0.7, 1.4),
                        size: self.particles.range(0.9, 1.9),
                        color: Color32::from_rgb(220, 226, 238),
                        shape: ParticleShape::Dust,
                        phase: self.particles.range(0.0, std::f32::consts::TAU),
                        twinkle: 6.0,
                        sway: 0.0,
                    };
                    self.particles.spawn(p);
                }
            }
            EffectKind::Float => {
                for _ in 0..10 {
                    let x = self.particles.range(kw_rect.left() - 4.0, kw_rect.right() + 4.0);
                    let y = self.particles.range(kw_rect.top(), kw_rect.bottom());
                    let p = Particle {
                        pos: pos2(x, y),
                        vel: vec2(self.particles.range(-5.0, 5.0), self.particles.range(-12.0, -4.0)),
                        accel: vec2(0.0, -2.0),
                        age: 0.0,
                        life: self.particles.range(0.8, 1.4),
                        size: self.particles.range(1.2, 2.4),
                        color: Color32::from_rgb(255, 204, 232),
                        shape: ParticleShape::Dot,
                        phase: self.particles.range(0.0, std::f32::consts::TAU),
                        twinkle: 4.5,
                        sway: 0.0,
                    };
                    self.particles.spawn(p);
                }
            }
            EffectKind::World => {
                for _ in 0..14 {
                    let ang = self.particles.range(0.0, std::f32::consts::TAU);
                    let spd = self.particles.range(6.0, 18.0);
                    let origin = if self.particles.next_f32() < 0.55 { gap_c } else { kw_rect.center() };
                    let p = Particle {
                        pos: origin + vec2(ang.cos(), ang.sin()) * self.particles.range(5.0, 13.0),
                        vel: vec2(ang.cos() * spd, ang.sin() * spd * 0.6),
                        accel: Vec2::ZERO,
                        age: 0.0,
                        life: self.particles.range(0.8, 1.45),
                        size: self.particles.range(1.4, 3.0),
                        color: Color32::from_rgb(154, 218, 255),
                        shape: if self.particles.next_f32() < 0.45 { ParticleShape::Sparkle4 } else { ParticleShape::Dot },
                        phase: self.particles.range(0.0, std::f32::consts::TAU),
                        twinkle: 5.5,
                        sway: 0.0,
                    };
                    self.particles.spawn(p);
                }
            }
            EffectKind::Fire => {
                for _ in 0..18 {
                    let x = self.particles.range(kw_rect.left() - 2.0, kw_rect.right() + 2.0);
                    let y = self.particles.range(kw_rect.top() + 2.0, kw_rect.bottom());
                    let hot = self.particles.next_f32();
                    let color = if hot < 0.38 {
                        Color32::from_rgb(255, 232, 118)
                    } else if hot < 0.78 {
                        Color32::from_rgb(255, 142, 42)
                    } else {
                        Color32::from_rgb(255, 82, 24)
                    };
                    let p = Particle {
                        pos: pos2(x, y),
                        vel: vec2(self.particles.range(-8.0, 8.0), self.particles.range(-28.0, -12.0)),
                        accel: vec2(0.0, -6.0),
                        age: 0.0,
                        life: self.particles.range(0.6, 1.2),
                        size: self.particles.range(1.1, 2.3),
                        color,
                        shape: ParticleShape::Dust,
                        phase: self.particles.range(0.0, std::f32::consts::TAU),
                        twinkle: self.particles.range(9.0, 15.0),
                        sway: self.particles.range(8.0, 15.0),
                    };
                    self.particles.spawn(p);
                }
            }
            EffectKind::Lightning => {
                for _ in 0..14 {
                    let ang = self.particles.range(0.0, std::f32::consts::TAU);
                    let spd = self.particles.range(22.0, 48.0);
                    let p = Particle {
                        pos: kw_rect.center() + vec2(self.particles.range(-12.0, 12.0), self.particles.range(-4.0, 4.0)),
                        vel: vec2(ang.cos() * spd, ang.sin() * spd * 0.55),
                        accel: Vec2::ZERO,
                        age: 0.0,
                        life: self.particles.range(0.28, 0.58),
                        size: self.particles.range(1.4, 2.8),
                        color: if self.particles.next_f32() < 0.5 { Color32::from_rgb(232, 250, 255) } else { Color32::from_rgb(108, 224, 255) },
                        shape: if self.particles.next_f32() < 0.45 { ParticleShape::Sparkle4 } else { ParticleShape::Dot },
                        phase: self.particles.range(0.0, std::f32::consts::TAU),
                        twinkle: 14.0,
                        sway: 0.0,
                    };
                    self.particles.spawn(p);
                }
            }
            EffectKind::Rain => {
                for _ in 0..20 {
                    let x = self.particles.range(bar.left() + 8.0, bar.right() - 26.0);
                    let y = self.particles.range(bar.top() - 6.0, bar.center().y);
                    let p = Particle {
                        pos: pos2(x, y),
                        vel: vec2(self.particles.range(-24.0, -16.0), self.particles.range(58.0, 82.0)),
                        accel: Vec2::ZERO,
                        age: 0.0,
                        life: self.particles.range(0.42, 0.72),
                        size: self.particles.range(5.5, 8.5),
                        color: Color32::from_rgb(164, 208, 244),
                        shape: ParticleShape::Raindrop,
                        phase: 0.0,
                        twinkle: 0.0,
                        sway: 0.0,
                    };
                    self.particles.spawn(p);
                }
            }
            EffectKind::Snow => {
                for _ in 0..18 {
                    let x = self.particles.range(bar.left() + 8.0, bar.right() - 26.0);
                    let y = self.particles.range(bar.top() - 6.0, bar.center().y + 4.0);
                    let p = Particle {
                        pos: pos2(x, y),
                        vel: vec2(self.particles.range(-3.0, 3.0), self.particles.range(10.0, 19.0)),
                        accel: Vec2::ZERO,
                        age: 0.0,
                        life: self.particles.range(1.2, 2.2),
                        size: self.particles.range(1.3, 2.5),
                        color: Color32::from_rgb(228, 244, 255),
                        shape: ParticleShape::Dust,
                        phase: self.particles.range(0.0, std::f32::consts::TAU),
                        twinkle: 2.5,
                        sway: self.particles.range(10.0, 18.0),
                    };
                    self.particles.spawn(p);
                }
            }
            EffectKind::Moon => {
                for _ in 0..14 {
                    let ang = self.particles.range(0.0, std::f32::consts::TAU);
                    let spd = self.particles.range(4.0, 12.0);
                    let origin = if self.particles.next_f32() < 0.65 { gap_c } else { kw_rect.center() };
                    let p = Particle {
                        pos: origin + vec2(ang.cos(), ang.sin()) * self.particles.range(5.0, 13.0),
                        vel: vec2(ang.cos() * spd, ang.sin() * spd * 0.55 - 1.5),
                        accel: Vec2::ZERO,
                        age: 0.0,
                        life: self.particles.range(0.95, 1.65),
                        size: self.particles.range(1.2, 2.4),
                        color: Color32::from_rgb(218, 212, 255),
                        shape: ParticleShape::Dust,
                        phase: self.particles.range(0.0, std::f32::consts::TAU),
                        twinkle: 3.5,
                        sway: 4.0,
                    };
                    self.particles.spawn(p);
                }
            }
            EffectKind::Glitch => {
                for i in 0..12 {
                    let x = self.particles.range(kw_rect.left() - 6.0, kw_rect.right() + 6.0);
                    let y = self.particles.range(kw_rect.top(), kw_rect.bottom());
                    let color = if i % 2 == 0 { Color32::from_rgb(255, 68, 204) } else { Color32::from_rgb(54, 240, 255) };
                    let p = Particle {
                        pos: pos2(x, y),
                        vel: vec2(if i % 2 == 0 { -22.0 } else { 22.0 }, self.particles.range(-4.0, 4.0)),
                        accel: Vec2::ZERO,
                        age: 0.0,
                        life: self.particles.range(0.24, 0.52),
                        size: self.particles.range(1.2, 2.2),
                        color,
                        shape: ParticleShape::Dot,
                        phase: self.particles.range(0.0, std::f32::consts::TAU),
                        twinkle: 16.0,
                        sway: 0.0,
                    };
                    self.particles.spawn(p);
                }
            }
            EffectKind::Crimson => {
                for _ in 0..14 {
                    let x = self.particles.range(kw_rect.left(), kw_rect.right());
                    let y = self.particles.range(kw_rect.center().y, kw_rect.bottom() + 2.0);
                    let p = Particle {
                        pos: pos2(x, y),
                        vel: vec2(self.particles.range(-3.0, 3.0), self.particles.range(10.0, 20.0)),
                        accel: vec2(0.0, 14.0),
                        age: 0.0,
                        life: self.particles.range(0.8, 1.45),
                        size: self.particles.range(2.2, 3.4),
                        color: Color32::from_rgb(210, 28, 52),
                        shape: ParticleShape::Droplet,
                        phase: 0.0,
                        twinkle: 0.0,
                        sway: 0.0,
                    };
                    self.particles.spawn(p);
                }
            }
            EffectKind::Crown => {
                for _ in 0..14 {
                    let ang = self.particles.range(0.0, std::f32::consts::TAU);
                    let spd = self.particles.range(5.0, 15.0);
                    let origin = if self.particles.next_f32() < 0.65 { gap_c } else { kw_rect.center() };
                    let p = Particle {
                        pos: origin + vec2(ang.cos(), ang.sin()) * self.particles.range(5.0, 12.0),
                        vel: vec2(ang.cos() * spd, ang.sin() * spd * 0.55 - 3.0),
                        accel: Vec2::ZERO,
                        age: 0.0,
                        life: self.particles.range(0.85, 1.5),
                        size: self.particles.range(2.2, 4.0),
                        color: Color32::from_rgb(252, 232, 168),
                        shape: ParticleShape::Sparkle4,
                        phase: self.particles.range(0.0, std::f32::consts::TAU),
                        twinkle: 6.5,
                        sway: 0.0,
                    };
                    self.particles.spawn(p);
                }
            }
        }
    }

    fn spawn_ambient(&mut self, bar: Rect, fx_clip: Rect) {
        let Some(active) = &self.active else { return };
        match active.kind {
            EffectKind::Stars => {
                let x = self.particles.range(bar.left() + 8.0, bar.right() - 28.0);
                let y = self.particles.range(fx_clip.top() + 5.0, fx_clip.bottom() - 5.0);
                let p = Particle {
                    pos: pos2(x, y),
                    vel: vec2(self.particles.range(-2.0, 2.0), self.particles.range(-2.0, 1.5)),
                    accel: Vec2::ZERO,
                    age: 0.0,
                    life: self.particles.range(0.9, 1.6),
                    size: self.particles.range(2.2, 4.2),
                    color: Color32::from_rgb(255, 242, 198),
                    shape: ParticleShape::Sparkle4,
                    phase: self.particles.range(0.0, std::f32::consts::TAU),
                    twinkle: 6.5,
                    sway: 0.0,
                };
                self.particles.spawn(p);
            }
            EffectKind::Heart => {
                if let Some(c) = active.gap_screen_center {
                    let p = Particle {
                        pos: c + vec2(self.particles.range(-9.0, 9.0), self.particles.range(-2.0, 3.0)),
                        vel: vec2(self.particles.range(-5.0, 5.0), self.particles.range(-18.0, -10.0)),
                        accel: Vec2::ZERO,
                        age: 0.0,
                        life: self.particles.range(0.7, 1.15),
                        size: self.particles.range(2.4, 3.6),
                        color: Color32::from_rgb(255, 134, 182),
                        shape: ParticleShape::Heart,
                        phase: 0.0,
                        twinkle: 0.0,
                        sway: 0.0,
                    };
                    self.particles.spawn(p);
                }
            }
            EffectKind::Sun => {
                if let Some(c) = active.gap_screen_center {
                    let ang = self.particles.range(0.0, std::f32::consts::TAU);
                    let p = Particle {
                        pos: c + vec2(ang.cos(), ang.sin()) * self.particles.range(7.0, 12.0),
                        vel: vec2(ang.cos() * 10.0, ang.sin() * 8.0 - 3.0),
                        accel: Vec2::ZERO,
                        age: 0.0,
                        life: self.particles.range(0.65, 1.1),
                        size: self.particles.range(2.0, 3.4),
                        color: Color32::from_rgb(255, 224, 130),
                        shape: ParticleShape::Sparkle4,
                        phase: self.particles.range(0.0, std::f32::consts::TAU),
                        twinkle: 7.0,
                        sway: 0.0,
                    };
                    self.particles.spawn(p);
                }
            }
            EffectKind::Wave => {
                let x = self.particles.range(bar.left() + 12.0, bar.right() - 28.0);
                let y = bar.bottom() - 3.0;
                let p = Particle {
                    pos: pos2(x, y),
                    vel: vec2(self.particles.range(-4.0, 10.0), self.particles.range(3.0, 8.0)),
                    accel: Vec2::ZERO,
                    age: 0.0,
                    life: self.particles.range(0.55, 0.9),
                    size: self.particles.range(1.0, 1.8),
                    color: Color32::from_rgb(168, 246, 255),
                    shape: ParticleShape::Dot,
                    phase: 0.0,
                    twinkle: 4.0,
                    sway: 0.0,
                };
                self.particles.spawn(p);
            }
            EffectKind::Fire => {
                if let Some(r) = active.keyword_rects.iter().flatten().next().copied() {
                    let p = Particle {
                        pos: pos2(self.particles.range(r.left(), r.right()), r.bottom()),
                        vel: vec2(self.particles.range(-5.0, 5.0), self.particles.range(-22.0, -12.0)),
                        accel: vec2(0.0, -4.0),
                        age: 0.0,
                        life: self.particles.range(0.55, 0.95),
                        size: self.particles.range(1.0, 1.9),
                        color: Color32::from_rgb(255, 158, 48),
                        shape: ParticleShape::Dust,
                        phase: self.particles.range(0.0, std::f32::consts::TAU),
                        twinkle: 12.0,
                        sway: 10.0,
                    };
                    self.particles.spawn(p);
                }
            }
            EffectKind::Rain => {
                for _ in 0..2 {
                    let x = self.particles.range(bar.left() + 10.0, bar.right() - 24.0);
                    let p = Particle {
                        pos: pos2(x, fx_clip.top() + 3.0),
                        vel: vec2(self.particles.range(-22.0, -16.0), self.particles.range(60.0, 80.0)),
                        accel: Vec2::ZERO,
                        age: 0.0,
                        life: self.particles.range(0.45, 0.7),
                        size: self.particles.range(5.5, 8.0),
                        color: Color32::from_rgb(164, 208, 244),
                        shape: ParticleShape::Raindrop,
                        phase: 0.0,
                        twinkle: 0.0,
                        sway: 0.0,
                    };
                    self.particles.spawn(p);
                }
            }
            EffectKind::Snow => {
                let x = self.particles.range(bar.left() + 8.0, bar.right() - 26.0);
                let p = Particle {
                    pos: pos2(x, fx_clip.top() + 3.0),
                    vel: vec2(self.particles.range(-2.0, 2.0), self.particles.range(10.0, 17.0)),
                    accel: Vec2::ZERO,
                    age: 0.0,
                    life: self.particles.range(1.2, 2.0),
                    size: self.particles.range(1.3, 2.3),
                    color: Color32::from_rgb(228, 244, 255),
                    shape: ParticleShape::Dust,
                    phase: self.particles.range(0.0, std::f32::consts::TAU),
                    twinkle: 2.5,
                    sway: 14.0,
                };
                self.particles.spawn(p);
            }
            EffectKind::Moon => {
                if let Some(c) = active.gap_screen_center {
                    let ang = self.particles.range(0.0, std::f32::consts::TAU);
                    let p = Particle {
                        pos: c + vec2(ang.cos(), ang.sin()) * self.particles.range(6.0, 13.0),
                        vel: vec2(ang.cos() * 5.0, ang.sin() * 4.0 - 1.5),
                        accel: Vec2::ZERO,
                        age: 0.0,
                        life: self.particles.range(0.85, 1.4),
                        size: self.particles.range(1.1, 2.0),
                        color: Color32::from_rgb(218, 212, 255),
                        shape: ParticleShape::Dust,
                        phase: self.particles.range(0.0, std::f32::consts::TAU),
                        twinkle: 3.5,
                        sway: 4.0,
                    };
                    self.particles.spawn(p);
                }
            }
            EffectKind::Crown => {
                if let Some(c) = active.gap_screen_center {
                    let p = Particle {
                        pos: c + vec2(self.particles.range(-10.0, 10.0), self.particles.range(-7.0, 5.0)),
                        vel: vec2(self.particles.range(-3.0, 3.0), self.particles.range(-6.0, -2.0)),
                        accel: Vec2::ZERO,
                        age: 0.0,
                        life: self.particles.range(0.7, 1.2),
                        size: self.particles.range(2.0, 3.4),
                        color: Color32::from_rgb(252, 232, 168),
                        shape: ParticleShape::Sparkle4,
                        phase: self.particles.range(0.0, std::f32::consts::TAU),
                        twinkle: 6.5,
                        sway: 0.0,
                    };
                    self.particles.spawn(p);
                }
            }
            EffectKind::Crimson => {
                if let Some(r) = active.keyword_rects.iter().flatten().next().copied() {
                    let p = Particle {
                        pos: pos2(self.particles.range(r.left(), r.right()), r.bottom()),
                        vel: vec2(0.0, self.particles.range(10.0, 16.0)),
                        accel: vec2(0.0, 12.0),
                        age: 0.0,
                        life: self.particles.range(0.75, 1.25),
                        size: self.particles.range(2.0, 3.0),
                        color: Color32::from_rgb(210, 28, 52),
                        shape: ParticleShape::Droplet,
                        phase: 0.0,
                        twinkle: 0.0,
                        sway: 0.0,
                    };
                    self.particles.spawn(p);
                }
            }
            EffectKind::Disintegrate | EffectKind::Float | EffectKind::World | EffectKind::Lightning | EffectKind::Glitch => {}
        }
    }
}

fn estimate_space_width(groups: &[RowGroup<'_>]) -> f32 {
    if groups.len() < 2 {
        return 4.0;
    }
    let mut sum = 0.0f32;
    let mut count = 0usize;
    for pair in groups.windows(2) {
        let gap = pair[1].left - (pair[0].left + pair[0].width);
        if gap > 0.5 && gap < 40.0 {
            sum += gap;
            count += 1;
        }
    }
    if count > 0 { sum / count as f32 } else { 4.5 }
}

fn ease_out_cubic(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    1.0 - (1.0 - t).powi(3)
}

fn move_toward(cur: f32, target: f32, max_delta: f32) -> f32 {
    if (target - cur).abs() <= max_delta {
        target
    } else if target > cur {
        cur + max_delta
    } else {
        cur - max_delta
    }
}

// ------------------------------------------------------------------ foreground painters

fn paint_sun_motif(painter: &egui::Painter, c: Pos2, open: f32, ignite: f32, phase: f32, reduced: bool) {
    let glow_a = open * (0.28 + 0.72 * ignite);
    let r_core = (6.5 + 2.5 * ignite) * open;
    // Concentric warm radial halos.
    painter.circle_filled(c, r_core * 2.4, theme::with_alpha(Color32::from_rgb(255, 178, 52), 0.14 * glow_a));
    painter.circle_filled(c, r_core * 1.65, theme::with_alpha(Color32::from_rgb(255, 204, 88), 0.28 * glow_a));
    painter.circle_filled(c, r_core, theme::with_alpha(Color32::from_rgb(255, 236, 172), 0.78 * glow_a));
    painter.circle_filled(c, r_core * 0.68, theme::with_alpha(Color32::from_rgb(255, 250, 224), 0.90 * glow_a));

    if ignite <= 0.02 {
        return;
    }
    let rays = 10;
    let rot = if reduced { 0.0 } else { phase * 0.35 };
    for i in 0..rays {
        let ang = rot + (i as f32 / rays as f32) * std::f32::consts::TAU;
        let pulse = if reduced { 1.0 } else { 0.88 + 0.12 * (phase * 4.0 + i as f32 * 0.9).sin() };
        let long = if i % 2 == 0 { 1.0 } else { 0.72 };
        let r0 = r_core + 2.2;
        let r1 = r0 + (7.5 * long * pulse) * ignite;
        let dir = vec2(ang.cos(), ang.sin());
        let col = theme::with_alpha(Color32::from_rgb(255, 214, 96), 0.72 * ignite * open);
        painter.line_segment([c + dir * r0, c + dir * r1], Stroke::new(1.5, col));
    }
}

fn paint_heart_motif(painter: &egui::Painter, c: Pos2, open: f32, ignite: f32, phase: f32, reduced: bool) {
    let base_a = open * (0.25 + 0.75 * ignite);
    let pop = 1.0 + 0.08 * (ignite * std::f32::consts::PI).sin();
    let pulse = if reduced { 1.0 } else { 1.0 + 0.04 * (phase * 4.5).sin() * ignite };
    let scale = 0.62 * open * pop * pulse;

    // Soft rose aura behind the heart outline.
    painter.circle_filled(c, 15.0 * open, theme::with_alpha(Color32::from_rgb(255, 92, 152), 0.16 * base_a));
    painter.circle_filled(c, 9.5 * open, theme::with_alpha(Color32::from_rgb(255, 138, 186), 0.24 * base_a));

    // Dotted heart outline (20 luminous dots around the parametric heart curve).
    let dots = 20;
    for i in 0..dots {
        let t = (i as f32 / dots as f32) * std::f32::consts::TAU;
        let hx = 16.0 * t.sin().powi(3);
        let hy = -(13.0 * t.cos() - 5.0 * (2.0 * t).cos() - 2.0 * (3.0 * t).cos() - (4.0 * t).cos());
        let pos = c + vec2(hx * scale, (hy + 1.5) * scale);
        let tw = if reduced { 1.0 } else { 0.72 + 0.28 * (phase * 6.0 + i as f32 * 0.6).sin().abs() };
        painter.circle_filled(pos, 2.3, theme::with_alpha(Color32::from_rgb(255, 108, 168), 0.34 * base_a * tw));
        painter.circle_filled(pos, 1.35, theme::with_alpha(Color32::from_rgb(255, 224, 238), 0.90 * base_a * tw));
    }
}

fn paint_world_motif(painter: &egui::Painter, c: Pos2, open: f32, ignite: f32, phase: f32, reduced: bool) {
    let a = open * (0.30 + 0.70 * ignite);
    let breathe = if reduced { 1.0 } else { 1.0 + 0.04 * (phase * 2.6).sin() * ignite };
    let r = (8.0 + 1.8 * ignite) * open * breathe;
    painter.circle_filled(c, r * 2.2, theme::with_alpha(Color32::from_rgb(76, 176, 255), 0.16 * a));
    painter.circle_filled(c, r * 1.45, theme::with_alpha(Color32::from_rgb(112, 200, 255), 0.30 * a));
    painter.circle_filled(c, r, theme::with_alpha(Color32::from_rgb(172, 226, 255), 0.72 * a));
    painter.circle_filled(c, r * 0.65, theme::with_alpha(Color32::from_rgb(228, 246, 255), 0.88 * a));
    painter.circle_stroke(c, r * 1.12, Stroke::new(1.1, theme::with_alpha(Color32::from_rgb(194, 236, 255), 0.65 * a)));
}

fn paint_wave_overlay(painter: &egui::Painter, bar: Rect, base_y: f32, ignite: f32, phase: f32, reduced: bool) {
    let x0 = bar.left() + 8.0;
    let x1 = bar.right() - 24.0;
    if x1 <= x0 + 20.0 {
        return;
    }
    let y_line = base_y.min(bar.bottom() - 2.0);
    let steps = 44usize;
    let amp = if reduced { 1.2 } else { 2.2 };
    let travel = if reduced { 0.0 } else { phase * 3.6 };

    // Build points along the animated sine wave.
    let mut pts = Vec::with_capacity(steps + 1);
    for i in 0..=steps {
        let f = i as f32 / steps as f32;
        let x = x0 + (x1 - x0) * f;
        let env = (f * 6.0).min(1.0) * ((1.0 - f) * 6.0).min(1.0);
        let y = y_line + (f * std::f32::consts::TAU * 3.5 - travel).sin() * amp * env;
        pts.push(pos2(x, y));
    }
    painter.add(Shape::line(pts.clone(), Stroke::new(4.6, theme::with_alpha(Color32::from_rgb(76, 224, 240), 0.16 * ignite))));
    painter.add(Shape::line(pts.clone(), Stroke::new(2.2, theme::with_alpha(Color32::from_rgb(122, 240, 252), 0.44 * ignite))));
    painter.add(Shape::line(pts, Stroke::new(1.1, theme::with_alpha(Color32::from_rgb(214, 252, 255), 0.82 * ignite))));

    // Faint horizontal speed lines near the left and right edges of the bar.
    if !reduced {
        let speed_col = theme::with_alpha(Color32::from_rgb(206, 246, 255), 0.24 * ignite);
        let shift = (phase * 14.0).sin() * 4.0;
        let cy = bar.center().y;
        painter.line_segment([pos2(bar.left() + 8.0 + shift, cy - 5.0), pos2(bar.left() + 34.0 + shift, cy - 5.0)], Stroke::new(1.0, speed_col));
        painter.line_segment([pos2(bar.left() + 14.0 - shift * 0.6, cy + 4.0), pos2(bar.left() + 44.0 - shift * 0.6, cy + 4.0)], Stroke::new(1.0, speed_col.gamma_multiply(0.8)));
        painter.line_segment([pos2(x1 - 36.0 + shift * 0.8, cy - 4.0), pos2(x1 - 8.0 + shift * 0.8, cy - 4.0)], Stroke::new(1.0, speed_col));
        painter.line_segment([pos2(x1 - 24.0 - shift * 0.5, cy + 5.0), pos2(x1 - 2.0 - shift * 0.5, cy + 5.0)], Stroke::new(1.0, speed_col.gamma_multiply(0.75)));
    }
}

fn paint_four_point_star(painter: &egui::Painter, c: Pos2, size: f32, color: Color32) {
    let s = size.max(1.2);
    let inner = s * 0.24;
    // Soft glow behind the cross.
    painter.circle_filled(c, s * 0.65, color.gamma_multiply(0.22));
    // Two crossed tapered diamonds forming a crisp 4-point star.
    let mut mesh = Mesh::default();
    let pts = [
        pos2(c.x, c.y - s),
        pos2(c.x + inner, c.y - inner),
        pos2(c.x + s, c.y),
        pos2(c.x + inner, c.y + inner),
        pos2(c.x, c.y + s),
        pos2(c.x - inner, c.y + inner),
        pos2(c.x - s, c.y),
        pos2(c.x - inner, c.y - inner),
    ];
    mesh.colored_vertex(c, Color32::WHITE.gamma_multiply(color.a() as f32 / 255.0));
    for p in pts {
        mesh.colored_vertex(p, color);
    }
    for i in 0..8u32 {
        mesh.add_triangle(0, 1 + i, 1 + (i + 1) % 8);
    }
    painter.add(Shape::mesh(mesh));
}

fn paint_mini_heart(painter: &egui::Painter, c: Pos2, size: f32, color: Color32) {
    let s = size * 0.14;
    let steps = 12usize;
    let mut mesh = Mesh::default();
    mesh.colored_vertex(c, color);
    for i in 0..steps {
        let t = (i as f32 / steps as f32) * std::f32::consts::TAU;
        let hx = 16.0 * t.sin().powi(3);
        let hy = -(13.0 * t.cos() - 5.0 * (2.0 * t).cos() - 2.0 * (3.0 * t).cos() - (4.0 * t).cos());
        mesh.colored_vertex(c + vec2(hx * s, hy * s), color);
    }
    for i in 0..steps as u32 {
        mesh.add_triangle(0, 1 + i, 1 + (i + 1) % steps as u32);
    }
    painter.add(Shape::mesh(mesh));
}

fn paint_droplet(painter: &egui::Painter, c: Pos2, size: f32, color: Color32) {
    let r = size.max(1.4);
    let mut mesh = Mesh::default();
    let tip = pos2(c.x, c.y - r * 1.45);
    let left = pos2(c.x - r * 0.72, c.y + r * 0.15);
    let bot = pos2(c.x, c.y + r * 0.95);
    let right = pos2(c.x + r * 0.72, c.y + r * 0.15);
    let dark = theme::lerp_color(color, Color32::from_rgb(96, 8, 20), 0.35);
    mesh.colored_vertex(c, color);
    mesh.colored_vertex(tip, color);
    mesh.colored_vertex(right, dark);
    mesh.colored_vertex(bot, dark);
    mesh.colored_vertex(left, dark);
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(0, 2, 3);
    mesh.add_triangle(0, 3, 4);
    mesh.add_triangle(0, 4, 1);
    painter.add(Shape::mesh(mesh));
}

fn paint_moon_motif(painter: &egui::Painter, c: Pos2, open: f32, ignite: f32, phase: f32, reduced: bool) {
    let a = open * (0.30 + 0.70 * ignite);
    let sway = if reduced { 0.0 } else { (phase * 1.6).sin() * 0.07 * ignite };
    let r = (8.2 + 1.6 * ignite) * open;
    painter.circle_filled(c, r * 2.1, theme::with_alpha(Color32::from_rgb(168, 158, 248), 0.14 * a));
    painter.circle_filled(c, r * 1.35, theme::with_alpha(Color32::from_rgb(204, 198, 255), 0.24 * a));

    let tilt = -0.38 + sway;
    let (sin_t, cos_t) = tilt.sin_cos();
    let rot = |x: f32, y: f32| c + vec2(x * cos_t - y * sin_t, x * sin_t + y * cos_t);

    const STEPS: usize = 18;
    let body_col = theme::with_alpha(Color32::from_rgb(236, 232, 255), 0.92 * a);
    let rim_col = theme::with_alpha(Color32::from_rgb(194, 188, 252), 0.85 * a);
    let mut mesh = Mesh::default();
    for i in 0..=STEPS {
        let u = -1.0 + 2.0 * (i as f32 / STEPS as f32);
        let theta = std::f32::consts::PI + u * 2.15;
        let ox = r * theta.cos();
        let oy = r * theta.sin();
        let belly = 1.0 - u * u;
        let ix = ox + belly * (0.58 * r);
        let iy = oy * (1.0 - 0.14 * belly);
        mesh.colored_vertex(rot(ox, oy), body_col);
        mesh.colored_vertex(rot(ix, iy), rim_col);
    }
    for i in 0..STEPS as u32 {
        let b = i * 2;
        mesh.add_triangle(b, b + 1, b + 2);
        mesh.add_triangle(b + 1, b + 3, b + 2);
    }
    painter.add(Shape::mesh(mesh));
}

fn paint_crown_motif(painter: &egui::Painter, c: Pos2, open: f32, ignite: f32, phase: f32, reduced: bool) {
    let a = open * (0.28 + 0.72 * ignite);
    let scale = open * (0.90 + 0.10 * ignite);
    let pulse = if reduced { 1.0 } else { 0.88 + 0.12 * (phase * 4.2).sin() };

    painter.circle_filled(c, 14.0 * open, theme::with_alpha(Color32::from_rgb(242, 198, 92), 0.14 * a));
    painter.circle_filled(c, 8.5 * open, theme::with_alpha(Color32::from_rgb(252, 224, 142), 0.22 * a));

    let p = |x: f32, y: f32| c + vec2(x * scale, y * scale);
    let outline = vec![
        p(-8.2, 5.2),
        p(-9.2, -3.2),
        p(-4.0, 0.8),
        p(0.0, -6.4),
        p(4.0, 0.8),
        p(9.2, -3.2),
        p(8.2, 5.2),
        p(-8.2, 5.2),
    ];
    let glow_col = theme::with_alpha(Color32::from_rgb(244, 198, 86), 0.30 * a);
    let mid_col = theme::with_alpha(Color32::from_rgb(252, 224, 144), 0.82 * a);
    let hi_col = theme::with_alpha(Color32::from_rgb(255, 246, 212), 0.90 * a);
    painter.add(Shape::line(outline.clone(), Stroke::new(3.6, glow_col)));
    painter.add(Shape::line(outline.clone(), Stroke::new(1.7, mid_col)));
    painter.add(Shape::line(outline, Stroke::new(0.85, hi_col)));
    painter.line_segment([p(-7.2, 3.0), p(7.2, 3.0)], Stroke::new(1.1, mid_col.gamma_multiply(0.85)));

    for &(px, py) in &[(-9.2, -4.4), (0.0, -7.8), (9.2, -4.4)] {
        painter.circle_filled(p(px, py), 1.5 * scale, hi_col.gamma_multiply(pulse));
    }
}

fn paint_lightning_arc(painter: &egui::Painter, kw_rect: Rect, fx_clip: Rect, elapsed: f32, gi: usize, reduced: bool) {
    let alpha = if reduced {
        0.55
    } else if elapsed < 0.14 {
        1.0 - (elapsed / 0.14) * 0.25
    } else if elapsed < 0.20 {
        0.25
    } else if elapsed < 0.30 {
        0.92
    } else {
        (1.0 - (elapsed - 0.30) / 0.14).clamp(0.0, 1.0) * 0.92
    };
    if alpha <= 0.02 {
        return;
    }
    let y_top = (kw_rect.top() - 4.0).max(fx_clip.top() + 3.0);
    let y_bot = (kw_rect.bottom() + 2.0).min(fx_clip.bottom() - 3.0);
    let x_base = kw_rect.right() + 3.0;
    let flip = if gi.is_multiple_of(2) { 1.0 } else { -1.0 };
    let pts = vec![
        pos2(x_base - 3.0 * flip, y_top),
        pos2(x_base + 4.5 * flip, y_top + (y_bot - y_top) * 0.30),
        pos2(x_base - 2.0 * flip, y_top + (y_bot - y_top) * 0.52),
        pos2(x_base + 5.0 * flip, y_top + (y_bot - y_top) * 0.78),
        pos2(x_base + 0.5 * flip, y_bot),
    ];
    painter.add(Shape::line(pts.clone(), Stroke::new(3.8, theme::with_alpha(Color32::from_rgb(76, 208, 255), 0.32 * alpha))));
    painter.add(Shape::line(pts.clone(), Stroke::new(1.8, theme::with_alpha(Color32::from_rgb(154, 238, 255), 0.78 * alpha))));
    painter.add(Shape::line(pts, Stroke::new(0.9, theme::with_alpha(Color32::from_rgb(245, 252, 255), 0.95 * alpha))));
}

// ------------------------------------------------------------------ debug preview

#[cfg(debug_assertions)]
pub mod debug_preview {
    use std::sync::OnceLock;

    use super::EffectKind;
    use crate::lyrics::{Line, Lyrics, Part, Provider, Sync};

    const LINE_SECS: f64 = 4.0;

    /// Runtime state for cycling all fifteen effects on synthetic showcase lines (debug builds only).
    #[derive(Default)]
    pub struct Preview {
        env_checked: bool,
        pub active: bool,
        /// `None` = auto-cycle through all 15; `Some(idx)` = pinned to one showcase line.
        pub pinned: Option<usize>,
        started_at: f64,
    }

    impl Preview {
        /// Reads `YTM_LYRIC_FX_PREVIEW` once and handles hidden hotkeys (`Ctrl+Shift+F9` to
        /// toggle preview, `Ctrl+Shift+F10` to step to the next effect).
        pub fn update(&mut self, ctx: &egui::Context, now: f64) {
            if !self.env_checked {
                self.env_checked = true;
                if let Ok(val) = std::env::var("YTM_LYRIC_FX_PREVIEW") {
                    let v = val.trim().to_ascii_lowercase();
                    if !v.is_empty() && v != "0" && v != "false" && v != "off" {
                        self.active = true;
                        self.started_at = now;
                        self.pinned = match v.as_str() {
                            "sun" => Some(0),
                            "wave" => Some(1),
                            "stars" => Some(2),
                            "heart" => Some(3),
                            "disintegrate" => Some(4),
                            "float" => Some(5),
                            "world" => Some(6),
                            "fire" => Some(7),
                            "lightning" => Some(8),
                            "rain" => Some(9),
                            "snow" => Some(10),
                            "moon" => Some(11),
                            "glitch" => Some(12),
                            "crimson" => Some(13),
                            "crown" => Some(14),
                            _ => None,
                        };
                    }
                }
            }
            let (toggle, step) = ctx.input_mut(|i| {
                let mods = egui::Modifiers::CTRL | egui::Modifiers::SHIFT;
                (i.consume_key(mods, egui::Key::F9), i.consume_key(mods, egui::Key::F10))
            });
            if toggle {
                self.active = !self.active;
                self.pinned = None;
                self.started_at = now;
            } else if step {
                if !self.active {
                    self.active = true;
                    self.pinned = Some(0);
                } else {
                    let cur = self.pinned.unwrap_or_else(|| self.auto_index(now));
                    self.pinned = Some((cur + 1) % EffectKind::ALL.len());
                }
                self.started_at = now;
            }
        }

        fn auto_index(&self, now: f64) -> usize {
            let elapsed = (now - self.started_at).max(0.0);
            ((elapsed / LINE_SECS) as usize) % EffectKind::ALL.len()
        }

        /// Returns the synthetic word-synced lyrics and simulated song time (seconds) when active.
        pub fn frame(&self, now: f64) -> Option<(&'static Lyrics, f64)> {
            if !self.active {
                return None;
            }
            let lyrics = showcase_lyrics();
            let elapsed = (now - self.started_at).max(0.0);
            let t = match self.pinned {
                Some(idx) => idx as f64 * LINE_SECS + (elapsed % LINE_SECS),
                None => elapsed % (EffectKind::ALL.len() as f64 * LINE_SECS),
            };
            Some((lyrics, t))
        }
    }

    fn showcase_lyrics() -> &'static Lyrics {
        static LYRICS: OnceLock<Lyrics> = OnceLock::new();
        LYRICS.get_or_init(|| {
            let samples: [&[&str]; 15] = [
                &["Why", "does", "the", "sun", "go", "on", "shining?"],
                &["Why", "does", "the", "sea", "rush", "to", "shore?"],
                &["Why", "do", "the", "stars", "glow", "above?"],
                &["'Cause", "you", "don't", "love", "me", "anymore"],
                &["Don't", "they", "know", "it's", "the", "end?"],
                &["Why", "do", "the", "birds", "go", "on", "singing?"],
                &["Don't", "they", "know", "it's", "the", "world?"],
                &["Watch", "the", "fire", "rise", "in", "flames"],
                &["Feel", "the", "lightning", "strike", "like", "thunder"],
                &["Standing", "in", "the", "rain", "hiding", "tears"],
                &["Softly", "falls", "the", "winter", "snow"],
                &["Dancing", "beneath", "the", "crescent", "moon"],
                &["Lost", "inside", "the", "neon", "glitch"],
                &["Traces", "of", "crimson", "start", "to", "bleed"],
                &["Heavy", "lies", "the", "royal", "crown"],
            ];
            let mut lines = Vec::with_capacity(samples.len());
            for (li, words) in samples.iter().enumerate() {
                let start_ms = (li as f64 * LINE_SECS * 1000.0) as i32;
                let dur_ms = (LINE_SECS * 1000.0) as i32;
                let n = words.len();
                let step = (dur_ms - 800).max(200) / n.max(1) as i32;
                let mut parts = Vec::with_capacity(n * 2);
                for (wi, &w) in words.iter().enumerate() {
                    let ws = start_ms + 200 + wi as i32 * step;
                    parts.push(Part { text: w.to_owned(), start: ws, dur: (step - 40).max(220), bg: false });
                    if wi + 1 < n {
                        parts.push(Part { text: " ".to_owned(), start: ws + step, dur: 0, bg: false });
                    }
                }
                lines.push(Line {
                    start: start_ms,
                    dur: dur_ms,
                    text: words.join(" "),
                    parts,
                    ..Line::default()
                });
            }
            Lyrics {
                lines,
                sync: Sync::Word,
                provider: Provider::UnisonRich,
                language: Some("en".to_owned()),
                songwriters: Vec::new(),
                unison: None,
            }
        })
    }
}

// ------------------------------------------------------------------ tests

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classification_every_keyword_in_every_list() {
        let cases: &[(EffectKind, &[&str])] = &[
            (EffectKind::Sun, &["sun", "shine", "shining", "sunlight", "golden", "bright"]),
            (EffectKind::Wave, &["sea", "ocean", "wave", "waves", "shore", "tide", "rush", "water"]),
            (EffectKind::Stars, &["star", "stars", "glow", "sparkle", "night", "sky"]),
            (EffectKind::Heart, &["love", "heart", "darling", "kiss"]),
            (EffectKind::Disintegrate, &["end", "fade", "ash", "burn", "dust", "break", "gone"]),
            (EffectKind::Float, &["bird", "birds", "fly", "wing", "wings", "sing", "singing", "float"]),
            (EffectKind::World, &["world", "earth", "blue", "cold", "ice"]),
            (EffectKind::Fire, &["fire", "flame", "flames", "blaze", "ignite", "inferno", "ember", "embers", "wildfire"]),
            (EffectKind::Lightning, &["lightning", "thunder", "storm", "electric", "bolt", "shock", "voltage", "spark", "sparks"]),
            (EffectKind::Rain, &["rain", "raindrop", "raindrops", "drizzle", "downpour", "cry", "crying", "tear", "tears"]),
            (EffectKind::Snow, &["snow", "snowflake", "snowflakes", "winter", "frost", "frozen", "freeze", "chill"]),
            (EffectKind::Moon, &["moon", "moonlight", "lunar", "crescent", "midnight", "eclipse"]),
            (EffectKind::Glitch, &["neon", "glitch", "static", "cyber", "laser", "pulse", "synth", "echo"]),
            (EffectKind::Crimson, &["blood", "crimson", "bleed", "bleeding", "scar", "scars", "venom", "poison"]),
            (EffectKind::Crown, &["crown", "king", "queen", "throne", "royal", "diamond", "diamonds"]),
        ];
        for &(expected, words) in cases {
            for &word in words {
                assert_eq!(classify_word(word), Some(expected), "failed for keyword {word:?}");
            }
        }
    }

    #[test]
    fn classification_case_punctuation_and_apostrophes() {
        assert_eq!(classify_word("SUN"), Some(EffectKind::Sun));
        assert_eq!(classify_word("Shining?"), Some(EffectKind::Sun));
        assert_eq!(classify_word("sun's"), Some(EffectKind::Sun));
        assert_eq!(classify_word("world\u{2019}s!"), Some(EffectKind::World));
        assert_eq!(classify_word("\"(Love,)\""), Some(EffectKind::Heart));
        assert_eq!(classify_word("birds'"), Some(EffectKind::Float));
        assert_eq!(classify_word("night's"), Some(EffectKind::Stars));
        assert_eq!(classify_word("...gone..."), Some(EffectKind::Disintegrate));
        assert_eq!(classify_word("shore?"), Some(EffectKind::Wave));
        assert_eq!(classify_word("FIRE!"), Some(EffectKind::Fire));
        assert_eq!(classify_word("thunder's"), Some(EffectKind::Lightning));
        assert_eq!(classify_word("tears,"), Some(EffectKind::Rain));
        assert_eq!(classify_word("Winter\u{2019}s"), Some(EffectKind::Snow));
        assert_eq!(classify_word("(Moonlight)"), Some(EffectKind::Moon));
        assert_eq!(classify_word("NEON?"), Some(EffectKind::Glitch));
        assert_eq!(classify_word("crimson's"), Some(EffectKind::Crimson));
        assert_eq!(classify_word("\"Crown!\""), Some(EffectKind::Crown));
    }

    #[test]
    fn classification_rejects_substring_false_positives() {
        for word in [
            "send", "friend", "bend", "ending", "sunflower", "sunset", "shiningly", "brightly",
            "seashore", "season", "rushmore", "starlight", "stargaze", "nightly", "skyline",
            "lovely", "heartbreak", "kisses", "faded", "burning", "dusty", "broken",
            "birdsong", "flying", "floating", "singer", "worldly", "earthly", "blues", "colder", "iced",
            "firework", "flaming", "blazing", "ignited", "embered", "thunderstorm", "stormy", "bolted", "shocked", "sparking",
            "rainbow", "rainy", "drizzling", "crystal", "tearing", "snowy", "snowball", "wintry", "frosty", "chilly",
            "moonbeam", "eclipsed", "glitched", "cyberpunk", "echoes", "pulsing", "bloody", "scarred", "venomous", "poisoned",
            "crowned", "kingdom", "queens", "royalty", "don't", "it's", "", "???",
        ] {
            assert_eq!(classify_word(word), None, "unexpected match for {word:?}");
        }
    }

    #[test]
    fn language_metadata_filters_non_english_only_when_explicit() {
        assert!(language_allows_english(None));
        assert!(language_allows_english(Some("")));
        assert!(language_allows_english(Some("en")));
        assert!(language_allows_english(Some("en-US")));
        assert!(language_allows_english(Some("EN_GB")));
        assert!(!language_allows_english(Some("ja")));
        assert!(!language_allows_english(Some("fr-FR")));
        assert!(!language_allows_english(Some("es")));
    }

    #[test]
    fn selection_respects_priority_and_picks_one_effect_per_line() {
        // Split-gap effects highest: Heart > Sun > World > Moon > Crown
        // Non-gap effects: Lightning > Fire > Glitch > Crimson > Stars > Wave > Rain > Snow > Float > Disintegrate
        let ladder = [
            ("love", EffectKind::Heart),
            ("sun", EffectKind::Sun),
            ("world", EffectKind::World),
            ("moon", EffectKind::Moon),
            ("crown", EffectKind::Crown),
            ("lightning", EffectKind::Lightning),
            ("fire", EffectKind::Fire),
            ("glitch", EffectKind::Glitch),
            ("crimson", EffectKind::Crimson),
            ("stars", EffectKind::Stars),
            ("sea", EffectKind::Wave),
            ("rain", EffectKind::Rain),
            ("snow", EffectKind::Snow),
            ("birds", EffectKind::Float),
            ("end", EffectKind::Disintegrate),
        ];
        for i in 0..ladder.len() {
            let words: Vec<&str> = ladder[i..].iter().map(|(w, _)| *w).collect();
            assert_eq!(select_line_effect(&words), Some((ladder[i].1, vec![0])), "priority failed at step {i}");
        }
        // Multiple keywords of the winning effect are all returned; lower-priority keywords are ignored.
        assert_eq!(
            select_line_effect(&["Why", "does", "the", "sun", "fade", "while", "shining?"]),
            Some((EffectKind::Sun, vec![3, 6]))
        );
        assert_eq!(select_line_effect(&["hello", "there", "friend"]), None);
    }

    #[test]
    fn cooldown_suppresses_by_both_line_count_and_song_time() {
        let mut cd = Cooldown::default();
        // First matching line triggers immediately.
        assert_eq!(cd.decide(Some(EffectKind::Sun), 10.0, false), Some(EffectKind::Sun));
        // Next two lines suppressed even if time has elapsed.
        assert_eq!(cd.decide(Some(EffectKind::Heart), 20.0, false), None);
        assert_eq!(cd.decide(Some(EffectKind::Heart), 25.0, false), None);
        // After COOLDOWN_LINES (2) skipped lines and >= COOLDOWN_SECS, next line triggers.
        assert_eq!(cd.decide(Some(EffectKind::Heart), 26.0, false), Some(EffectKind::Heart));

        // Time gate: 2 non-effect lines within < COOLDOWN_SECS still suppressed until time passes.
        assert_eq!(cd.decide(None, 27.0, false), None);
        assert_eq!(cd.decide(None, 28.0, false), None);
        assert_eq!(cd.decide(Some(EffectKind::Stars), 30.0, false), None); // only 4 s since 26.0
        assert_eq!(cd.decide(Some(EffectKind::Stars), 34.5, false), Some(EffectKind::Stars)); // 8.5 s >= 8.0 s

        // Reset clears cooldown immediately.
        cd.reset();
        assert_eq!(cd.decide(Some(EffectKind::World), 1.0, false), Some(EffectKind::World));
    }

    #[test]
    fn split_gap_picks_nearest_midpoint_shrinks_and_skips_when_full() {
        // 4 equal words of 40 px with 5 px spaces => total 175 px, midpoint 87.5 px.
        // Boundary 1 = 42.5, Boundary 2 = 87.5 (exact midpoint!), Boundary 3 = 132.5.
        let plan = plan_split_gap(&[40.0, 40.0, 40.0, 40.0], 5.0, 300.0, 38.0, 24.0);
        assert_eq!(plan.split_index, Some(2));
        assert_eq!(plan.gap_width, 38.0);
        assert_eq!(plan.offsets, vec![0.0, 0.0, 38.0, 38.0]);
        assert!((plan.gap_center_x - (85.0 + 21.5)).abs() < 1e-3);

        // Tight bar: 175 px text in 205 px bar => 30 px available => shrinks to 30 px (>= 24).
        let shrunk = plan_split_gap(&[40.0, 40.0, 40.0, 40.0], 5.0, 205.0, 38.0, 24.0);
        assert_eq!(shrunk.split_index, Some(2));
        assert_eq!(shrunk.gap_width, 30.0);
        assert_eq!(shrunk.offsets, vec![0.0, 0.0, 30.0, 30.0]);

        // Too tight: 175 px text in 190 px bar => 15 px available (< 24) => skip split.
        let skipped = plan_split_gap(&[40.0, 40.0, 40.0, 40.0], 5.0, 190.0, 38.0, 24.0);
        assert_eq!(skipped.split_index, None);
        assert_eq!(skipped.gap_width, 0.0);
        assert_eq!(skipped.offsets, vec![0.0, 0.0, 0.0, 0.0]);

        // Single word cannot split.
        let single = plan_split_gap(&[60.0], 5.0, 300.0, 38.0, 24.0);
        assert_eq!(single.split_index, None);
        assert_eq!(single.offsets, vec![0.0]);

        // Only center-motif effects (Sun, Heart, World, Moon, Crown) use split gaps.
        assert!(EffectKind::Sun.uses_split_gap());
        assert!(EffectKind::Heart.uses_split_gap());
        assert!(EffectKind::World.uses_split_gap());
        assert!(EffectKind::Moon.uses_split_gap());
        assert!(EffectKind::Crown.uses_split_gap());
        for kind in [
            EffectKind::Wave,
            EffectKind::Stars,
            EffectKind::Disintegrate,
            EffectKind::Float,
            EffectKind::Fire,
            EffectKind::Lightning,
            EffectKind::Rain,
            EffectKind::Snow,
            EffectKind::Glitch,
            EffectKind::Crimson,
        ] {
            assert!(!kind.uses_split_gap(), "{kind:?} must not open a split gap");
        }
    }

    #[test]
    fn glow_tags_are_unique_and_nonzero_across_all_effects() {
        let mut seen = std::collections::HashSet::new();
        for kind in EffectKind::ALL {
            let tag = kind.glow_tag();
            assert!(tag > 0, "{kind:?} glow_tag must be nonzero");
            assert!(seen.insert(tag), "duplicate glow_tag {tag} on {kind:?}");
        }
    }

    #[test]
    fn particle_pool_enforces_cap_decays_to_empty_and_no_growth_when_paused() {
        let mut pool = ParticlePool::default();
        let make = |life: f32| Particle {
            pos: pos2(10.0, 10.0),
            vel: vec2(5.0, -5.0),
            accel: Vec2::ZERO,
            age: 0.0,
            life,
            size: 2.0,
            color: Color32::WHITE,
            shape: ParticleShape::Dot,
            phase: 0.0,
            twinkle: 0.0,
            sway: 0.0,
        };
        for _ in 0..(MAX_PARTICLES + 40) {
            pool.spawn(make(0.5));
        }
        assert_eq!(pool.len(), MAX_PARTICLES);

        // Decays cleanly to empty while playing.
        for _ in 0..20 {
            pool.step(0.05, true);
        }
        assert!(pool.is_empty());

        // Paused: positions freeze and particles decay to empty without growing.
        pool.spawn(make(1.0));
        let p0 = pool.items()[0].pos;
        pool.step(0.05, false);
        assert_eq!(pool.len(), 1);
        assert_eq!(pool.items()[0].pos, p0);
        for _ in 0..12 {
            pool.step(0.05, false);
        }
        assert!(pool.is_empty());
    }

    #[test]
    fn burst_gate_one_shot_seek_skip_and_reset() {
        let mut gate = BurstGate::default();
        assert!(gate.try_fire(3, 2));
        assert!(!gate.try_fire(3, 2), "must not re-fire within the same line");
        assert!(gate.try_fire(3, 5), "other keyword on same line still fires once");
        assert!(!gate.try_fire(3, 5));

        // Reset (seek / track change) allows firing again.
        gate.reset();
        assert!(gate.try_fire(3, 2));

        // Seek skipping past word 2 must suppress word 2 while still allowing future word 5.
        gate.reset();
        gate.mark_skipped(3, [0, 1, 2]);
        assert!(!gate.try_fire(3, 2), "skipped word must not fire burst");
        assert!(gate.try_fire(3, 5), "upcoming word after seek still fires");
    }

    #[test]
    fn state_seek_and_track_change_clear_particles_gap_and_skip_passed_words() {
        let mut st = State::default();
        let groups = [
            RowGroup { text: "Why", first_word: 0, end_word: 1, start: 10.0, dur: 0.4, line_synced: false, left: 0.0, width: 30.0 },
            RowGroup { text: "sun", first_word: 1, end_word: 2, start: 10.5, dur: 0.5, line_synced: false, left: 35.0, width: 30.0 },
            RowGroup { text: "shining?", first_word: 2, end_word: 3, start: 12.0, dur: 0.6, line_synced: false, left: 70.0, width: 60.0 },
        ];
        // Normal playback hits "sun" at t=10.6 -> queues burst for group 1 and opens gap.
        st.tick(1.0, 10.6, true, false, Some("en"), Some((0, 0, 3, &groups, 300.0)), false);
        st.tick(1.2, 10.8, true, false, Some("en"), Some((0, 0, 3, &groups, 300.0)), false);
        assert!(st.gap_eased > 0.0);
        assert_eq!(st.pending_bursts, vec![1]);
        // Simulate painting spawning particles.
        st.spawn_burst(1, Rect::from_min_size(pos2(0.0, 0.0), vec2(300.0, 38.0)));
        st.pending_bursts.clear();
        assert!(!st.particles.is_empty());

        // Seek forward to t=11.5 (past "sun" at 10.5, before "shining?" at 12.0).
        st.on_seek(11.5);
        assert!(st.particles.is_empty());
        assert_eq!(st.gap_eased, 0.0);
        st.tick(1.3, 11.5, true, false, Some("en"), Some((0, 0, 3, &groups, 300.0)), false);
        assert!(st.pending_bursts.is_empty(), "skipped word 'sun' must not burst after seek");
        // Advance to t=12.1 ("shining?" starts at 12.0) -> fires once.
        st.tick(1.4, 12.1, true, false, Some("en"), Some((0, 0, 3, &groups, 300.0)), false);
        assert_eq!(st.pending_bursts, vec![2]);

        // Track change clears everything cleanly.
        st.on_track_change();
        assert!(st.particles.is_empty());
        assert_eq!(st.gap_eased, 0.0);
        assert!(st.active.is_none());
    }
}
