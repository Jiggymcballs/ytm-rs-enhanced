---
name: fx-polish
description: Exhaustive art-direction and QA playbook for auditing, scoring, polishing, upgrading, or reworking existing lyric effects in src/ui/lyric_fx.rs and src/ui/karaoke.rs, fixing effect anchoring/composition/clipping bugs, or when the user invokes /fx-polish.
---

# Lyric FX Art-Direction & Polish Playbook (`fx-polish`)

Use this skill whenever auditing, scoring, upgrading, or reworking **existing** lyric effects on the desktop Canvas Stage bar in `src/ui/lyric_fx.rs` and `src/ui/karaoke.rs`. For building brand-new effects or checking keyword rules, see `.agents/skills/lyric-fx/SKILL.md`. For capturing real GPU-rendered screenshots, follow `.agents/skills/ui-shots/SKILL.md`.

## 1. Core Art-Direction Standard (Non-Negotiable)

- **Recognizable silhouettes over blobs:** Every hero motif must read unmistakably in a single still frame — e.g., a shaded crescent moon with subtle dark earthshine, a layered atmospheric globe with soft horizon scatter, distinct varied-size translucent hearts with crisp lobes — never smeared pills, generic ovals, flat discs, or muddy blobs.
- **Minimum 3-pass depth per hero motif:**
  1. **Atmosphere pass:** wide, ultra-soft radial haze or feathered bloom that melts smoothly into the glass surface.
  2. **Body & silhouette pass:** shaped gradient body, crisp vector silhouette, layered contour, or subtle directional rim light.
  3. **Specular pass:** tight high-value specular core, crisp inner highlight, or pinpoint 4-point cross-star glints.
  Never ship a single flat circle, hard disc, uniform ring stroke, or one-layer radial burst.
- **Full-bar spatial staging & breathing room:** Never leave the right half of the glass bar dead on short lyrics. Keep tight word-level glow anchored directly to the trigger word, while distributing secondary atmosphere, blooms, streaks, and ambient particles across the full `bar.width()` with balanced left/center/right composition and soft outer-bleed feathering.
- **Multi-trigger spatial separation:** When 2–3 keywords fire on the same line (e.g., `world` + `moon` + `sun`), separate their hero silhouettes spatially (e.g., upper-left, center-back, upper-right, or subtle outer-bleed offsets) so shapes complement each other instead of piling onto one spot or covering glyphs.
- **Verb-matched motion physics:** Direction, velocity, and drag must literally match the word's physics:
  - Falling / precipitation (`fall`, `rain`, `tears`): thin angled/vertical droplet trails falling straight down with soft bottom mist feathering and subtle ripples.
  - Speed / motion (`run`, `fast`, `speed`, `rush`): horizontal motion-echo speed streaks and directional shear aligned to travel.
  - Buoyant / rising (`heart`, `darling`, `smoke`, `ember`, `fire`, `float`): slow buoyant upward drift with gentle horizontal sway and varied size/alpha.
  - Cosmic / celestial (`moon`, `sun`, `stars`, `galaxy`, `world`, `blackhole`): slow orbital, breathing, or gentle radial drift.
- **Typography & color harmony:** Keyword tints stay vibrant yet controlled with soft feathered glow that enhances legibility (soft white-hot cores fading into colored coronas, never harsh neon washout over letters). Unsung future words stay completely hidden (`alpha == 0.0`) with zero premature flare or ghost glow. Zero vertical pop on word reveal (pure-opacity fade-in); zero split gaps.

## 2. Anchoring, Compositing & Lifecycle Invariants

- **Exact slot-Y anchoring:** Every word-anchored motif, burst, and ambient emitter MUST resolve from the **actual rendered rect of its own word and slot (`0`, `1`, or `2`)** — never fall back to slot 0's Y, a stale prior-frame rect, or `bar.center()` when the trigger word sits on slot 1 or slot 2. Defer bursts by 1 frame if a word's screen rect has not been recorded yet.
- **Page-layer lock:** Earlier `page_layers` stay anchored to their own line's slot rect (refreshed via `begin_page_layer_paint` / `record_page_layer_word_rect` on layout shifts/resizes) until the 3-line page clears, then fade smoothly together over `0.34 s`.
- **Soft edge feathering (no hard clips):** All glows, rings, ticks, streaks, mist layers, and particles must fade cleanly to `0.0` alpha before touching `fx_clip` bounds (top, bottom, left, right). Never expose a hard bottom mist shelf or flat circular dial cutoff.
- **Chrome clearance & lanes:**
  - `BackdropRight` motifs cleanly fade/hide the right-side `>` chevron while visible or decaying.
  - `BackdropRight` is single-owner: a newer right-edge motif smoothly cross-fades out the previous owner (including chronologically on the same line when the later word is reached).
  - `FullBarSweep` and full-bar atmospheric washes cross-fade to the newest dominant wash with combined scrim alpha capped so stacked sweeps never turn muddy.
  - `WordAnchored` motifs stack freely on their own keyword rects (earlier slots softly dimmed so the active line reads clearest).
  - Particle emission scaling stays active when 2+ concurrent FX run so visuals remain crisp and uncluttered.
- **Safety & settings compliance:** Respect `FxIntensity` cooldown tiers (while preserving same-page echo behavior), `reduced_motion` / animations-off (instant transitions, zero particles/noise/rotation), `seek` / track-change hard clears, and zero `save_to` side effects during screenshot captures.

## 3. 6-Category Scoring Rubric (1–5 per Effect)

Score every effect in the batch honestly **before** and **after** editing:

| # | Category | What 5/5 Looks Like |
| :- | :--- | :--- |
| 1 | **Silhouette & Recognizability** | Unmistakable hero silhouette in a single still frame; zero blobs, ovals, or smeared pills. |
| 2 | **Depth & Multi-Pass Layering** | Clear 3-pass depth (soft atmospheric haze + shaped gradient body/rim + crisp specular/glint core). |
| 3 | **Full-Bar Composition & Multi-Trigger Separation** | Balanced left/center/right presence on short lines; co-occurring triggers complement without piling up. |
| 4 | **Verb-Matched Motion Physics & Decay** | Trajectory, drag, sway, and fade tail literally match the keyword; smooth `0.34 s` page-clear decay. |
| 5 | **Typography Legibility & Color Harmony** | Crisp white/tinted letters over controlled glow; zero washout, zero premature flare on unsung words. |
| 6 | **Anchoring Accuracy, Edge Feather & Cleanliness** | Locked to the exact word/slot rect across slots 0/1/2; zero hard clips, chevron overlaps, or dead seams. |

**Pass bar:** Every effect in the batch must score **>= 4/5 on all 6 categories**, with zero hard clips, zero wrong-slot anchors, zero smeared primitives, and zero washed-out letters.

## 4. Mandatory Polish Loop (Max 8–10 Effects Per Batch)

Never rush all 50 effects in one pass; cap each batch at **8–10 effects** so every effect receives deliberate visual craft.

1. **Read the real code in full:** Inspect the actual `EffectKind` enum and each target effect's matcher, word override, `mid_back` / foreground painter, anchor helper, and burst/ambient spawner in `src/ui/lyric_fx.rs` (and `src/ui/karaoke.rs` if slot/layout anchoring is involved). Never guess names or behavior.
2. **Capture before screenshots:** Follow `.agents/skills/ui-shots/SKILL.md` to capture baseline PNGs for every effect in the batch (include slot-2 anchor and multi-trigger checks when relevant).
3. **Score before & plan:** Score every effect in the batch (1–5 across all 6 categories) and list concrete visual flaws plus an exact layer-by-layer rework plan before editing.
4. **Implement cleanly:** Apply the upgrades in `src/ui/lyric_fx.rs` (and `src/ui/karaoke.rs` only if anchoring/layout requires it). Remove any dead legacy painter helpers left behind. Keep `src/ui/mini.rs`, `lyrics-server/`, `src/lyrics.rs`, `DiskCache::VERSION`, `Cargo.toml`, and `Cargo.lock` completely untouched.
5. **Run checks:** Ensure both pass cleanly:
   - `cargo clippy --locked --all-targets -- -D warnings`
   - `cargo test --locked`
6. **Capture after screenshots & inspect EVERY PNG:** Re-run `/ui-shots` (per `.agents/skills/ui-shots/SKILL.md`) and visually inspect **every** PNG in the batch — never rubber-stamp. If any effect falls below `4/5` on any category or shows clipping, smears, an empty right half, weak contrast, or wrong slot Y, fix and re-capture until it passes.
7. **Commit locally & report scorecard:** Commit the batch locally on the active feature branch (never push or touch `main`) and output a compact scorecard table:

   | Effect | Before (6 scores / avg) | After (6 scores / avg) | Key Upgrade |
   | :--- | :--- | :--- | :--- |

## 5. Anti-Slop Guardrails

- Point to `.agents/skills/ui-shots/SKILL.md` for screenshot capture commands — do not duplicate PowerShell boilerplate here.
- Never modify `.agents/skills/lyric-fx/SKILL.md`.
- Never invent effect names, keywords, or visual claims without reading the code and inspecting the rendered PNGs.
- Never skip visually inspecting an effect's before/after screenshot.
- Never leave duplicate, shadowed, or unused painter helpers behind after reworking an effect.
