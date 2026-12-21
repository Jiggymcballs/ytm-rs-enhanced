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

use super::pages::SettingsTab;
use super::{AccentSource, App, HomeState, NpTab, Page};
use crate::backend::Explore;
use crate::model::{Card, Chip, Link, Shelf, ShelfKind, Target, Thumb, Track};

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
    pub(super) scroll_y: Option<f32>,
    pub(super) scroll_to_bottom: bool,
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

fn bright_cover_uri(ctx: &Context, name: &str, c0: [u8; 3], c1: [u8; 3]) -> String {
    let uri = format!("bytes://ui-shot-{name}.png");
    let loaded_id = egui::Id::unique(("ui-shot-bytes-loaded", name));
    if ctx.data(|d| d.get_temp::<bool>(loaded_id)).unwrap_or(false) {
        return uri;
    }
    let size = 96u32;
    let mut img = image::RgbaImage::new(size, size);
    for y in 0..size {
        for x in 0..size {
            let t = ((x + y) as f32 / (2.0 * (size - 1) as f32)).clamp(0.0, 1.0);
            let ch = |a: u8, b: u8| (a as f32 + (b as f32 - a as f32) * t).round().clamp(0.0, 255.0) as u8;
            img.put_pixel(x, y, image::Rgba([ch(c0[0], c1[0]), ch(c0[1], c1[1]), ch(c0[2], c1[2]), 255]));
        }
    }
    let mut png = Vec::new();
    let _ = image::DynamicImage::ImageRgba8(img).write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png);
    ctx.include_bytes(uri.clone(), png);
    ctx.data_mut(|d| d.insert_temp(loaded_id, true));
    uri
}

fn demo_thumbs(uri: String) -> Vec<Thumb> {
    vec![Thumb { url: uri, width: 96, height: 96 }]
}

fn seed_demo_browse(app: &mut App, ctx: &Context) {
    let bright_gold = demo_thumbs(bright_cover_uri(ctx, "gold", [255, 224, 120], [238, 152, 42]));
    let bright_coral = demo_thumbs(bright_cover_uri(ctx, "coral", [255, 138, 146], [192, 62, 168]));
    let bright_sky = demo_thumbs(bright_cover_uri(ctx, "sky", [122, 222, 255], [76, 130, 248]));
    let bright_mint = demo_thumbs(bright_cover_uri(ctx, "mint", [138, 248, 206], [42, 182, 148]));
    let bright_cream = demo_thumbs(bright_cover_uri(ctx, "cream", [255, 246, 224], [244, 198, 120]));
    let palette = [bright_gold.clone(), bright_coral.clone(), bright_sky.clone(), bright_mint.clone(), bright_cream.clone()];

    let demo_card = |idx: usize, title: &str, subtitle: &str| Card {
        title: title.to_owned(),
        subtitle: subtitle.to_owned(),
        thumbs: palette[idx % palette.len()].clone(),
        target: Target::Album(format!("MPREb_demo_{idx}")),
        round: false,
        links: Vec::new(),
        album: None,
    };
    if app.account_name.is_none() {
        app.account_name = Some("Jiggy".to_owned());
    }
    if app.back.is_empty() {
        app.back.push(Page::Explore);
    }
    if app.home.is_none() {
        let chip_titles = [
            "Relax", "Workout", "Energize", "Feel good", "Party",
            "Romance", "Commute", "Sad", "Focus", "Sleep",
        ];
        let chips = chip_titles
            .into_iter()
            .enumerate()
            .map(|(i, t)| Chip {
                title: t.to_owned(),
                params: Some(format!("demo-mood-{i}")),
                selected: false,
            })
            .collect();
        let mix_tracks: Vec<Track> = [
            ("ui-shot-mix-0", "American Boy", "Estelle, Kanye West", 447_000_000u64, 284u32),
            ("ui-shot-demo", "Midnight Horizon", "Glass Stage Preview", 124_000_000, 214),
            ("ui-shot-mix-2", "Electric Feel", "MGMT", 312_000_000, 229),
            ("ui-shot-mix-3", "Digital Love", "Daft Punk", 198_000_000, 301),
            ("ui-shot-mix-4", "Nightcall", "Kavinsky", 286_000_000, 258),
            ("ui-shot-mix-5", "Sunset Lover", "Petit Biscuit", 402_000_000, 237),
            ("ui-shot-mix-6", "Loverboy", "A-Wall", 6_800_000, 206),
            ("ui-shot-mix-7", "Veridis Quo", "Daft Punk", 94_000_000, 345),
            ("ui-shot-mix-8", "After Dark", "Mr.Kitty", 345_000_000, 259),
            ("ui-shot-mix-9", "Chamber of Reflection", "Mac DeMarco", 512_000_000, 231),
            ("ui-shot-mix-10", "Let It Happen", "Tame Impala", 268_000_000, 467),
            ("ui-shot-mix-11", "Space Song", "Beach House", 620_000_000, 320),
            ("ui-shot-mix-12", "Resonance", "HOME", 184_000_000, 212),
            ("ui-shot-mix-13", "Redbone", "Childish Gambino", 710_000_000, 326),
            ("ui-shot-mix-14", "Genesis", "Grimes", 142_000_000, 255),
            ("ui-shot-mix-15", "Get Lucky", "Daft Punk, Pharrell", 890_000_000, 248),
        ]
        .into_iter()
        .enumerate()
        .map(|(i, (id, title, artist, plays, dur))| Track {
            id: id.to_owned(),
            title: title.to_owned(),
            artists: vec![Link { name: artist.to_owned(), id: None }],
            thumbs: palette[i % palette.len()].clone(),
            plays: Some(plays),
            duration: Some(dur),
            ..Track::default()
        })
        .collect();
        let recaps = vec![
            demo_card(4, "September-November Recap '26", "Playlist • 50 songs"),
            demo_card(0, "June-August Recap '26", "Playlist • 48 songs"),
            demo_card(2, "March-May Recap '26", "Playlist • 42 songs"),
            demo_card(3, "2026 Year Recap", "Playlist • 100 songs"),
            demo_card(1, "Summer Night Drive", "Playlist • 36 songs"),
            demo_card(0, "Peak Hours Mix", "Playlist • 40 songs"),
        ];
        let listen_again = (1..=8)
            .map(|i| demo_card(10 + i, &format!("Late Night Mix #{i}"), "Mix • Ambient & Electronic"))
            .collect();
        let new_releases = (1..=10)
            .map(|i| demo_card(30 + i, &format!("Glass Horizon Vol. {i}"), "Album • 2026"))
            .collect();
        let shelves = vec![
            Shelf {
                title: "Song mixes".to_owned(),
                strapline: Some("START RADIO FROM A SONG".to_owned()),
                strap_thumb: None,
                own: false,
                speed_dial: false,
                kind: ShelfKind::Songs { tracks: mix_tracks, rows: 3, episodes: false },
            },
            Shelf {
                title: "Recaps".to_owned(),
                strapline: None,
                strap_thumb: None,
                own: false,
                speed_dial: false,
                kind: ShelfKind::Cards(recaps),
            },
            Shelf {
                title: "New releases".to_owned(),
                strapline: None,
                strap_thumb: None,
                own: false,
                speed_dial: false,
                kind: ShelfKind::Cards(new_releases),
            },
            Shelf {
                title: "Listen again".to_owned(),
                strapline: None,
                strap_thumb: None,
                own: false,
                speed_dial: false,
                kind: ShelfKind::Cards(listen_again),
            },
        ];
        app.home = Some(HomeState {
            chips,
            shelves,
            continuation: None,
            loading_more: None,
            picks_loading: false,
            picks_expanded: false,
        });
        app.home_loading = false;
    }
    if app.explore.is_none() {
        let new_albums = (1..=10)
            .map(|i| demo_card(50 + i, &format!("Midnight Release {i}"), "Album • 2026"))
            .collect();
        let charts = (1..=6)
            .map(|i| demo_card(70 + i, &format!("Top Chart #{i}"), "Chart • Weekly"))
            .collect();
        app.explore = Some(Explore {
            new_albums,
            new_all: Vec::new(),
            top: Vec::new(),
            charts,
            moods: Vec::new(),
        });
    }
}

fn apply_scene(app: &mut App, ctx: &Context, scene: &str, now: f64) {
    app.studio_ui = true;
    app.np_open = true;
    app.np_tab = NpTab::Art;
    app.fullscreen = false;
    app.settings_open = false;
    app.palette.open = false;
    app.lyric_effects = true;
    app.debug_shots.scroll_y = None;
    app.debug_shots.scroll_to_bottom = false;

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
    app.bar_idle_opacity = 12;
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
        "coal_home_21x9_amber" => {
            app.np_open = false;
            app.page = Page::Home;
            app.home_mood = false;
            app.accent_source = AccentSource::Custom(egui::Color32::from_rgb(225, 162, 42));
            app.debug_shots.scroll_y = Some(0.0);
            seed_demo_browse(app, ctx);
            if let Some(h) = &mut app.home {
                for c in &mut h.chips {
                    c.selected = false;
                }
            }
            super::shell::force_bar_idle_for_shot(ctx, now, None);
            ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(egui::vec2(2560.0, 1080.0)));
        }
        "coal_home_21x9_red" => {
            app.np_open = false;
            app.page = Page::Home;
            app.home_mood = false;
            app.accent_source = AccentSource::Custom(egui::Color32::from_rgb(220, 46, 98));
            app.debug_shots.scroll_y = Some(0.0);
            seed_demo_browse(app, ctx);
            if let Some(h) = &mut app.home {
                for c in &mut h.chips {
                    c.selected = false;
                }
            }
            super::shell::force_bar_idle_for_shot(ctx, now, None);
            ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(egui::vec2(2560.0, 1080.0)));
        }
        "coal_home_21x9" => {
            app.np_open = false;
            app.page = Page::Home;
            app.home_mood = false;
            app.debug_shots.scroll_y = Some(0.0);
            seed_demo_browse(app, ctx);
            if let Some(h) = &mut app.home {
                for c in &mut h.chips {
                    c.selected = false;
                }
            }
            super::shell::force_bar_idle_for_shot(ctx, now, None);
            ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(egui::vec2(2560.0, 1080.0)));
        }
        "coal_home_16x9" => {
            app.np_open = false;
            app.page = Page::Home;
            app.home_mood = false;
            app.accent_source = AccentSource::Custom(egui::Color32::from_rgb(225, 162, 42));
            app.debug_shots.scroll_y = Some(0.0);
            seed_demo_browse(app, ctx);
            if let Some(h) = &mut app.home {
                for c in &mut h.chips {
                    c.selected = false;
                }
            }
            super::shell::force_bar_idle_for_shot(ctx, now, None);
            ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(egui::vec2(1920.0, 1080.0)));
        }
        "coal_home_compact" => {
            app.np_open = false;
            app.page = Page::Home;
            app.home_mood = false;
            app.accent_source = AccentSource::Custom(egui::Color32::from_rgb(220, 46, 98));
            app.debug_shots.scroll_y = Some(0.0);
            seed_demo_browse(app, ctx);
            if let Some(h) = &mut app.home {
                for c in &mut h.chips {
                    c.selected = false;
                }
            }
            super::shell::force_bar_idle_for_shot(ctx, now, None);
            ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(egui::vec2(1024.0, 640.0)));
        }
        "coal_home_bottom_16x9" => {
            app.np_open = false;
            app.page = Page::Home;
            app.home_mood = false;
            app.debug_shots.scroll_y = None;
            app.debug_shots.scroll_to_bottom = true;
            seed_demo_browse(app, ctx);
            if let Some(h) = &mut app.home {
                for c in &mut h.chips {
                    c.selected = false;
                }
            }
            super::shell::force_bar_idle_for_shot(ctx, now, None);
            ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(egui::vec2(1920.0, 1080.0)));
        }
        "coal_explore_16x9" => {
            app.np_open = false;
            app.page = Page::Explore;
            app.home_mood = false;
            app.accent_source = AccentSource::Custom(egui::Color32::from_rgb(220, 46, 98));
            app.debug_shots.scroll_y = Some(0.0);
            seed_demo_browse(app, ctx);
            if let Some(h) = &mut app.home {
                for c in &mut h.chips {
                    c.selected = c.title == "Relax";
                }
            }
            super::shell::force_bar_idle_for_shot(ctx, now, None);
            ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(egui::vec2(1920.0, 1080.0)));
        }
        "bar_idle_dim_over_art" => {
            app.np_open = false;
            app.page = Page::Home;
            app.home_mood = false;
            app.accent_source = AccentSource::Custom(egui::Color32::from_rgb(225, 162, 42));
            app.debug_shots.scroll_y = Some(260.0);
            seed_demo_browse(app, ctx);
            if let Some(h) = &mut app.home {
                for c in &mut h.chips {
                    c.selected = false;
                }
            }
            super::shell::force_bar_idle_for_shot(ctx, now, Some(0.12));
            ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(egui::vec2(1920.0, 1080.0)));
        }
        "bar_idle_dim" => {
            ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(egui::vec2(1920.0, 1080.0)));
            super::shell::force_bar_idle_for_shot(ctx, now, Some(0.12));
            app.lyric_fx_preview.set_scene(Some("time"), now, 1.4, true);
        }
        "coal_settings_playback_blue" | "coal_settings_grain_closeup" => {
            app.np_open = false;
            app.page = Page::Home;
            app.home_mood = false;
            app.accent_source = AccentSource::Custom(egui::Color32::from_rgb(48, 136, 255));
            app.debug_shots.scroll_y = Some(0.0);
            seed_demo_browse(app, ctx);
            app.settings_open = true;
            app.settings_tab = SettingsTab::Playback;
            app.settings_query.clear();
            app.autoplay = true;
            app.pick_up_queue = true;
            app.resume_on_open = false;
            app.shuffle_unplayed_albums = false;
            app.smart_shuffle = false;
            app.automix = true;
            app.gapless = true;
            super::shell::force_bar_idle_for_shot(ctx, now, None);
            ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(egui::vec2(1600.0, 960.0)));
        }
        "coal_settings_playback_red" => {
            app.np_open = false;
            app.page = Page::Home;
            app.home_mood = false;
            app.accent_source = AccentSource::Custom(egui::Color32::from_rgb(225, 62, 54));
            app.debug_shots.scroll_y = Some(0.0);
            seed_demo_browse(app, ctx);
            app.settings_open = true;
            app.settings_tab = SettingsTab::Playback;
            app.settings_query.clear();
            app.autoplay = true;
            app.pick_up_queue = true;
            app.resume_on_open = false;
            app.shuffle_unplayed_albums = false;
            app.smart_shuffle = false;
            app.automix = true;
            app.gapless = true;
            super::shell::force_bar_idle_for_shot(ctx, now, None);
            ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(egui::vec2(1600.0, 960.0)));
        }
        "coal_settings_look" => {
            app.np_open = false;
            app.page = Page::Home;
            app.home_mood = false;
            app.accent_source = AccentSource::Custom(egui::Color32::from_rgb(48, 136, 255));
            app.debug_shots.scroll_y = Some(0.0);
            seed_demo_browse(app, ctx);
            app.settings_open = true;
            app.settings_tab = SettingsTab::Themes;
            app.settings_query.clear();
            super::shell::force_bar_idle_for_shot(ctx, now, None);
            ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(egui::vec2(1600.0, 960.0)));
        }
        "coal_settings_accounts" => {
            app.np_open = false;
            app.page = Page::Home;
            app.home_mood = false;
            app.accent_source = AccentSource::Custom(egui::Color32::from_rgb(48, 136, 255));
            app.debug_shots.scroll_y = Some(0.0);
            seed_demo_browse(app, ctx);
            app.settings_open = true;
            app.settings_tab = SettingsTab::Account;
            app.settings_query.clear();
            app.logged_in = true;
            app.account_name = Some("Jiggy".to_owned());
            super::shell::force_bar_idle_for_shot(ctx, now, None);
            ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(egui::vec2(1600.0, 960.0)));
        }
        "coal_settings_app" => {
            app.np_open = false;
            app.page = Page::Home;
            app.home_mood = false;
            app.accent_source = AccentSource::Custom(egui::Color32::from_rgb(48, 136, 255));
            app.debug_shots.scroll_y = Some(0.0);
            seed_demo_browse(app, ctx);
            app.settings_open = true;
            app.settings_tab = SettingsTab::General;
            app.settings_query.clear();
            super::shell::force_bar_idle_for_shot(ctx, now, None);
            ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(egui::vec2(1600.0, 960.0)));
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
        if matches!(scene.as_str(), "bar_idle_dim" | "bar_idle_dim_over_art") {
            super::shell::force_bar_idle_for_shot(ctx, now, Some(0.12));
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
    let custom_min_wait = match cur_scene {
        Some("stage_slot2_heart" | "stage_multi_lights_baby") => 20,
        Some(
            "coal_home_21x9_amber"
            | "coal_home_21x9_red"
            | "coal_home_16x9"
            | "coal_explore_16x9"
            | "bar_idle_dim_over_art"
            | "coal_settings_playback_blue"
            | "coal_settings_playback_red"
            | "coal_settings_look"
            | "coal_settings_accounts"
            | "coal_settings_app"
            | "coal_settings_grain_closeup",
        ) => 30,
        _ => 0,
    };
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
            let saved = image::RgbaImage::from_raw(w as u32, h as u32, bytes).map(|raw| {
                let final_img = if scene == "coal_settings_grain_closeup" {
                    let cx = ((w as f32) * 0.42).round() as u32;
                    let cy = ((h as f32) * 0.08).round() as u32;
                    let cw = ((w as f32) * 0.36).round().max(1.0) as u32;
                    let ch = ((h as f32) * 0.36).round().max(1.0) as u32;
                    let cx = cx.min(raw.width().saturating_sub(1));
                    let cy = cy.min(raw.height().saturating_sub(1));
                    let cw = cw.min(raw.width().saturating_sub(cx)).max(1);
                    let ch = ch.min(raw.height().saturating_sub(cy)).max(1);
                    let cropped = image::imageops::crop_imm(&raw, cx, cy, cw, ch).to_image();
                    image::imageops::resize(&cropped, cw * 2, ch * 2, image::imageops::FilterType::Nearest)
                } else {
                    raw
                };
                let fw = final_img.width();
                let fh = final_img.height();
                final_img.save(&out_path).map(|()| (fw, fh))
            });
            match saved {
                Some(Ok((fw, fh))) => log::info!("ui-shots: saved {} ({fw}x{fh})", out_path.display()),
                other => log::warn!("ui-shots: failed saving {}: {other:?}", out_path.display()),
            }
            done.store(true, Ordering::Release);
            repaint_ctx.request_repaint();
        });
    }
}
