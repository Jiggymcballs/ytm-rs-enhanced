---
name: lyric-fx
description: Designs, builds, and tunes the reactive keyword-driven lyric effects on the desktop Canvas Stage karaoke bar in src/ui/lyric_fx.rs. Use when adding or polishing an effect (sun, wave, stars, heart, disintegrate, float, world), changing keyword lists, tuning particles, glow, easing or colors, or reviewing how the effects look. Not for the full lyrics panel, the mini player, or lyric providers.
---

# Lyric effects for the Canvas Stage bar

## Scope (hard limits)
- Only the desktop Canvas Stage bar: `stage_karaoke_bar` using `app.stage_lyric_view`. Effects are an opt-in flag on the karaoke `View` that only that function sets. Never change behavior of `lyrics_panel`, `card_lyrics`, `pill_lyrics`, `video_line_pill`, or the portrait mini player (`allow_effects = false`).
- Do not touch `lyrics-server/`, `DiskCache::VERSION`, `src/lyrics.rs`, or add crate dependencies. Ask first if one seems necessary.
- In code, comments, and commits never name other apps, devices, or brands. UI strings use `tr!` with American English IDs in `locales/en-US/`.
- Effects never take pointer input. The chevron and bar hover/click stay untouched.
- Every hook in `karaoke.rs` must be inert (no work, no allocation) when effects are off.

## Taste guardrails (approved earlier; do not weaken)
- The setting `lyric_effects` defaults to OFF.
- One effect kind per line, chosen from a single priority array. Cooldown after an effect line: at least 2 plain lines AND 8 s of song time. This keeps it from firing on every song; never remove it to make a demo look busier.
- Priority: effects triggered by very common words (love, night, sing, end, gone, break) must not suppress effects triggered by rarer words on the same line. The initial approved order is Heart > Sun > World > Stars > Wave > Float > Disintegrate. If you change it, say so in the report with a before/after example line and update its test.
- English keyword matching only; skip lines whose language metadata is known to be non-English.
- Animation speed Off (`theme::anim_off()`): no particles, noise, rotation, anticipation, or smear. Keep static tint, scrim, and motif.
- Pause freezes and fades effects. Seek or track change clears particles, closes the gap, resets one-shot gates, and fires no bursts for skipped words. Hidden or minimized window: draw nothing.
- Restraint: one hero moment per line, secondary elements at 30 percent intensity or less, nothing outlives its line, lyric text stays the brightest and most legible thing on screen. Opaque shapes never cover glyphs.

## Feedback loop (build this first, use it for every change)
Effects cannot be judged from code. Before polishing anything, make sure this exists, under the Cargo feature `fx-preview` (default off, compiled out of normal builds; NOT debug_assertions, because the app is tested in release):
1. Deterministic time: effects are functions of (seconds since trigger, per-effect seed). Prefer closed-form particle motion (position from spawn time, velocity, drag, gravity) over frame-by-frame integration, so any moment can be reproduced exactly.
2. Preview mode: `YTM_LYRIC_FX_PREVIEW=1` plus a key to step through every effect on showcase lines (include a multi-keyword line). Check the shortcut does not collide with existing ones.
3. Capture mode: `YTM_LYRIC_FX_CAPTURE=<dir>` renders each effect at t = 0.05, 0.15, 0.4, 0.9, and 1.6 s after trigger over three backgrounds (near-black; mid-tone; saturated stripes of cyan, magenta, green, and yellow, which is the worst case for legibility) and writes PNGs plus one contact sheet per effect. Use egui's screenshot facility if this repo's egui version offers it; otherwise say what blocks it.
4. Stats overlay in preview: particle count, vertex count, and effect paint time per frame.
If you can view images, look at the contact sheets and fix what you see before reporting. If not, produce them anyway; the user will review them. Never claim an effect looks good without a capture.

## Rendering standards
1. Two depth slots: atmosphere behind the text (halos, rays, wave ribbon, motif backings) and sparks in front (particles, glints, rings). Both are clipped to `fx_clip`, with a 6 px alpha fade before the top and bottom edges so nothing reaches the title, buttons, or player bar.
2. Smooth glow: triangle-fan radial blooms and vertex-feathered ribbons, not stacked flat circles (they band). Additive blending: premultiplied color with alpha 0 adds light. Verify once in preview that the renderer honors it. Use additive only for small hot cores; it washes out over bright video, so the dark scrim and calibrated low-alpha layers carry the rest.
3. Timing: every trigger uses a three-phase envelope: a hit of 0.07 to 0.14 s with slight overshoot, a readable sustain, then an exponential tail. No flat linear fades. On word-synced lyrics only, an anticipation ramp of up to 0.08 s before the word is allowed. On the hit, flare toward near-white, then settle into the saturated palette.
4. Per-glyph work (ripple, bounce, crumble, specular sweep) keeps displacement capped so a word never collides with its neighbor, and keeps the baseline stable except for Float.
5. Vary particle silhouettes: streaks aligned to velocity, tumbling quads, shards, rings, crescents, 4-point glints, notes, embers. Organic motion comes from deterministic hash noise (no RNG allocation). Electrical or glitch noise steps at 18 to 24 Hz; fire, smoke, and water evaluate smoothly.
6. Hero motifs in the split gap stay inside `bar.height()` so the clip never cuts them off.
7. Use existing helpers in `lyric_fx.rs` (envelopes, noise, radial glow, ribbons, burst gate). If one does not exist, add it once, shared, not per effect.

## Direction per effect (starting point; tune with captures)
- Sun: core #FFC857 with a white-hot flare on the hit. 12 tapered rays, alternating long and short, rotating slowly, breathing about every 1.2 s. A thin horizontal lens streak. Warm sparkles rising on noise.
- Wave: #4FD1E8 with #A8F0FF highlights. Two phase-offset sine ribbons under the text, amplitude following the envelope, foam specks on crests. "rush" gets a baseline-anchored shear and a short leftward trail. Faint speed lines near the bar edges.
- Stars: #FFE08A. Twinkling 4-point glints with per-star phase offsets, one hero star with a long cross flare on the keyword, and at most one shooting streak per effect line.
- Heart: #FF5C8A. A dotted heart outline from a parametric heart curve (about 28 dots) that draws on over about 0.35 s, then a double-beat pulse. A few small hearts rising with sway.
- Disintegrate: glyphs desaturate to gray and dissolve with a noise-threshold mask. Shards and embers drift down and away under light gravity. Letter offset capped at about 2 px.
- Float: lift 5 to 6 px with a soft overshoot, held for the rest of the line, plus a +-1 px slow bob. Pink-to-white vertical gradient. A few feather-like particles drifting up.
- World: #7CC4FF. A halo disc in the gap with a thin orbit ring and one small orbiting point, slow rotation. Frost glints for ice and cold.

## Performance budget
- Zero heap allocation per frame in steady state. The particle pool is fixed capacity (`MAX_PARTICLES`, currently 120; raising it needs a stated reason).
- Glow textures are baked once per word and color, never during a sweep. Effect glow keys use a distinct non-zero tag (`0x8000_0000 | fx_tag`) so they never alias normal glow entries.
- Target: effect painting under 0.5 ms per frame in release on the dev machine and under about 4,000 vertices per frame. Report measured numbers from the preview overlay.
- Request repaints only while particles, a gap transition, or an effect tail are active.

## Keywords
- Exact match after lowercasing and stripping punctuation and apostrophe suffixes. No substring matching.
- Zero overlap between effects, enforced by a unit test.
- Adding words needs a unit test, a note on likely false positives, and avoidance of very common words. Keep each effect to about 12 words or fewer.

## Checklist for every effect change
1. Enum entry, keywords, priority position, and tests: classification, selection, cooldown, split gap if used, one-shot gating, particle cap, View default off.
2. Preview and capture entries, including a multi-keyword line.
3. Honors anim_off, pause, seek, and hidden window.
4. Verify: `cargo clippy --locked --all-targets -- -D warnings` and `cargo test --locked`, each both with and without `--features fx-preview`.
5. Report: files changed, tests added, capture sheet paths, measured paint time and vertex count, keyword false positives, and what you could not verify (state plainly if you cannot see or run the GUI).
Work on one effect per change, then stop for review.

## Automated UI Screenshot Verification (Debug Only)
Use `/ui-shots` (`.agents/skills/ui-shots/SKILL.md`) to capture and inspect rendered UI screenshots via `src/ui/debug_shots.rs`.