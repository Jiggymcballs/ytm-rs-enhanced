//! Debug-only automated UI screenshot harness (`YTM_UI_SHOT_DIR`).
//!
//! Launches the real rendered app (including GPU frost blur, grain, and glow meshes),
//! steps through deterministic scenes, saves PNGs via `egui::Context::request_screenshot`,
//! and exits automatically with `egui::ViewportCommand::Close`.

#![cfg(debug_assertions)]

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use egui::Context;

use super::{App, NpTab};
use crate::model::{Link, Track};

const DEFAULT_WAIT_FRAMES: usize = 15;
const FIRST_SCENE_MIN_WAIT: usize = 28;
const DEFAULT_SCENES: &str = "stage_default,stage_time,stage_sun,stage_rain,bar_idle_dim";

#[derive(Default)]
pub(super) struct Driver {
    init: bool,
    dir: Option<PathBuf>,
    scenes: Vec<String>,
    wait_frames: usize,
    scene_idx: usize,
    scene_frames: usize,
    total_frames: usize,
    started_at: Option<Instant>,
    awaiting_save: bool,
    save_done: Arc<AtomicBool>,
    closing: bool,
    seeded_track: bool,
}

/// Returns `true` when `YTM_UI_SHOT_DIR` is configured in this debug run.
pub(super) fn env_active() -> bool {
    std::env::var_os("YTM_UI_SHOT_DIR").is_some_and(|v| !v.is_empty())
}

fn ensure_init(d: &mut Driver) {
    if d.init {
        return;
    }
    d.init = true;
    let Some(dir) = std::env::var_os("YTM_UI_SHOT_DIR").filter(|v| !v.is_empty()).map(PathBuf::from) else {
        return;
    };
    if let Err(e) = std::fs::create_dir_all(&dir) {
        log::warn!("ui-shots: failed to create {}: {e}", dir.display());
        return;
    }
    let wait_frames = std::env::var("YTM_UI_SHOT_WAIT_FRAMES")
        .ok()
        .and_then(|v| v.trim().parse::<usize>().ok())
        .filter(|&n| n >= 2)
        .unwrap_or(DEFAULT_WAIT_FRAMES);
    let raw_scenes = std::env::var("YTM_UI_SHOT_SCENES").unwrap_or_else(|_| DEFAULT_SCENES.to_owned());
    let scenes: Vec<String> = raw_scenes
        .split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .collect();
    if scenes.is_empty() {
        return;
    }
    d.dir = Some(dir);
    d.scenes = scenes;
    d.wait_frames = wait_frames;
    d.started_at = Some(Instant::now());
}

fn apply_scene(app: &mut App, ctx: &Context, scene: &str, now: f64) {
    app.studio_ui = true;
    app.np_open = true;
    app.np_tab = NpTab::Art;
    app.fullscreen = false;
    app.settings_open = false;
    app.palette.open = false;
    app.lyric_effects = true;

    if !app.debug_shots.seeded_track && app.current().is_none() {
        app.debug_shots.seeded_track = true;
        let track = Track {
            id: "ui-shot-demo".to_owned(),
            title: "Midnight Horizon".to_owned(),
            artists: vec![Link { name: "Glass Stage Preview".to_owned(), id: None }],
            duration: Some(214),
            ..Track::default()
        };
        app.queue.replace(vec![track], 0, None);
    }

    app.stage_lyric_view.reset();
    app.bar_idle_opacity = 30;
    match scene {
        "stage_default" => {
            super::shell::force_bar_idle_for_shot(ctx, now, None);
            app.lyric_fx_preview.set_scene(Some("time"), now, 1.4, true);
        }
        "stage_time" => {
            super::shell::force_bar_idle_for_shot(ctx, now, None);
            app.lyric_fx_preview.set_scene(Some("time"), now, 2.4, false);
        }
        "stage_sun" => {
            super::shell::force_bar_idle_for_shot(ctx, now, None);
            app.lyric_fx_preview.set_scene(Some("sun"), now, 2.2, false);
        }
        "stage_rain" => {
            super::shell::force_bar_idle_for_shot(ctx, now, None);
            app.lyric_fx_preview.set_scene(Some("rain"), now, 2.5, false);
        }
        "bar_idle_dim" => {
            super::shell::force_bar_idle_for_shot(ctx, now, Some(0.30));
            app.lyric_fx_preview.set_scene(Some("time"), now, 1.4, true);
        }
        "stage_slot2_heart" => {
            super::shell::force_bar_idle_for_shot(ctx, now, None);
            app.lyric_fx_preview.set_custom_scene(super::lyric_fx::debug_preview::CustomScene::Slot2Heart, now);
        }
        "stage_multi_lights_baby" => {
            super::shell::force_bar_idle_for_shot(ctx, now, None);
            app.lyric_fx_preview.set_custom_scene(super::lyric_fx::debug_preview::CustomScene::MultiLightsBaby, now);
        }
        other => {
            let eff = if let Some(rest) = other.strip_prefix("stage_fx_") {
                rest
            } else if let Some(rest) = other.strip_prefix("stage_") {
                rest
            } else {
                other
            };
            if super::lyric_fx::debug_preview::effect_index_by_name(eff).is_none() {
                log::warn!("ui-shots: unknown effect scene '{other}' (parsed '{eff}')");
            }
            super::shell::force_bar_idle_for_shot(ctx, now, None);
            let offset = if eff.eq_ignore_ascii_case("world") {
                3.55
            } else if eff.eq_ignore_ascii_case("wind") {
                3.25
            } else if eff.eq_ignore_ascii_case("lightning") || eff.eq_ignore_ascii_case("shatter") {
                2.58
            } else if eff.eq_ignore_ascii_case("slash") {
                2.72
            } else if eff.eq_ignore_ascii_case("glitch") {
                2.48
            } else if eff.eq_ignore_ascii_case("disintegrate") {
                3.35
            } else {
                2.2
            };
            app.lyric_fx_preview.set_scene(Some(eff), now, offset, false);
        }
    }
}

/// Runs before UI layout each frame. Completely inert when `YTM_UI_SHOT_DIR` is unset.
pub(super) fn before_frame(app: &mut App, ctx: &Context, now: f64) {
    ensure_init(&mut app.debug_shots);
    if app.debug_shots.dir.is_none() || app.debug_shots.closing {
        return;
    }
    let Some(scene) = app.debug_shots.scenes.get(app.debug_shots.scene_idx).cloned() else {
        return;
    };
    if app.debug_shots.scene_frames == 0 {
        apply_scene(app, ctx, &scene, now);
    } else {
        app.lyric_fx_preview.step_frame();
        if scene == "bar_idle_dim" {
            super::shell::force_bar_idle_for_shot(ctx, now, Some(0.30));
        }
    }
}

/// Runs at the end of each frame to trigger `request_screenshot`, advance scenes, and close cleanly.
pub(super) fn after_frame(app: &mut App, ctx: &Context, _now: f64) {
    if app.debug_shots.dir.is_none() || app.debug_shots.closing {
        return;
    }
    let total_cap = (app.debug_shots.scenes.len() * (app.debug_shots.wait_frames + 45)).max(240);
    let elapsed = app.debug_shots.started_at.map_or(Duration::ZERO, |t| t.elapsed());
    if app.debug_shots.total_frames >= total_cap || elapsed >= Duration::from_secs(25) {
        log::warn!(
            "ui-shots: safety cap reached ({} frames, {:.1}s); closing",
            app.debug_shots.total_frames,
            elapsed.as_secs_f32()
        );
        app.debug_shots.closing = true;
        super::shell::force_bar_idle_for_shot(ctx, 0.0, None);
        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        return;
    }

    ctx.request_repaint();
    app.debug_shots.total_frames += 1;

    if app.debug_shots.awaiting_save {
        if app.debug_shots.save_done.load(Ordering::Acquire) {
            app.debug_shots.awaiting_save = false;
            app.debug_shots.save_done.store(false, Ordering::Release);
            app.debug_shots.scene_idx += 1;
            app.debug_shots.scene_frames = 0;
            if app.debug_shots.scene_idx >= app.debug_shots.scenes.len() {
                log::info!("ui-shots: captured {} scene(s); closing", app.debug_shots.scenes.len());
                app.debug_shots.closing = true;
                super::shell::force_bar_idle_for_shot(ctx, 0.0, None);
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
        }
        return;
    }

    app.debug_shots.scene_frames += 1;
    let cur_scene = app.debug_shots.scenes.get(app.debug_shots.scene_idx).map(String::as_str);
    let custom_min_wait = if matches!(cur_scene, Some("stage_slot2_heart" | "stage_multi_lights_baby")) { 20 } else { 0 };
    let needed = if app.debug_shots.scene_idx == 0 {
        app.debug_shots.wait_frames.max(FIRST_SCENE_MIN_WAIT).max(custom_min_wait)
    } else {
        app.debug_shots.wait_frames.max(custom_min_wait)
    };
    if app.debug_shots.scene_frames >= needed {
        let Some(dir) = app.debug_shots.dir.clone() else { return };
        let Some(scene) = app.debug_shots.scenes.get(app.debug_shots.scene_idx).cloned() else { return };
        let out_path = dir.join(format!("{scene}.png"));
        let done = Arc::clone(&app.debug_shots.save_done);
        let repaint_ctx = ctx.clone();
        app.debug_shots.awaiting_save = true;
        ctx.request_screenshot(move |img| {
            let [w, h] = img.size;
            let bytes: Vec<u8> = img.pixels.iter().flat_map(|c| c.to_array()).collect();
            match image::RgbaImage::from_raw(w as u32, h as u32, bytes).map(|i| i.save(&out_path)) {
                Some(Ok(())) => log::info!("ui-shots: saved {} ({w}x{h})", out_path.display()),
                other => log::warn!("ui-shots: failed saving {}: {other:?}", out_path.display()),
            }
            done.store(true, Ordering::Release);
            repaint_ctx.request_repaint();
        });
    }
}
