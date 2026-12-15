//! Damped harmonic spring animation engine for fluid, bouncy `egui` UI motion.
//!
//! Each spring stores `(pos, vel, last_time)` in `egui`'s per-context temporary memory keyed
//! by `egui::Id`, advances via sub-stepped semi-implicit Euler integration for frame-rate
//! independence, and requests repaints strictly while moving (0% idle CPU cost).

use std::time::Duration;

use egui::Id;

/// Spring stiffness and damping constants.
#[derive(Clone, Copy, Debug)]
pub struct SpringConfig {
    pub stiffness: f32,
    pub damping: f32,
}

impl SpringConfig {
    /// Expressive elastic bounce (~20–21% overshoot, crisp settle):
    /// nav pill, album card lift, play FAB pop, row hover lift, popovers, Now Playing.
    pub const BOUNCY: Self = Self { stiffness: 300.0, damping: 15.5 };
    /// Silky organic glide with a gentle spring settle (~8% overshoot):
    /// drawers, panels, accent color transitions.
    pub const GLIDE: Self = Self { stiffness: 220.0, damping: 18.5 };
    /// Punchy micro-interactions (~15% overshoot, fast settle):
    /// button press/release pop, toggles, chips, nav slider, hover highlights.
    pub const SNAPPY: Self = Self { stiffness: 420.0, damping: 21.0 };
}

#[derive(Clone, Copy, Debug)]
struct SpringState {
    pos: f32,
    vel: f32,
    target: f32,
    last_time: f64,
    last_frame: u64,
    moving: bool,
}

impl SpringState {
    /// Integrates one step toward `target` using sub-steps so low FPS or high speed multipliers
    /// never destabilize.
    fn step(&mut self, target: f32, dt: f32, cfg: SpringConfig) -> bool {
        let clamped_dt = dt.clamp(0.0, 0.25);
        if clamped_dt <= 0.0 {
            self.moving = (self.pos - target).abs() > 0.0008 || self.vel.abs() > 0.005;
            return self.moving;
        }
        // Sub-step at <= 8 ms intervals so high stiffness and 4x speed stay unconditionally stable.
        let steps = ((clamped_dt / 0.008).ceil() as usize).clamp(1, 32);
        let h = clamped_dt / steps as f32;
        for _ in 0..steps {
            let force = (target - self.pos) * cfg.stiffness - self.vel * cfg.damping;
            self.vel += force * h;
            self.pos += self.vel * h;
        }
        if (self.pos - target).abs() < 0.0008 && self.vel.abs() < 0.005 {
            self.pos = target;
            self.vel = 0.0;
            self.moving = false;
            false
        } else {
            self.moving = true;
            true
        }
    }
}

fn moving_frame_id() -> Id {
    Id::unique("spring-moving-frame")
}

/// Whether any spring was actively moving on the last rendered frame.
pub fn any_moving(ctx: &egui::Context) -> bool {
    let now = ctx.cumulative_frame_nr();
    ctx.data(|d| d.get_temp::<u64>(moving_frame_id())).is_some_and(|f| f + 1 >= now)
}

/// Whether a specific named spring is still actively moving toward its target.
pub fn is_moving(ctx: &egui::Context, id: Id) -> bool {
    ctx.data(|d| d.get_temp::<SpringState>(id)).is_some_and(|s| s.moving)
}

/// Reads a spring's current position without stepping it or stamping `last_frame`.
/// Use for read-only observers that may run before shortcuts or layout update the target.
pub fn peek(ctx: &egui::Context, id: Id, default: f32) -> f32 {
    ctx.data(|d| d.get_temp::<SpringState>(id)).map_or(default, |s| s.pos)
}

/// Advances a named scalar spring toward `target` and returns its current value.
///
/// Respects the global animation speed (`theme::anim_speed` / `theme::anim_off()`); when
/// animations are off, snaps directly to `target`. Safe to call multiple times in the same
/// frame (deduplicates same-target queries while still responding immediately if the target
/// changes mid-frame) and guards against `dt` spikes after idle/unminimize.
pub fn animate_id(ctx: &egui::Context, id: Id, target: f32, cfg: SpringConfig) -> f32 {
    animate_id_with_speed(
        ctx,
        id,
        target,
        cfg,
        crate::theme::anim_off() || crate::theme::speed() <= 0.001,
        crate::theme::anim_speed(),
    )
}

fn animate_id_with_speed(
    ctx: &egui::Context,
    id: Id,
    target: f32,
    cfg: SpringConfig,
    anim_off: bool,
    anim_speed: f32,
) -> f32 {
    let (now, predicted_dt) = ctx.input(|i| (i.time, i.predicted_dt));
    let frame_nr = ctx.cumulative_frame_nr();
    if anim_off {
        ctx.data_mut(|d| {
            d.insert_temp(
                id,
                SpringState { pos: target, vel: 0.0, target, last_time: now, last_frame: frame_nr, moving: false },
            );
        });
        return target;
    }
    let scale = anim_speed.clamp(0.25, 4.0);
    let mut state = match ctx.data(|d| d.get_temp::<SpringState>(id)) {
        Some(s) => s,
        None => {
            let init = SpringState {
                pos: target,
                vel: 0.0,
                target,
                last_time: now,
                last_frame: frame_nr,
                moving: false,
            };
            ctx.data_mut(|d| d.insert_temp(id, init));
            return target;
        }
    };
    // Avoid double-stepping when shared springs (e.g. `open_spring`, `smooth_accent`,
    // `np-stage-focus-spring`) are queried multiple times in the same frame with the same target.
    // If the target changed mid-frame (e.g. a shortcut toggled it), fall through and step once.
    let same_frame = state.last_frame == frame_nr;
    if same_frame && (state.target - target).abs() <= 1e-4 {
        if state.moving {
            ctx.data_mut(|d| d.insert_temp(moving_frame_id(), frame_nr));
            ctx.request_repaint_after(Duration::from_millis(8));
        }
        return state.pos;
    }
    let raw_dt = (now - state.last_time).max(0.0) as f32;
    // After idle, unminimize, widget re-appearance, or a mid-frame target change, step by one
    // smooth frame instead of teleporting 50 ms forward on the first frame.
    let base_dt = if same_frame || !state.moving || raw_dt > 0.1 {
        if (state.pos - target).abs() > 0.0008 || state.vel.abs() > 0.005 {
            predicted_dt.clamp(1.0 / 240.0, 1.0 / 60.0)
        } else {
            0.0
        }
    } else {
        raw_dt.clamp(0.0, 0.05)
    };
    state.target = target;
    state.last_time = now;
    state.last_frame = frame_nr;
    let moving = state.step(target, base_dt * scale, cfg);
    ctx.data_mut(|d| {
        d.insert_temp(id, state);
        if moving {
            d.insert_temp(moving_frame_id(), frame_nr);
        }
    });
    if moving {
        ctx.request_repaint_after(Duration::from_millis(8));
    }
    state.pos
}

/// Convenience helper for animating a boolean (`0.0` .. `1.0`, overshoots cleanly on `BOUNCY`).
pub fn animate_bool(ctx: &egui::Context, id: Id, on: bool, cfg: SpringConfig) -> f32 {
    animate_id(ctx, id, if on { 1.0 } else { 0.0 }, cfg)
}

/// Resets a spring to `initial` with zero velocity so it immediately springs toward a new target.
pub fn impulse_from(ctx: &egui::Context, id: Id, initial: f32) {
    let now = ctx.input(|i| i.time);
    ctx.data_mut(|d| {
        d.insert_temp(
            id,
            SpringState { pos: initial, vel: 0.0, target: initial, last_time: now, last_frame: u64::MAX, moving: false },
        );
    });
}

/// Parks a spring cleanly at `value` with zero velocity (use when early-returning a closed
/// popover/sheet so stale velocity never carries into its next open).
pub fn settle(ctx: &egui::Context, id: Id, value: f32) {
    let now = ctx.input(|i| i.time);
    let frame_nr = ctx.cumulative_frame_nr();
    ctx.data_mut(|d| {
        d.insert_temp(
            id,
            SpringState { pos: value, vel: 0.0, target: value, last_time: now, last_frame: frame_nr, moving: false },
        );
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bouncy_spring_overshoots_and_converges() {
        let mut s = SpringState { pos: 0.0, vel: 0.0, target: 1.0, last_time: 0.0, last_frame: 0, moving: true };
        let mut max_pos = 0.0f32;
        let mut moving = true;
        for _ in 0..180 {
            moving = s.step(1.0, 1.0 / 60.0, SpringConfig::BOUNCY);
            max_pos = max_pos.max(s.pos);
            if !moving {
                break;
            }
        }
        assert!(max_pos > 1.18, "expected lively bouncy overshoot, got {max_pos}");
        assert!(!moving, "spring should settle within 3s");
        assert!((s.pos - 1.0).abs() < 1e-4);
    }

    #[test]
    fn glide_spring_converges_smoothly_without_wild_overshoot() {
        let mut s = SpringState { pos: 0.0, vel: 0.0, target: 1.0, last_time: 0.0, last_frame: 0, moving: true };
        let mut max_pos = 0.0f32;
        for _ in 0..180 {
            s.step(1.0, 1.0 / 60.0, SpringConfig::GLIDE);
            max_pos = max_pos.max(s.pos);
        }
        assert!(max_pos < 1.12, "glide should stay controlled, got {max_pos}");
        assert!((s.pos - 1.0).abs() < 1e-3);
    }

    #[test]
    fn animate_id_with_moving_spring_does_not_deadlock_ctx() {
        let ctx = egui::Context::default();
        let id = Id::unique("test-spring-moving");
        impulse_from(&ctx, id, 0.0);
        let v = animate_id(&ctx, id, 1.0, SpringConfig::BOUNCY);
        assert!(v.is_finite());
        assert!(any_moving(&ctx));
    }

    #[test]
    fn duplicate_same_frame_calls_do_not_double_step() {
        let ctx = egui::Context::default();
        let id = Id::unique("test-spring-dup");
        impulse_from(&ctx, id, 0.0);
        let first = animate_id(&ctx, id, 1.0, SpringConfig::BOUNCY);
        let second = animate_id(&ctx, id, 1.0, SpringConfig::BOUNCY);
        assert_eq!(first, second, "same-frame calls must return identical value");
    }

    #[test]
    fn target_change_mid_frame_is_not_delayed() {
        let ctx = egui::Context::default();
        let id = Id::unique("test-spring-mid-frame-toggle");
        let raw = egui::RawInput { time: Some(0.0), predicted_dt: 1.0 / 60.0, ..Default::default() };
        let mut out = ctx.run_ui(raw, |_| {
            assert_eq!(peek(&ctx, id, 0.0), 0.0);
            assert_eq!(animate_id(&ctx, id, 0.0, SpringConfig::BOUNCY), 0.0);
            // Mid-frame target toggle (e.g. shortcut opened sheet after earlier query).
            let moved = animate_id(&ctx, id, 1.0, SpringConfig::BOUNCY);
            assert!(moved > 0.0 && moved < 0.15, "expected immediate first step on target change, got {moved}");
            assert_eq!(peek(&ctx, id, 0.0), moved);
        });
        out.textures_delta.clear();
    }

    #[test]
    fn idle_gap_does_not_teleport_on_first_active_frame() {
        let ctx = egui::Context::default();
        let id = Id::unique("test-spring-idle-gap");
        let step_at = |time: f64, target: f32| {
            let mut val = 0.0;
            let raw = egui::RawInput { time: Some(time), predicted_dt: 1.0 / 60.0, ..Default::default() };
            let mut out = ctx.run_ui(raw, |_| {
                val = animate_id(&ctx, id, target, SpringConfig::BOUNCY);
            });
            out.textures_delta.clear();
            val
        };
        assert_eq!(step_at(0.0, 0.0), 0.0);
        // Simulate 10 seconds idle, then trigger hover.
        let v = step_at(10.0, 1.0);
        assert!(v > 0.0 && v < 0.12, "expected smooth single-frame start after idle, got {v}");
    }

    #[test]
    fn anim_off_snaps_immediately_and_clears_moving() {
        let ctx = egui::Context::default();
        let id = Id::unique("test-spring-anim-off");
        let run = |time: f64, f: &mut dyn FnMut()| {
            let raw = egui::RawInput { time: Some(time), predicted_dt: 1.0 / 60.0, ..Default::default() };
            let mut out = ctx.run_ui(raw, |_| f());
            out.textures_delta.clear();
        };
        // Start from 0.0 with animations off: must snap directly to 1.0 and stay idle.
        run(0.0, &mut || {
            impulse_from(&ctx, id, 0.0);
            let v = animate_id_with_speed(&ctx, id, 1.0, SpringConfig::BOUNCY, true, crate::theme::ANIM_OFF);
            assert_eq!(v, 1.0);
            assert!(!any_moving(&ctx), "anim_off must not mark springs moving");
            let state = ctx.data(|d| d.get_temp::<SpringState>(id)).unwrap();
            assert_eq!(state.vel, 0.0);
            assert!(!state.moving);
        });
        // Even if a spring was mid-flight, enabling anim_off snaps to target with zero velocity.
        run(1.0 / 60.0, &mut || {
            impulse_from(&ctx, id, 0.0);
            let moved = animate_id_with_speed(&ctx, id, 1.0, SpringConfig::BOUNCY, false, 1.0);
            assert!(moved > 0.0 && moved < 1.0);
            assert!(any_moving(&ctx));
        });
        run(2.0 / 60.0, &mut || {
            let snapped = animate_id_with_speed(&ctx, id, 0.0, SpringConfig::BOUNCY, true, crate::theme::ANIM_OFF);
            assert_eq!(snapped, 0.0);
            let state = ctx.data(|d| d.get_temp::<SpringState>(id)).unwrap();
            assert_eq!(state.vel, 0.0);
            assert!(!state.moving);
        });
        // Two frames later (past `f + 1 >= now`), global `any_moving` is clear.
        run(3.0 / 60.0, &mut || {});
        assert!(!any_moving(&ctx), "any_moving should clear once anim_off snapped all springs");
    }

    #[test]
    fn high_anim_speed_scales_convergence_rate() {
        let frames_to_settle = |speed: f32| -> usize {
            let ctx = egui::Context::default();
            let id = Id::unique("test-spring-speed");
            let dt = 1.0 / 60.0;
            let mut settled_at = None;
            for i in 0..240 {
                let raw = egui::RawInput { time: Some(i as f64 * dt), predicted_dt: dt as f32, ..Default::default() };
                let mut out = ctx.run_ui(raw, |_| {
                    if i == 0 {
                        impulse_from(&ctx, id, 0.0);
                    }
                    let v = animate_id_with_speed(&ctx, id, 1.0, SpringConfig::BOUNCY, false, speed);
                    assert!(v.is_finite(), "spring diverged at frame {i} for speed {speed}: {v}");
                    let st = ctx.data(|d| d.get_temp::<SpringState>(id)).unwrap();
                    if !st.moving && settled_at.is_none() {
                        settled_at = Some(i);
                    }
                });
                out.textures_delta.clear();
                if settled_at.is_some() {
                    break;
                }
            }
            settled_at.expect("spring should converge within 4s")
        };
        let f1 = frames_to_settle(1.0);
        let f4 = frames_to_settle(4.0);
        // 4x speed should converge ~4x faster (not throttled by an old post-scale 0.05s dt clamp).
        assert!(
            f4 * 3 <= f1,
            "expected 4x anim_speed to settle at least 3x faster than 1x (1x={f1} frames, 4x={f4} frames)"
        );
    }

    #[test]
    fn peek_does_not_step_or_stamp_last_time() {
        let ctx = egui::Context::default();
        let id = Id::unique("test-spring-peek");
        let run = |time: f64, f: &mut dyn FnMut()| {
            let raw = egui::RawInput { time: Some(time), predicted_dt: 1.0 / 60.0, ..Default::default() };
            let mut out = ctx.run_ui(raw, |_| f());
            out.textures_delta.clear();
        };
        assert_eq!(peek(&ctx, id, 0.42), 0.42);
        run(1.0, &mut || {
            impulse_from(&ctx, id, 0.0);
            let v = animate_id_with_speed(&ctx, id, 1.0, SpringConfig::BOUNCY, false, 1.0);
            assert!(v > 0.0);
        });
        let before = ctx.data(|d| d.get_temp::<SpringState>(id)).unwrap();
        // Peek on a later frame must not step pos/vel or overwrite last_time/last_frame.
        run(1.0 + 1.0 / 60.0, &mut || {
            assert_eq!(peek(&ctx, id, -1.0), before.pos);
            let after_peek = ctx.data(|d| d.get_temp::<SpringState>(id)).unwrap();
            assert_eq!(after_peek.pos, before.pos);
            assert_eq!(after_peek.vel, before.vel);
            assert_eq!(after_peek.last_time, before.last_time);
            assert_eq!(after_peek.last_frame, before.last_frame);
            // Subsequent real step on the same frame still advances cleanly.
            let next = animate_id_with_speed(&ctx, id, 1.0, SpringConfig::BOUNCY, false, 1.0);
            assert!(next > before.pos, "expected spring to advance after peek: {before:?} -> {next}");
        });
    }

    #[test]
    fn bouncy_glide_snappy_overshoot_contracts() {
        let simulate = |cfg: SpringConfig| -> (f32, usize) {
            let mut s = SpringState { pos: 0.0, vel: 0.0, target: 1.0, last_time: 0.0, last_frame: 0, moving: true };
            let mut max_pos = 0.0f32;
            let mut frames = 0usize;
            for i in 1..=240 {
                let moving = s.step(1.0, 1.0 / 60.0, cfg);
                max_pos = max_pos.max(s.pos);
                if !moving {
                    frames = i;
                    break;
                }
            }
            assert!(frames > 0, "spring {cfg:?} did not settle within 4s");
            (max_pos, frames)
        };
        let (bouncy_peak, bouncy_frames) = simulate(SpringConfig::BOUNCY);
        let (glide_peak, _glide_frames) = simulate(SpringConfig::GLIDE);
        let (snappy_peak, snappy_frames) = simulate(SpringConfig::SNAPPY);

        assert!(
            (1.16..=1.28).contains(&bouncy_peak),
            "BOUNCY overshoot should be lively (~20%), got {bouncy_peak}"
        );
        assert!(
            glide_peak > 1.01 && glide_peak < bouncy_peak - 0.08,
            "GLIDE should be softer than BOUNCY (glide={glide_peak}, bouncy={bouncy_peak})"
        );
        assert!(
            snappy_peak > 1.05 && snappy_peak < bouncy_peak,
            "SNAPPY should have crisp, controlled overshoot (snappy={snappy_peak}, bouncy={bouncy_peak})"
        );
        assert!(
            snappy_frames < bouncy_frames && snappy_frames <= 45,
            "SNAPPY should settle faster than BOUNCY within 0.75s (snappy={snappy_frames}, bouncy={bouncy_frames})"
        );
    }

    #[test]
    fn settle_clears_velocity_and_moving() {
        let ctx = egui::Context::default();
        let id = Id::unique("test-spring-settle");
        let run = |time: f64, f: &mut dyn FnMut()| {
            let raw = egui::RawInput { time: Some(time), predicted_dt: 1.0 / 60.0, ..Default::default() };
            let mut out = ctx.run_ui(raw, |_| f());
            out.textures_delta.clear();
        };
        // Drive spring into strong negative velocity (closing from 1.0 -> 0.0).
        run(0.0, &mut || {
            impulse_from(&ctx, id, 1.0);
            animate_id_with_speed(&ctx, id, 0.0, SpringConfig::BOUNCY, false, 1.0);
        });
        for i in 1..6 {
            run(i as f64 / 60.0, &mut || {
                animate_id_with_speed(&ctx, id, 0.0, SpringConfig::BOUNCY, false, 1.0);
            });
        }
        let mid = ctx.data(|d| d.get_temp::<SpringState>(id)).unwrap();
        assert!(mid.vel < -1.0, "expected strong negative velocity while closing, got {}", mid.vel);
        assert!(mid.moving);

        // Settle at 0.0: velocity and moving flag must clear immediately, and subsequent
        // closed frames must never rebound positive.
        run(6.0 / 60.0, &mut || {
            settle(&ctx, id, 0.0);
            let parked = ctx.data(|d| d.get_temp::<SpringState>(id)).unwrap();
            assert_eq!(parked.pos, 0.0);
            assert_eq!(parked.vel, 0.0);
            assert!(!parked.moving);
        });
        for i in 7..30 {
            run(i as f64 / 60.0, &mut || {
                let v = animate_id_with_speed(&ctx, id, 0.0, SpringConfig::BOUNCY, false, 1.0);
                assert_eq!(v, 0.0, "settled spring must not rebound on frame {i}");
            });
        }
        assert!(!any_moving(&ctx), "any_moving should be false after settling");
    }
}
