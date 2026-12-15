//! Visual AutoMix transition preview card and seekbar zone highlight:
//! renders the outgoing and incoming tracks, BPM + Camelot key badges (`5A`), dual real
//! 3-band colored waveforms (bass red, mid green, high peach-white), glowing blue
//! transition window box, and golden equal-power fade curves driven by the AI planner.

use egui::{Color32, Pos2, Rect, Stroke, StrokeKind, Ui, Vec2, pos2, vec2};

use super::widgets::{self, paint_cover, text_at};
use super::{App, fmt_time};
use crate::audio::automix::{WAVEFORM_BINS, blend_secs_for, equal_power_gain};
use crate::audio::automix_models::{self, ModelStatus};
use crate::audio::automix_plan::MixSnapshot;
use crate::theme::{self, icon};

const BASS_COLOR: Color32 = Color32::from_rgb(0xE8, 0x4A, 0x43);
const MID_COLOR: Color32 = Color32::from_rgb(0x8C, 0xE0, 0x5B);
const HIGH_COLOR: Color32 = Color32::from_rgb(0xF6, 0xDC, 0xD6);
const WINDOW_BLUE: Color32 = Color32::from_rgb(0x4D, 0xA6, 0xFF);
const CURVE_GOLD: Color32 = Color32::from_rgb(0xF6, 0xC4, 0x45);
const CAMELOT_FG: Color32 = Color32::from_rgb(0x20, 0x18, 0x22);

/// Pastel background pill tint keyed to the Camelot wheel position (`1A..12B`) so each
/// harmonic key has a clean visual identity matching the dual-deck card style.
fn camelot_bg(key: &str) -> Color32 {
    let s = key.trim();
    let num: u8 = s.get(..s.len().saturating_sub(1)).and_then(|n| n.parse().ok()).unwrap_or(5);
    match num {
        1 => Color32::from_rgb(0xB8, 0xE8, 0xD8),
        2 => Color32::from_rgb(0xC5, 0xEB, 0xBE),
        3 => Color32::from_rgb(0xE4, 0xEA, 0xB5),
        4 => Color32::from_rgb(0xF6, 0xDF, 0xB4),
        5 => Color32::from_rgb(0xF2, 0xD7, 0xB8),
        6 => Color32::from_rgb(0xF7, 0xC6, 0xBE),
        7 => Color32::from_rgb(0xF4, 0xB8, 0xCC),
        8 => Color32::from_rgb(0xE8, 0xB8, 0xE6),
        9 => Color32::from_rgb(0xD3, 0xBE, 0xF5),
        10 => Color32::from_rgb(0xBE, 0xC8, 0xF7),
        11 => Color32::from_rgb(0xB8, 0xDF, 0xF7),
        _ => Color32::from_rgb(0xB5, 0xEC, 0xEC),
    }
}

/// Paints the glowing sky-blue AutoMix transition zone on the seek bar using the AI
/// planner's exact `[transition_start .. transition_start + fade_secs]` span when ready.
pub(super) fn paint_seek_zone(app: &App, ui: &Ui, line: Rect, total: f32, radius: f32) {
    if !app.automix || app.queue.upcoming().is_none() || total <= 16.0 {
        return;
    }
    let (start_s, end_s) = match app.audio.status.active_plan(app.generation) {
        Some(plan) if plan.fade_secs > 0.0 => (plan.transition_start, (plan.transition_start + plan.fade_secs).min(total)),
        Some(_) => return,
        None => {
            let blend = blend_secs_for(total);
            ((total - blend).max(0.0), total)
        }
    };
    if end_s <= start_s || start_s >= total {
        return;
    }
    let f0 = (start_s / total).clamp(0.0, 1.0);
    let f1 = (end_s / total).clamp(f0, 1.0);
    let zone = Rect::from_min_max(
        pos2(line.left() + line.width() * f0, line.top()),
        pos2(line.left() + line.width() * f1, line.bottom()),
    );
    let mixing = app.audio.status.mix_progress().is_some();
    let alpha = if mixing { 0.92 } else { 0.58 };
    ui.painter().rect_filled(zone, radius, WINDOW_BLUE.gamma_multiply(alpha));
}

/// Renders the AutoMix transition preview popup anchored to `anchor` (e.g. the player bar's
/// AutoMix sparkle button).
pub(super) fn popup(app: &mut App, anchor: &egui::Response) {
    let popup = widgets::menu_popup(anchor)
        .align(egui::RectAlign::TOP_END)
        .align_alternatives(&[egui::RectAlign::TOP, egui::RectAlign::BOTTOM_END])
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside);
    popup.show(|ui| {
        card_body(app, ui);
    });
}

fn card_body(app: &mut App, ui: &mut Ui) {
    let w = 344.0;
    ui.set_min_width(w);
    ui.set_max_width(w);

    let current = app.current().cloned();
    let upcoming = app.queue.upcoming().cloned();
    let status = app.audio.status.clone();
    let total = status
        .duration()
        .map(|d| d.as_secs_f32())
        .or_else(|| current.as_ref().and_then(|t| t.duration).map(|d| d as f32))
        .unwrap_or(0.0);
    let pos = app.seek_drag.unwrap_or(status.position_smooth().as_secs_f32()).min(total.max(0.0));
    let snapshot = status.mix_snapshot().filter(|s| s.generation == app.generation);
    let model_st = automix_models::status();

    let (start_secs, blend_secs) = match &snapshot {
        Some(s) if s.plan.fade_secs > 0.0 => (s.plan.transition_start, s.plan.fade_secs),
        Some(_) => (total, 0.0),
        None => {
            let b = blend_secs_for(total);
            ((total - b).max(0.0), b)
        }
    };

    // Header bar: AI plan summary (style + variable seconds + beat count) + live on/off toggle.
    let (hdr, _) = ui.allocate_exact_size(vec2(w, 28.0), egui::Sense::hover());
    widgets::icon_at(ui, pos2(hdr.left() + 10.0, hdr.center().y), icon::SPARKLES, 15.0, if app.automix { WINDOW_BLUE } else { theme::text_dim() });
    let title = if !app.automix {
        crate::tr!("player-automix-preview").to_owned()
    } else if let ModelStatus::Downloading(p) = model_st {
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(120));
        crate::tr!("player-automix-downloading", percent = (p * 100.0).round() as u32)
    } else if let Some(s) = &snapshot {
        if s.plan.fade_secs <= 0.0 {
            crate::tr!("player-automix-skipped").to_owned()
        } else {
            let secs_str = format!("{:.1}", s.plan.fade_secs);
            let style_str = s.plan.style.label();
            if s.plan.transition_beats > 0 {
                crate::tr!("player-automix-blending-beats", style = style_str, secs = secs_str, beats = s.plan.transition_beats)
            } else {
                crate::tr!("player-automix-blending-style", style = style_str, secs = secs_str)
            }
        }
    } else if app.automix_busy.load(std::sync::atomic::Ordering::Relaxed) {
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(150));
        crate::tr!("player-automix-analyzing").to_owned()
    } else if blend_secs > 0.0 {
        crate::tr!("player-automix-blending", secs = blend_secs.round() as u32)
    } else {
        crate::tr!("player-automix-preview").to_owned()
    };
    let badge = if app.automix {
        snapshot.as_ref().map(|s| if s.plan.neural { (crate::tr!("player-automix-badge-ai"), true) } else { (crate::tr!("player-automix-badge-dsp"), false) })
    } else {
        None
    };
    let badge_w = if let Some((label, neural)) = badge {
        let g = widgets::galley(ui, label, theme::bold(9.5), Color32::WHITE, 36.0);
        let pw = (g.size().x + 8.0).max(20.0);
        let pr = Rect::from_min_size(pos2(hdr.right() - 44.0 - pw, hdr.center().y - 8.0), vec2(pw, 16.0));
        let (bg, fg) = if neural {
            (WINDOW_BLUE.gamma_multiply(0.24), WINDOW_BLUE)
        } else {
            (theme::glass(0.14), theme::text_dim())
        };
        ui.painter().rect_filled(pr, 4.0, bg);
        ui.painter().galley(pos2(pr.center().x - g.size().x * 0.5, pr.center().y - g.size().y * 0.5), g, fg);
        pw + 8.0
    } else {
        0.0
    };
    text_at(ui, pos2(hdr.left() + 24.0, hdr.center().y - 8.5), &title, theme::semibold(12.5), theme::text(), (w - 72.0 - badge_w).max(80.0));

    // Compact inline on/off pill on the right.
    let tog_r = Rect::from_min_size(pos2(hdr.right() - 40.0, hdr.center().y - 10.0), vec2(36.0, 20.0));
    let tog = widgets::named(ui.interact(tog_r, ui.scope_id().with("automix-card-toggle"), egui::Sense::click()), crate::tr!("settings-automix"))
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    if tog.clicked() {
        app.automix = !app.automix;
        app.set_crossfade();
    }
    let tt_s = super::spring::animate_bool(ui.ctx(), tog.id.with("t"), app.automix, super::spring::SpringConfig::SNAPPY);
    let tt = tt_s.clamp(0.0, 1.0);
    ui.painter().rect_filled(tog_r, 10.0, theme::lerp_color(theme::glass(0.22), Color32::from_rgb(0x34, 0xC7, 0x59), tt));
    let knob_x = egui::lerp(tog_r.left() + 10.0..=tog_r.right() - 10.0, tt_s.clamp(-0.08, 1.08));
    ui.painter().circle_filled(pos2(knob_x, tog_r.center().y), 7.5, Color32::WHITE);

    ui.add_space(6.0);

    // Outgoing track row (cover, title/artist, live/native BPM, Camelot key pill, duration).
    let live_tempo = status.automix_tempo_ratio();
    let ramping_now = (live_tempo - 1.0).abs() >= 0.006;
    if ramping_now {
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(60));
    }
    if let Some(t) = &current {
        let native_bpm = snapshot.as_ref().map(|s| s.outgoing.bpm).filter(|&b| b > 40.0);
        let bpm_label = match native_bpm {
            Some(native) => {
                let live = (native * live_tempo).round() as u16;
                let nat = native.round() as u16;
                if ramping_now && live != nat {
                    Some(crate::tr!("player-automix-bpm-ramp", from = live, to = nat))
                } else {
                    Some(crate::tr!("player-automix-bpm", bpm = nat))
                }
            }
            None if app.automix => {
                ui.ctx().request_repaint_after(std::time::Duration::from_millis(200));
                Some(crate::tr!("player-automix-bpm-pending").to_owned())
            }
            None => None,
        };
        let key = snapshot.as_ref().map(|s| s.outgoing.camelot.as_str()).filter(|k| !k.is_empty());
        track_row(ui, w, t, bpm_label.as_deref(), key, total, ramping_now);
    }

    ui.add_space(8.0);

    // Dual 3-band waveform stage with glowing blue transition window, golden fade curves,
    // and centered blend duration pill (`8 sec`).
    let stage_h = 172.0;
    let (stage, _) = ui.allocate_exact_size(vec2(w, stage_h), egui::Sense::hover());
    paint_waveform_stage(ui, stage, snapshot.as_ref(), pos, start_secs, blend_secs, status.mix_progress(), app.automix);

    ui.add_space(8.0);

    // Incoming track row (with its own analyzed BPM, beatmatch start hint, & Camelot key).
    if let Some(next) = &upcoming {
        let next_dur = next.duration.map_or(0.0, |d| d as f32);
        let inc = snapshot.as_ref().and_then(|s| s.incoming.as_ref()).filter(|i| i.track_id == next.id);
        let plan_tempo = snapshot
            .as_ref()
            .filter(|_| inc.is_some())
            .map(|s| s.plan.initial_tempo_ratio)
            .unwrap_or(1.0);
        let bpm_label = match inc.map(|i| i.bpm).filter(|&b| b > 40.0) {
            Some(native) => {
                let nat = native.round() as u16;
                let matched = (native * plan_tempo).round() as u16;
                if app.automix && (plan_tempo - 1.0).abs() >= 0.008 && matched != nat {
                    Some(crate::tr!("player-automix-bpm-ramp", from = matched, to = nat))
                } else {
                    Some(crate::tr!("player-automix-bpm", bpm = nat))
                }
            }
            None if app.automix => {
                ui.ctx().request_repaint_after(std::time::Duration::from_millis(200));
                Some(crate::tr!("player-automix-bpm-pending").to_owned())
            }
            None => None,
        };
        let key = inc.map(|i| i.camelot.as_str()).filter(|k| !k.is_empty());
        track_row(ui, w, next, bpm_label.as_deref(), key, next_dur, false);
    } else {
        let (r, _) = ui.allocate_exact_size(vec2(w, 34.0), egui::Sense::hover());
        text_at(ui, pos2(r.left() + 4.0, r.center().y - 7.5), crate::tr!("player-automix-no-next"), theme::regular(12.0), theme::text_dim(), w - 8.0);
    }
}

fn track_row(ui: &mut Ui, w: f32, t: &crate::model::Track, bpm_label: Option<&str>, camelot: Option<&str>, dur_secs: f32, highlight_bpm: bool) {
    let (r, _) = ui.allocate_exact_size(vec2(w, 42.0), egui::Sense::hover());
    let art = Rect::from_min_size(r.min, Vec2::splat(40.0));
    paint_cover(ui, art, &t.thumbs, 7.0, 1.0);

    let dur_str = if dur_secs > 0.0 { fmt_time(dur_secs as u32) } else { "--:--".to_owned() };
    let dur_g = widgets::time_galley(ui, &dur_str, theme::regular(12.0), theme::text_dim());
    let dur_w = dur_g.size().x;

    let mut right_col_w = dur_w + 8.0;
    if let Some(bpm_txt) = bpm_label {
        let bpm_col = if highlight_bpm { WINDOW_BLUE } else { theme::text() };
        let bpm_g = widgets::galley(ui, bpm_txt, theme::semibold(11.5), bpm_col, 118.0);
        right_col_w = right_col_w.max(bpm_g.size().x + 8.0);
        ui.painter().galley(pos2(r.right() - bpm_g.size().x, r.top() + 3.0), bpm_g, bpm_col);
        ui.painter().galley(pos2(r.right() - dur_w, r.top() + 21.0), dur_g, theme::text_dim());

        // Color-coded Camelot key badge (`7A`, `10A`) sitting immediately to the left of the duration.
        if let Some(key) = camelot {
            let kg = widgets::galley(ui, key, theme::bold(10.5), CAMELOT_FG, 40.0);
            let pill_w = (kg.size().x + 10.0).max(24.0);
            let pill_h = 16.0;
            let pill = Rect::from_min_size(
                pos2(r.right() - dur_w - pill_w - 6.0, r.top() + 20.5),
                vec2(pill_w, pill_h),
            );
            ui.painter().rect_filled(pill, 4.0, camelot_bg(key));
            ui.painter().galley(pos2(pill.center().x - kg.size().x * 0.5, pill.center().y - kg.size().y * 0.5), kg, CAMELOT_FG);
            right_col_w = right_col_w.max(dur_w + pill_w + 14.0);
        }
    } else {
        ui.painter().galley(pos2(r.right() - dur_w, r.center().y - dur_g.size().y / 2.0), dur_g, theme::text_dim());
    }

    let info_x = art.right() + 10.0;
    let info_w = (r.right() - right_col_w - info_x - 6.0).max(60.0);
    text_at(ui, pos2(info_x, r.top() + 3.0), &t.title, theme::semibold(13.5), theme::text(), info_w);
    text_at(ui, pos2(info_x, r.top() + 21.0), &t.artist_line(), theme::regular(12.0), theme::text_dim(), info_w);
}

#[allow(clippy::too_many_arguments)]
fn paint_waveform_stage(
    ui: &Ui,
    stage: Rect,
    snapshot: Option<&MixSnapshot>,
    pos: f32,
    start_secs: f32,
    blend_secs: f32,
    mix_progress: Option<f32>,
    automix_on: bool,
) {
    let p = ui.painter();
    let pill_reserve = if automix_on && blend_secs > 0.0 { 14.0 } else { 0.0 };
    let wave_area = Rect::from_min_max(stage.min, pos2(stage.right(), stage.bottom() - pill_reserve));
    let lane_gap = 6.0;
    let lane_h = (wave_area.height() - lane_gap) * 0.5;
    let top_lane = Rect::from_min_size(wave_area.min, vec2(wave_area.width(), lane_h));
    let bot_lane = Rect::from_min_size(pos2(wave_area.left(), top_lane.bottom() + lane_gap), vec2(wave_area.width(), lane_h));

    // Scale the sky-blue window width subtly with the AI-planned duration (3.5s..13s)
    // so users visually feel shorter vs longer transitions right in the card!
    let span_frac = ((blend_secs - 3.0) / 11.0).clamp(0.0, 1.0);
    let win_frac = egui::lerp(0.46..=0.72, span_frac);
    let side_margin = (1.0 - win_frac) * 0.5;
    let win_left = stage.left() + stage.width() * side_margin;
    let win_right = stage.right() - stage.width() * side_margin;
    let top_win = Rect::from_min_max(pos2(win_left, top_lane.top()), pos2(win_right, top_lane.bottom()));
    let bot_win = Rect::from_min_max(pos2(win_left, bot_lane.top()), pos2(win_right, bot_lane.bottom()));

    let win_bg = Color32::from_rgba_unmultiplied(24, 24, 30, 170);
    p.rect_filled(top_win, 6.0, win_bg);
    p.rect_filled(bot_win, 6.0, win_bg);

    // Subtle vertical beat-grid ticks inside the transition window when neural beats are present.
    if automix_on
        && blend_secs > 0.5
        && let Some(sec) = snapshot.and_then(|s| s.outgoing.outro.as_ref())
        && !sec.beats.is_empty()
    {
        let end_secs = start_secs + blend_secs;
        let beat_stroke = Stroke::new(1.0, Color32::WHITE.gamma_multiply(0.08));
        let downbeat_stroke = Stroke::new(1.0, WINDOW_BLUE.gamma_multiply(0.24));
        for &bt in &sec.beats {
            if bt < start_secs + 0.05 || bt > end_secs - 0.05 {
                continue;
            }
            let frac = ((bt - start_secs) / blend_secs).clamp(0.0, 1.0);
            let bx = egui::lerp(win_left..=win_right, frac);
            let is_downbeat = sec.downbeats.iter().any(|&db| (db - bt).abs() < 0.04);
            let st = if is_downbeat { downbeat_stroke } else { beat_stroke };
            p.line_segment([pos2(bx, top_win.top() + 2.0), pos2(bx, top_win.bottom() - 2.0)], st);
            p.line_segment([pos2(bx, bot_win.top() + 2.0), pos2(bx, bot_win.bottom() - 2.0)], st);
        }
    }

    let out_wave = snapshot.and_then(|s| s.outgoing.outro.as_ref()).map(|sec| sec.waveform.as_slice());
    let in_wave = snapshot
        .and_then(|s| s.incoming.as_ref())
        .and_then(|inc| inc.intro.as_ref())
        .map(|sec| sec.waveform.as_slice());

    // --------------------------------------------------- Top lane: Outgoing 3-band waveform
    let bins = WAVEFORM_BINS;
    let step = stage.width() / bins as f32;
    let bar_w = (step * 0.68).max(1.5);
    let cy_top = top_lane.center().y;
    let max_half_h = lane_h * 0.44;
    for i in 0..bins {
        let x = stage.left() + (i as f32 + 0.5) * step;
        let in_win = x >= win_left && x <= win_right;
        let dim = if in_win { 1.0 } else { 0.42 };
        let [low, mid, high] = match out_wave.and_then(|w| w.get(i)) {
            Some(&b) => b,
            None => placeholder_bin(i, 1),
        };
        let lh = (low * max_half_h).max(2.0);
        let mh = (mid * max_half_h * 0.82).max(1.5);
        let hh = (high * max_half_h * 0.52).max(1.0);
        p.rect_filled(Rect::from_center_size(pos2(x, cy_top), vec2(bar_w, lh * 2.0)), 1.0, BASS_COLOR.gamma_multiply(dim));
        p.rect_filled(Rect::from_center_size(pos2(x, cy_top), vec2(bar_w, mh * 2.0)), 1.0, MID_COLOR.gamma_multiply(dim));
        p.rect_filled(Rect::from_center_size(pos2(x, cy_top), vec2(bar_w, hh * 2.0)), 1.0, HIGH_COLOR.gamma_multiply(dim));
    }

    // --------------------------------------------------- Bottom lane: Incoming waveform
    let cy_bot = bot_lane.center().y;
    for i in 0..bins {
        let x = stage.left() + (i as f32 + 0.5) * step;
        let in_win = x >= win_left && x <= win_right;
        if let Some(&[low, mid, high]) = in_wave.and_then(|w| w.get(i)) {
            let dim = if in_win { 0.92 } else { 0.34 };
            let lh = (low * max_half_h).max(2.0);
            let mh = (mid * max_half_h * 0.82).max(1.5);
            let hh = (high * max_half_h * 0.52).max(1.0);
            p.rect_filled(Rect::from_center_size(pos2(x, cy_bot), vec2(bar_w, lh * 2.0)), 1.0, BASS_COLOR.gamma_multiply(dim));
            p.rect_filled(Rect::from_center_size(pos2(x, cy_bot), vec2(bar_w, mh * 2.0)), 1.0, MID_COLOR.gamma_multiply(dim));
            p.rect_filled(Rect::from_center_size(pos2(x, cy_bot), vec2(bar_w, hh * 2.0)), 1.0, HIGH_COLOR.gamma_multiply(dim));
        } else {
            let [low, mid, _] = placeholder_bin(i, 2);
            let amp = ((low * 0.6 + mid * 0.4) * max_half_h * 0.85).max(2.0);
            let alpha = if in_win { 0.28 } else { 0.14 };
            p.rect_filled(
                Rect::from_center_size(pos2(x, cy_bot), vec2(bar_w, amp * 2.0)),
                1.0,
                Color32::WHITE.gamma_multiply(alpha),
            );
        }
    }

    // --------------------------------------------------- Transition window frame (sky blue)
    let frame_col = if automix_on { WINDOW_BLUE } else { theme::text_faint() };
    let stroke = Stroke::new(1.5, frame_col);
    p.line_segment([top_win.left_top(), top_win.right_top()], stroke);
    p.line_segment([top_win.right_top(), top_win.right_bottom()], stroke);
    p.line_segment([bot_win.left_top(), bot_win.right_top()], stroke);
    p.line_segment([bot_win.left_top(), bot_win.left_bottom()], stroke);
    p.rect_stroke(Rect::from_min_max(top_win.min, bot_win.max), 6.0, Stroke::new(1.0, frame_col.gamma_multiply(0.28)), StrokeKind::Outside);

    // --------------------------------------------------- Golden equal-power fade curves
    let curve_col = if automix_on { CURVE_GOLD } else { theme::text_dim() };
    let pts = 28usize;
    let out_curve: Vec<Pos2> = (0..=pts)
        .map(|i| {
            let t = i as f32 / pts as f32;
            let x = egui::lerp(win_left..=win_right, t);
            let g = equal_power_gain(t, false);
            let y = egui::lerp(top_win.bottom() - 8.0..=top_win.top() + 18.0, g);
            pos2(x, y)
        })
        .collect();
    p.add(egui::Shape::line(out_curve, Stroke::new(2.0, curve_col)));

    let in_curve: Vec<Pos2> = (0..=pts)
        .map(|i| {
            let t = i as f32 / pts as f32;
            let x = egui::lerp(win_left..=win_right, t);
            let g = equal_power_gain(t, true);
            let y = egui::lerp(bot_win.bottom() - 10.0..=bot_win.top() + 16.0, g);
            pos2(x, y)
        })
        .collect();
    p.add(egui::Shape::line(in_curve, Stroke::new(2.0, curve_col)));

    // --------------------------------------------------- Live playhead cursor during blend
    let play_t = mix_progress.or_else(|| {
        if automix_on && blend_secs > 0.0 && pos >= start_secs {
            Some(((pos - start_secs) / blend_secs).clamp(0.0, 1.0))
        } else {
            None
        }
    });
    if let Some(t) = play_t {
        let px = egui::lerp(win_left..=win_right, t);
        p.line_segment([pos2(px, top_win.top()), pos2(px, bot_win.bottom())], Stroke::new(1.5, Color32::WHITE));
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(33));
    }

    // --------------------------------------------------- Centered duration pill (`8 sec`)
    if automix_on && blend_secs > 0.0 {
        let secs_i = blend_secs.round().max(1.0) as u32;
        let label = crate::tr!("player-automix-duration-pill", secs = secs_i);
        let g = widgets::galley(ui, &label, theme::semibold(11.0), Color32::WHITE, 80.0);
        let pill_w = (g.size().x + 20.0).max(52.0);
        let pill_h = 22.0;
        let pill_r = Rect::from_center_size(pos2(stage.center().x, bot_win.bottom() + 4.0), vec2(pill_w, pill_h));
        p.rect_filled(pill_r, pill_h * 0.5, Color32::from_rgba_unmultiplied(44, 44, 52, 235));
        p.rect_stroke(pill_r, pill_h * 0.5, Stroke::new(1.0, Color32::WHITE.gamma_multiply(0.10)), StrokeKind::Inside);
        p.galley(pos2(pill_r.center().x - g.size().x * 0.5, pill_r.center().y - g.size().y * 0.5), g, Color32::WHITE);
    }
}

fn placeholder_bin(i: usize, seed: usize) -> [f32; 3] {
    let x = (i as f32 + seed as f32 * 13.7) * 0.37;
    let low = (0.42 + 0.34 * (x * 1.1).sin().abs() + 0.16 * (x * 2.7).cos().abs()).clamp(0.15, 0.95);
    let mid = (0.36 + 0.32 * (x * 1.6 + 0.8).sin().abs()).clamp(0.12, 0.85);
    let high = (0.25 + 0.25 * (x * 2.3 + 1.5).cos().abs()).clamp(0.08, 0.7);
    [low, mid, high]
}
