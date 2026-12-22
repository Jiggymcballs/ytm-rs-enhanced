//! Organic mottled cover and Canvas transitions: incoming artwork bleeds smoothly through
//! outgoing artwork using a 3-octave value-noise dissolve field strictly during AutoMix
//! transitions (never bleeding on manual skips or when AutoMix is off).

use std::time::Duration;

use egui::{Color32, Pos2, Rect, TextureHandle, TextureId, pos2};

use crate::model::Thumb;
use crate::theme;

const NOISE_SCALE: f32 = 3.2;
const NOISE_OCTAVES: usize = 3;
const NOISE_LOW: f32 = 0.22;
const NOISE_HIGH: f32 = 0.78;
const NOISE_SOFTNESS: f32 = 0.22;
const NOISE_SEED_SPAN: f32 = 47.0;
/// Grace window while waiting for `AudioCmd::Start` to publish the first `mix_progress` sample
/// right after `AudioEvent::Ending` advances the queue.
const MIX_ARM_GRACE_SECS: f64 = 0.75;

fn smoothstep(edge0: f32, edge1: f32, x: f32) -> f32 {
    let u = ((x - edge0) / (edge1 - edge0)).clamp(0.0, 1.0);
    u * u * (3.0 - 2.0 * u)
}

fn hash_cell(cx: f32, cy: f32) -> f32 {
    let mut n = (cx * 127.0 + cy * 197.0).rem_euclid(251.0);
    n = (n * (n + 73.0) + cx * 97.0 + cy * 53.0).rem_euclid(251.0);
    n = (n * (n + 37.0) + cx * 31.0 + cy * 109.0).rem_euclid(251.0);
    n / 251.0
}

fn value_noise(px: f32, py: f32) -> f32 {
    let cx = px.floor();
    let cy = py.floor();
    let fx = px - cx;
    let fy = py - cy;
    let sx = fx * fx * (3.0 - 2.0 * fx);
    let sy = fy * fy * (3.0 - 2.0 * fy);
    let a = hash_cell(cx, cy);
    let b = hash_cell(cx + 1.0, cy);
    let c = hash_cell(cx, cy + 1.0);
    let d = hash_cell(cx + 1.0, cy + 1.0);
    let top = a + (b - a) * sx;
    let bot = c + (d - c) * sx;
    top + (bot - top) * sy
}

/// Evaluates the 3-octave organic mottled reveal mask at normalized coordinates `(u, v) ∈ [0, 1]²`.
pub(super) fn reveal_coverage(u: f32, v: f32, progress: f32, seed: (f32, f32)) -> f32 {
    let progress = progress.clamp(0.0, 1.0);
    if progress <= 0.0 {
        return 0.0;
    }
    if progress >= 1.0 {
        return 1.0;
    }
    let mut px = u * NOISE_SCALE + seed.0;
    let mut py = v * NOISE_SCALE + seed.1;
    let mut noise = 0.0f32;
    let mut weight = 0.5f32;
    let mut total = 0.0f32;
    for _ in 0..NOISE_OCTAVES {
        noise += value_noise(px, py) * weight;
        total += weight;
        px = px * 2.0 + 3.9;
        py = py * 2.0 + 5.1;
        weight *= 0.5;
    }
    let threshold = (1.0 + NOISE_SOFTNESS) + (-NOISE_SOFTNESS - (1.0 + NOISE_SOFTNESS)) * progress;
    let field = ((noise / total - NOISE_LOW) / (NOISE_HIGH - NOISE_LOW)).clamp(0.0, 1.0);
    smoothstep(threshold - NOISE_SOFTNESS, threshold + NOISE_SOFTNESS, field)
}

/// Deterministic pseudo-random seed pair for a given transition generation.
pub(super) fn seed_for(generation: u64) -> (f32, f32) {
    let a = generation.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ (generation >> 17);
    let b = a.wrapping_mul(0xBF58_476D_1CE4_E5B9) ^ (a >> 31);
    let sx = ((a & 0xFFFF) as f32 / 65535.0) * NOISE_SEED_SPAN;
    let sy = ((b & 0xFFFF) as f32 / 65535.0) * NOISE_SEED_SPAN;
    (sx, sy)
}

/// Snapshot of the outgoing track's visuals while bleeding into the incoming track.
#[derive(Clone)]
pub(super) struct Outgoing {
    pub thumbs: Vec<Thumb>,
    pub canvas: Option<TextureHandle>,
    pub blur: Option<TextureHandle>,
}

#[derive(Clone)]
struct BleedState {
    id: String,
    cur_thumbs: Vec<Thumb>,
    cur_canvas: Option<TextureHandle>,
    cur_blur: Option<TextureHandle>,
    prev: Option<Outgoing>,
    started_at: f64,
    progress: f32,
    saw_mix: bool,
    generation: u64,
}

/// Active cover bleed transition for one frame.
pub(super) struct ActiveBleed {
    pub prev: Outgoing,
    pub progress: f32,
    pub seed: (f32, f32),
}

impl ActiveBleed {
    /// How much of the square still covers sit in is there, its shadow included: it comes or
    /// goes with the blend when the other cover is animated. `to_clip`: the new one is.
    pub(super) fn square(&self, to_clip: bool) -> f32 {
        match (self.prev.canvas.is_some(), to_clip) {
            (true, true) => 0.0,
            (true, false) => self.progress,
            (false, true) => 1.0 - self.progress,
            (false, false) => 1.0,
        }
    }
}

/// Tracks the outgoing -> incoming transition for a given UI surface (`key`).
/// Starts a bleed ONLY when `allow_bleed` is true (active AutoMix transition), so manual
/// skips and non-AutoMix playback switch cleanly without bleeding covers together.
#[allow(clippy::too_many_arguments)]
pub(super) fn step(
    ctx: &egui::Context,
    key: &'static str,
    track_id: &str,
    thumbs: &[Thumb],
    live_canvas: Option<&TextureHandle>,
    live_blur: Option<&TextureHandle>,
    mix_progress: Option<f32>,
    allow_bleed: bool,
    now: f64,
) -> Option<ActiveBleed> {
    let id = egui::Id::unique(key);
    let mut state = ctx.data(|d| d.get_temp::<BleedState>(id)).unwrap_or_else(|| BleedState {
        id: track_id.to_owned(),
        cur_thumbs: thumbs.to_vec(),
        cur_canvas: live_canvas.cloned(),
        cur_blur: live_blur.cloned(),
        prev: None,
        started_at: f64::NEG_INFINITY,
        progress: 1.0,
        saw_mix: false,
        generation: 1,
    });

    if state.id != track_id {
        let had_visual = !state.cur_thumbs.is_empty() || state.cur_canvas.is_some();
        if allow_bleed && had_visual {
            state.prev = Some(Outgoing {
                thumbs: std::mem::take(&mut state.cur_thumbs),
                canvas: state.cur_canvas.take(),
                blur: state.cur_blur.take(),
            });
            state.started_at = now;
            state.progress = 0.0;
            state.saw_mix = mix_progress.is_some();
        } else {
            state.prev = None;
            state.started_at = f64::NEG_INFINITY;
            state.progress = 1.0;
            state.saw_mix = false;
        }
        state.id = track_id.to_owned();
        state.cur_thumbs = thumbs.to_vec();
        state.cur_canvas = live_canvas.cloned();
        state.cur_blur = live_blur.cloned();
        state.generation = state.generation.wrapping_add(1);
    } else {
        if let Some(c) = live_canvas {
            state.cur_canvas = Some(c.clone());
        }
        if let Some(b) = live_blur {
            state.cur_blur = Some(b.clone());
        }
        if state.cur_thumbs.is_empty() && !thumbs.is_empty() {
            state.cur_thumbs = thumbs.to_vec();
        }
    }

    let out = if theme::anim_off() || !allow_bleed || state.prev.is_none() {
        state.prev = None;
        state.progress = 1.0;
        state.saw_mix = false;
        None
    } else {
        let next_p = match mix_progress {
            Some(mp) => {
                state.saw_mix = true;
                smoothstep(0.06, 0.94, mp).max(state.progress)
            }
            None if !state.saw_mix && now - state.started_at < MIX_ARM_GRACE_SECS => {
                // Waiting briefly for `AudioCmd::Start` to open the AutoMix ramp: keep
                // outgoing visual steady at 0.0 so the first frame never flashes.
                state.progress
            }
            None => {
                // AutoMix audio blend finished (or was interrupted): settle cleanly over 0.45 s.
                let finish_secs = theme::secs(0.45).max(0.05);
                let step_dt = ctx.input(|i| i.stable_dt as f64).clamp(1.0 / 240.0, 0.1);
                (state.progress + (step_dt / finish_secs) as f32).min(1.0)
            }
        };
        state.progress = next_p;
        if next_p >= 0.999 {
            state.prev = None;
            state.progress = 1.0;
            state.saw_mix = false;
            None
        } else {
            super::pace::repaint_after(ctx, Duration::from_millis(16));
            state.prev.clone().map(|prev| ActiveBleed {
                prev,
                progress: next_p,
                seed: seed_for(state.generation),
            })
        }
    };

    ctx.data_mut(|d| d.insert_temp(id, state));
    out
}

/// Reads the active bleed state updated earlier in the same frame by [`step`].
pub(super) fn peek(ctx: &egui::Context, key: &'static str) -> Option<ActiveBleed> {
    let state = ctx.data(|d| d.get_temp::<BleedState>(egui::Id::unique(key)))?;
    if state.progress >= 0.999 {
        return None;
    }
    state.prev.map(|prev| ActiveBleed {
        prev,
        progress: state.progress,
        seed: seed_for(state.generation),
    })
}

/// Where a still cover is drawn: at `art`, or while it gives way to an animated one, where it was
/// last. The lyrics bar coming and going would resize it.
pub(super) fn still_place(ctx: &egui::Context, key: &'static str, art: Rect, to_clip: bool) -> Rect {
    let id = egui::Id::unique(key);
    if to_clip {
        return ctx.data(|d| d.get_temp(id)).unwrap_or(art);
    }
    ctx.data_mut(|d| d.insert_temp(id, art));
    art
}

/// Resolves a track's album cover thumbnail into an `egui::TextureId` and square UV rect. None
/// while it loads: the outgoing cover stays up meanwhile, rather than a placeholder over it.
pub(super) fn cover_texture(ctx: &egui::Context, thumbs: &[Thumb], size: egui::Vec2, px: u32) -> Option<(TextureId, Rect)> {
    let pick = [180u32, 360, 544, 720, 960, 1200].into_iter().find(|&s| s >= px).unwrap_or(1200);
    let t = crate::model::pick_thumb(thumbs, pick)?;
    let url = crate::model::sized(&t.url, pick);
    match egui::Image::new(url).load_for_size(ctx, size) {
        Ok(egui::load::TexturePoll::Ready { texture }) => Some((texture.id, t.square_uv())),
        _ => None,
    }
}

/// Signed-distance alpha mask for a rounded rectangle at point `p` inside `rect` with `radius`.
fn rounded_rect_alpha(p: Pos2, rect: Rect, radius: f32) -> f32 {
    if radius <= 0.5 {
        return 1.0;
    }
    let r = radius.min(rect.width() * 0.5).min(rect.height() * 0.5);
    let c = rect.center();
    let half = rect.size() * 0.5 - egui::vec2(r, r);
    let dx = (p.x - c.x).abs() - half.x;
    let dy = (p.y - c.y).abs() - half.y;
    let dist = dx.max(0.0).hypot(dy.max(0.0)) + dx.max(dy).min(0.0) - r;
    (0.5 - dist).clamp(0.0, 1.0)
}

/// Paints `tex_id` into `rect` modulated by the organic 3-octave value-noise bleed mask,
/// optional rounded-corner SDF mask, and optional horizontal widescreen feathering.
#[allow(clippy::too_many_arguments)]
pub(super) fn paint_bleed_mesh(
    painter: &egui::Painter,
    rect: Rect,
    tex_id: TextureId,
    uv: Rect,
    progress: f32,
    seed: (f32, f32),
    tint: Color32,
    radius: f32,
    feathered: bool,
) {
    let progress = progress.clamp(0.0, 1.0);
    if progress <= 0.001 || tint.a() == 0 {
        return;
    }
    let grid: usize = if radius > 0.5 { 24 } else { 20 };
    let stride = grid + 1;
    let mut mesh = egui::Mesh::with_texture(tex_id);
    mesh.vertices.reserve(stride * stride);
    mesh.indices.reserve(grid * grid * 6);

    for iy in 0..=grid {
        let fy = iy as f32 / grid as f32;
        let y = rect.top() + rect.height() * fy;
        let v = uv.top() + uv.height() * fy;
        for ix in 0..=grid {
            let fx = ix as f32 / grid as f32;
            let x = rect.left() + rect.width() * fx;
            let u = uv.left() + uv.width() * fx;
            let mut a = reveal_coverage(fx, fy, progress, seed);
            if feathered {
                let f = 0.09f32;
                let edge = if fx < f {
                    fx / f
                } else if fx > 1.0 - f {
                    (1.0 - fx) / f
                } else {
                    1.0
                };
                a *= edge.clamp(0.0, 1.0);
            }
            if radius > 0.5 {
                a *= rounded_rect_alpha(pos2(x, y), rect, radius);
            }
            mesh.vertices.push(egui::epaint::Vertex {
                pos: pos2(x, y),
                uv: pos2(u, v),
                color: tint.gamma_multiply(a),
            });
        }
    }

    for iy in 0..grid {
        for ix in 0..grid {
            let tl = (iy * stride + ix) as u32;
            let tr = tl + 1;
            let bl = ((iy + 1) * stride + ix) as u32;
            let br = bl + 1;
            mesh.add_triangle(tl, bl, tr);
            mesh.add_triangle(tr, bl, br);
        }
    }
    painter.add(mesh);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reveal_coverage_is_zero_at_start_one_at_end_and_monotonic_across_progress() {
        let seed = seed_for(42);
        for &(u, v) in &[(0.1, 0.2), (0.5, 0.5), (0.85, 0.75)] {
            assert_eq!(reveal_coverage(u, v, 0.0, seed), 0.0);
            assert_eq!(reveal_coverage(u, v, 1.0, seed), 1.0);
            let mut prev = 0.0f32;
            for step in 0..=20 {
                let cur = reveal_coverage(u, v, step as f32 / 20.0, seed);
                assert!(cur >= prev - 1e-6, "non-monotonic at ({u},{v}): {prev} -> {cur}");
                prev = cur;
            }
        }
    }

    #[test]
    fn a_still_covers_square_comes_and_goes_with_the_blend_beside_an_animated_one() {
        let ctx = egui::Context::default();
        let clip = ctx.load_texture("clip", egui::ColorImage::filled([1, 1], Color32::WHITE), Default::default());
        let square = |canvas: Option<&TextureHandle>, to_clip| {
            let prev = Outgoing { thumbs: Vec::new(), canvas: canvas.cloned(), blur: None };
            ActiveBleed { prev, progress: 0.25, seed: (0.0, 0.0) }.square(to_clip)
        };
        assert_eq!(square(Some(&clip), false), 0.25);
        assert_eq!(square(None, true), 0.75);
        assert_eq!(square(None, false), 1.0);
        assert_eq!(square(Some(&clip), true), 0.0);
    }

    #[test]
    fn reveal_coverage_varies_organically_across_the_artwork_at_midpoint() {
        let seed = seed_for(7);
        let mut lo = 1.0f32;
        let mut hi = 0.0f32;
        for iy in 0..10 {
            for ix in 0..10 {
                let c = reveal_coverage(ix as f32 / 9.0, iy as f32 / 9.0, 0.5, seed);
                lo = lo.min(c);
                hi = hi.max(c);
            }
        }
        assert!(hi - lo > 0.25, "expected organic spatial variation at midpoint, got {lo}..{hi}");
    }
}
