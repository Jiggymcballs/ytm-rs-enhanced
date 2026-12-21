//! Shared frosted-glass surface renderer used by the floating player bar and the
//! desktop Canvas Stage whisper-light lyrics bar.
//!
//! Layers back-to-front:
//! 1. Optional soft drop shadow scaled by surface opacity.
//! 2. Optional GPU backdrop blur (`crate::shader::frost` / `frost_contained`).
//! 3. Neutral dark charcoal tint (no blue cast) with optional feathered edges.
//! 4. Subtle deterministic 64×64 monochrome noise grain to prevent gradient banding.
//! 5. Subtle upper sheen.
//! 6. 1 px directional top-lit rim highlight fading downward.

use egui::epaint::{Mesh, Vertex};
use egui::{Color32, Context, Pos2, Rect, Shape, TextureHandle, TextureOptions, pos2, vec2};

use crate::theme;

/// Neutral charcoal tint used on dark glass surfaces so blurred video never picks up a blue cast.
const NEUTRAL_DARK_TINT: Color32 = Color32::from_rgb(14, 15, 17);
/// Tile size for the cached monochrome noise texture used by `paint_surface`.
const GRAIN_SIZE: usize = 64;
/// Tile size for the seamless procedural bead-blasted matte black coal texture.
const COAL_GRAIN_SIZE: usize = 128;
/// Number of tessellation steps per rounded corner for whisper glass meshes.
const CORNER_STEPS: usize = 6;
/// Higher tessellation steps per rounded corner for crisp matte black coal capsules.
const COAL_CORNER_STEPS: usize = 12;

/// Centralized matte black coal design tokens shared by the shell, Home, Explore,
/// and floating bottom player bar.
pub(super) mod coal {
    use egui::Color32;

    /// Deep matte black coal base (`#0C0C0F`, holds neutral black over any album cover).
    pub(in crate::ui) const BASE: Color32 = Color32::from_rgb(12, 12, 15);
    /// Subtle dry vertical matte gradient stops (top -> bottom) for rest, hover, and active.
    pub(in crate::ui) const GRAD_TOP_REST: Color32 = Color32::from_rgb(21, 21, 25);
    pub(in crate::ui) const GRAD_BOT_REST: Color32 = Color32::from_rgb(11, 11, 14);
    pub(in crate::ui) const GRAD_TOP_HOVER: Color32 = Color32::from_rgb(28, 28, 33);
    pub(in crate::ui) const GRAD_BOT_HOVER: Color32 = Color32::from_rgb(19, 19, 23);
    pub(in crate::ui) const GRAD_TOP_ACTIVE: Color32 = Color32::from_rgb(36, 36, 42);
    pub(in crate::ui) const GRAD_BOT_ACTIVE: Color32 = Color32::from_rgb(26, 26, 31);
    /// Crisp off-white primary text (`#F2F2F5`).
    pub(in crate::ui) const TEXT_PRIMARY: Color32 = Color32::from_rgb(242, 242, 245);
    /// Neutral muted secondary / metadata text (`0.56` alpha, premultiplied).
    pub(in crate::ui) const TEXT_SECONDARY: Color32 = Color32::from_rgba_premultiplied(136, 136, 137, 143);
    /// Subtle tertiary labels (`0.40` alpha, premultiplied).
    #[allow(dead_code)]
    pub(in crate::ui) const TEXT_TERTIARY: Color32 = Color32::from_rgba_premultiplied(97, 97, 98, 102);
    /// Chalky dry outer hairline stroke alphas.
    pub(in crate::ui) const HAIRLINE_ALPHA: f32 = 0.075;
    pub(in crate::ui) const HAIRLINE_HOVER: f32 = 0.115;
    pub(in crate::ui) const HAIRLINE_ACTIVE: f32 = 0.13;
    /// Dry top inner highlight alphas (matte edge, not glossy plastic).
    pub(in crate::ui) const TOP_SHEEN_ALPHA: f32 = 0.09;
    pub(in crate::ui) const TOP_SHEEN_HOVER: f32 = 0.11;
    pub(in crate::ui) const TOP_SHEEN_ACTIVE: f32 = 0.12;
    /// Subtle dark inner bottom recess alpha for tactile depth.
    pub(in crate::ui) const BOTTOM_RECESS_ALPHA: f32 = 0.30;
    /// Bead-blasted grain overlay alphas for rest, hover, and active states.
    pub(in crate::ui) const GRAIN_REST: f32 = 0.048;
    pub(in crate::ui) const GRAIN_HOVER: f32 = 0.054;
    pub(in crate::ui) const GRAIN_ACTIVE: f32 = 0.058;
    /// Subtle tonal lift alphas kept for compatibility with non-coal helpers.
    #[allow(dead_code)]
    pub(in crate::ui) const TONAL_REST: f32 = 0.03;
    pub(in crate::ui) const TONAL_HOVER: f32 = 0.07;
    #[allow(dead_code)]
    pub(in crate::ui) const TONAL_ACTIVE: f32 = 0.12;
    /// High base matte black opacity behind pills to block colored backdrop bleed.
    pub(in crate::ui) const PILL_COAL_REST_ALPHA: f32 = 0.94;
    pub(in crate::ui) const PILL_COAL_HOVER_ALPHA: f32 = 0.96;
    pub(in crate::ui) const PILL_COAL_ACTIVE_ALPHA: f32 = 0.97;
    /// Settings modal sheet matte black coal tokens (`~0.82` opacity lets a subtle whisper
    /// of the live backdrop breathe through without navy/plum cast).
    pub(in crate::ui) const SHEET_TOP: Color32 = Color32::from_rgb(19, 19, 23);
    pub(in crate::ui) const SHEET_BOT: Color32 = Color32::from_rgb(11, 11, 14);
    pub(in crate::ui) const SHEET_ALPHA: f32 = 0.82;
    pub(in crate::ui) const SHEET_GRAIN_ALPHA: f32 = 0.042;
    pub(in crate::ui) const SHEET_HAIRLINE_ALPHA: f32 = 0.070;
    pub(in crate::ui) const SHEET_TOP_SHEEN_ALPHA: f32 = 0.080;
    pub(in crate::ui) const SHEET_RADIUS: f32 = 20.0;
    /// Neutral dark backdrop scrim behind the Settings modal sheet (no blue cast).
    pub(in crate::ui) const SCRIM_COLOR: Color32 = Color32::from_rgb(4, 4, 6);
    /// Ultra-faint neutral row divider hairline alpha inside the Settings sheet.
    pub(in crate::ui) const DIVIDER_ALPHA: f32 = 0.062;
    /// Monochrome bead-blasted coal toggle switch track colors and thumb.
    pub(in crate::ui) const TOGGLE_OFF_TOP: Color32 = Color32::from_rgb(18, 18, 22);
    pub(in crate::ui) const TOGGLE_OFF_BOT: Color32 = Color32::from_rgb(13, 13, 17);
    pub(in crate::ui) const TOGGLE_ON_TOP: Color32 = Color32::from_rgb(56, 56, 66);
    pub(in crate::ui) const TOGGLE_ON_BOT: Color32 = Color32::from_rgb(44, 44, 52);
    pub(in crate::ui) const TOGGLE_THUMB: Color32 = TEXT_PRIMARY;
}

/// Visual recipe for a frosted-glass surface.
#[derive(Clone, Copy, Debug)]
pub(super) struct GlassSpec {
    pub radius: f32,
    pub opacity: f32,
    pub blur: f32,
    pub saturate: f32,
    pub contrast: f32,
    pub tint_color: Color32,
    pub tint_alpha: f32,
    pub fallback_alpha: f32,
    pub grain_alpha: f32,
    pub rim_top_alpha: f32,
    pub rim_bottom_alpha: f32,
    pub edge_feather: f32,
    pub top_sheen_alpha: f32,
    pub shadow: Option<(f32, f32, f32)>,
}

/// Derives a muted, darkened backdrop-matched glass tint from `accent`, keeping channels dark
/// enough (`10..=40`) to preserve crisp white-text contrast over bright Canvas videos while
/// letting monochrome art stay neutral charcoal.
pub(super) fn backdrop_tint(accent: Color32) -> Color32 {
    let r = accent.r() as f32;
    let g = accent.g() as f32;
    let b = accent.b() as f32;
    let lum = 0.2126 * r + 0.7152 * g + 0.0722 * b;
    // Desaturate ~45% toward luminance so vibrant covers stay refined and monochrome stays gray.
    let mr = r * 0.55 + lum * 0.45;
    let mg = g * 0.55 + lum * 0.45;
    let mb = b * 0.55 + lum * 0.45;
    // Scale down into a dark charcoal band and blend ~24% into the neutral dark base.
    let scale = (42.0 / lum.max(42.0)).min(0.42);
    let dr = mr * scale;
    let dg = mg * scale;
    let db = mb * scale;
    let base = NEUTRAL_DARK_TINT;
    let mix = |bc: u8, dc: f32| (bc as f32 * 0.76 + dc * 0.24).round().clamp(10.0, 40.0) as u8;
    Color32::from_rgb(mix(base.r(), dr), mix(base.g(), dg), mix(base.b(), db))
}

impl GlassSpec {
    /// Material preset for the centered top navigation pill capsule.
    #[allow(dead_code)]
    pub(super) fn nav_pill(radius: f32) -> Self {
        Self {
            radius,
            opacity: 1.0,
            blur: 20.0,
            saturate: 1.0,
            contrast: 1.01,
            tint_color: coal::BASE,
            tint_alpha: 0.84,
            fallback_alpha: 0.88,
            grain_alpha: 0.018,
            rim_top_alpha: coal::TOP_SHEEN_ALPHA,
            rim_bottom_alpha: 0.05,
            edge_feather: 0.0,
            top_sheen_alpha: 0.016,
            shadow: Some((8.0, 26.0, 0.40)),
        }
    }

    /// Material preset for the floating bottom player capsule.
    #[allow(dead_code)]
    pub(super) fn player_bar(radius: f32, opacity: f32, _accent: Color32) -> Self {
        Self {
            radius,
            opacity: opacity.clamp(0.0, 1.0),
            blur: 22.0,
            saturate: 1.0,
            contrast: 1.02,
            tint_color: coal::BASE,
            tint_alpha: 0.86,
            fallback_alpha: 0.90,
            grain_alpha: 0.018,
            rim_top_alpha: coal::TOP_SHEEN_ALPHA,
            rim_bottom_alpha: 0.05,
            edge_feather: 0.0,
            top_sheen_alpha: 0.018,
            shadow: Some((10.0, 32.0, 0.48)),
        }
    }

    /// Whisper-light material preset for the desktop Canvas Stage lyrics area.
    pub(super) fn whisper_lyrics(radius: f32, opacity: f32, hover: f32, accent: Color32) -> Self {
        let h = hover.clamp(0.0, 1.0);
        Self {
            radius,
            opacity: opacity.clamp(0.0, 1.0),
            blur: 14.0,
            saturate: 1.04,
            contrast: 1.01,
            tint_color: backdrop_tint(accent),
            tint_alpha: 0.22 + 0.08 * h,
            fallback_alpha: 0.34 + 0.08 * h,
            grain_alpha: 0.018,
            rim_top_alpha: 0.045 + 0.045 * h,
            rim_bottom_alpha: 0.0,
            edge_feather: 32.0,
            top_sheen_alpha: 0.012,
            shadow: None,
        }
    }
}

/// Paints a procedural bead-blasted matte black coal capsule with optional drop shadow,
/// dry vertical matte gradient, consistent physical-pixel grain, dark bottom recess,
/// chalky outer hairline, and subtle dry top highlight. All layers scale smoothly by `opacity`.
#[allow(clippy::too_many_arguments)]
pub(super) fn paint_coal_capsule(
    painter: &egui::Painter,
    rect: Rect,
    radius: f32,
    hover: f32,
    active: bool,
    with_sheen: bool,
    opacity: f32,
    shadow: Option<(f32, f32, f32)>,
) {
    let op = opacity.clamp(0.0, 1.0);
    if op <= 0.004 || !rect.is_positive() {
        return;
    }
    let h = hover.clamp(0.0, 1.0);
    let r = radius.max(0.0).min(rect.width() * 0.5).min(rect.height() * 0.5);
    if theme::light() {
        let a = (if active { 0.94 } else { 0.82 + 0.08 * h }) * op;
        painter.rect_filled(rect, r, theme::panel(a));
        return;
    }

    // 1. Optional soft drop shadow (quadratic fade so idle-dim leaves zero shadow smudge).
    if let Some((oy, blur, alpha)) = shadow {
        let sa = alpha * op * op;
        if sa > 0.003 {
            let s = egui::epaint::Shadow {
                offset: [0, oy.round() as i8],
                blur: blur.clamp(0.0, 255.0) as u8,
                spread: 0,
                color: theme::shade(sa),
            };
            painter.add(s.as_shape(rect, egui::CornerRadius::same(r.round() as u8)));
        }
    }

    // 2. Dry vertical matte gradient fill with 0.5 px AA fringe.
    let (top_c, bot_c, base_a, grain_a, hairline_a, top_a) = if active {
        (
            coal::GRAD_TOP_ACTIVE,
            coal::GRAD_BOT_ACTIVE,
            coal::PILL_COAL_ACTIVE_ALPHA,
            coal::GRAIN_ACTIVE,
            coal::HAIRLINE_ACTIVE,
            coal::TOP_SHEEN_ACTIVE,
        )
    } else {
        (
            theme::lerp_color(coal::GRAD_TOP_REST, coal::GRAD_TOP_HOVER, h),
            theme::lerp_color(coal::GRAD_BOT_REST, coal::GRAD_BOT_HOVER, h),
            egui::lerp(coal::PILL_COAL_REST_ALPHA..=coal::PILL_COAL_HOVER_ALPHA, h),
            egui::lerp(coal::GRAIN_REST..=coal::GRAIN_HOVER, h),
            egui::lerp(coal::HAIRLINE_ALPHA..=coal::HAIRLINE_HOVER, h),
            egui::lerp(coal::TOP_SHEEN_ALPHA..=coal::TOP_SHEEN_HOVER, h),
        )
    };
    let fill_mesh = rounded_coal_gradient_mesh(rect, r, top_c, bot_c, base_a * op);
    painter.add(Shape::mesh(fill_mesh));

    // 3. Seamless procedural bead-blasted grain in consistent physical-pixel space.
    let ga = grain_a * op;
    if ga > 0.001 {
        let ctx = painter.ctx();
        let grain = coal_grain_texture(ctx);
        let grain_mesh = rounded_coal_grain_mesh(rect, r, ga, ctx.pixels_per_point(), grain.id());
        painter.add(Shape::mesh(grain_mesh));
    }

    // 4. Subtle dark inner bottom recess for tactile dry depth.
    if rect.width() >= 4.0 && rect.height() >= 4.0 {
        let recess_a = coal::BOTTOM_RECESS_ALPHA * op;
        if recess_a > 0.003 {
            let recess = bottom_recess_mesh(rect, r, 1.0, recess_a);
            painter.add(Shape::mesh(recess));
        }
    }

    // 5. Chalky dry outer hairline stroke.
    let ha = hairline_a * op;
    if ha > 0.002 {
        painter.rect_stroke(
            rect,
            r,
            egui::Stroke::new(1.0, theme::with_alpha(Color32::WHITE, ha)),
            egui::StrokeKind::Inside,
        );
    }

    // 6. Subtle dry top inner highlight.
    if with_sheen && rect.width() >= 4.0 && rect.height() >= 4.0 {
        let ta = top_a * op;
        if ta > 0.002 {
            let rim = directional_rim_mesh(rect, r, 1.0, ta, 0.0, 0.0, false);
            painter.add(Shape::mesh(rim));
        }
    }
}

/// Paints a borderless matte black coal pill with optional subtle dry top inner highlight.
pub(super) fn paint_coal_pill(
    painter: &egui::Painter,
    rect: Rect,
    radius: f32,
    hover: f32,
    active: bool,
    with_sheen: bool,
    opacity: f32,
) {
    paint_coal_capsule(
        painter,
        rect,
        radius,
        hover,
        active,
        with_sheen,
        opacity,
        Some((4.0, 14.0, 0.34)),
    );
}

/// Paints a slightly translucent bead-blasted matte black coal panel (such as the Settings
/// modal sheet) reusing the cached `coal-bead-grain-tex`, physical-pixel UV scaling, `0.5 px`
/// AA fringe ring, subtle inner bottom recess, neutral hairline, and faint dry top highlight.
pub(super) fn paint_coal_panel(
    painter: &egui::Painter,
    rect: Rect,
    radius: f32,
    opacity: f32,
    shadow: Option<(f32, f32, f32)>,
) {
    let op = opacity.clamp(0.0, 1.0);
    if op <= 0.004 || !rect.is_positive() {
        return;
    }
    let r = radius.max(0.0).min(rect.width() * 0.5).min(rect.height() * 0.5);
    if theme::light() {
        painter.rect_filled(rect, r, theme::menu_fill_solid());
        return;
    }

    // 1. Optional soft neutral dark drop shadow (no accent halo).
    if let Some((oy, blur, alpha)) = shadow {
        let sa = alpha * op * op;
        if sa > 0.003 {
            let s = egui::epaint::Shadow {
                offset: [0, oy.round() as i8],
                blur: blur.clamp(0.0, 255.0) as u8,
                spread: 0,
                color: theme::shade(sa),
            };
            painter.add(s.as_shape(rect, egui::CornerRadius::same(r.round() as u8)));
        }
    }

    // 2. Slightly translucent deep matte black coal gradient fill with 0.5 px AA fringe.
    let fill_mesh = rounded_coal_gradient_mesh(rect, r, coal::SHEET_TOP, coal::SHEET_BOT, coal::SHEET_ALPHA * op);
    painter.add(Shape::mesh(fill_mesh));

    // 3. Restrained seamless bead-blasted grain in consistent physical-pixel space.
    let ga = coal::SHEET_GRAIN_ALPHA * op;
    if ga > 0.001 {
        let ctx = painter.ctx();
        let grain = coal_grain_texture(ctx);
        let grain_mesh = rounded_coal_grain_mesh(rect, r, ga, ctx.pixels_per_point(), grain.id());
        painter.add(Shape::mesh(grain_mesh));
    }

    // 4. Subtle dark inner bottom recess for tactile dry depth.
    if rect.width() >= 4.0 && rect.height() >= 4.0 {
        let recess_a = coal::BOTTOM_RECESS_ALPHA * 0.75 * op;
        if recess_a > 0.003 {
            let recess = bottom_recess_mesh(rect, r, 1.0, recess_a);
            painter.add(Shape::mesh(recess));
        }
    }

    // 5. Whisper-thin neutral outer hairline stroke.
    let ha = coal::SHEET_HAIRLINE_ALPHA * op;
    if ha > 0.002 {
        painter.rect_stroke(
            rect,
            r,
            egui::Stroke::new(1.0, theme::with_alpha(Color32::WHITE, ha)),
            egui::StrokeKind::Inside,
        );
    }

    // 6. Faint dry top inner highlight.
    if rect.width() >= 4.0 && rect.height() >= 4.0 {
        let ta = coal::SHEET_TOP_SHEEN_ALPHA * op;
        if ta > 0.002 {
            let rim = directional_rim_mesh(rect, r, 1.0, ta, 0.0, 0.0, false);
            painter.add(Shape::mesh(rim));
        }
    }
}

/// Paints a monochrome bead-blasted coal toggle switch track interpolating smoothly between
/// deep matte black coal (OFF) and subtle lifted slate-graphite coal (ON).
pub(super) fn paint_coal_toggle_track(
    painter: &egui::Painter,
    rect: Rect,
    on_t: f32,
    hover: f32,
    opacity: f32,
) {
    let op = opacity.clamp(0.0, 1.0);
    if op <= 0.004 || !rect.is_positive() {
        return;
    }
    let t = on_t.clamp(0.0, 1.0);
    let h = hover.clamp(0.0, 1.0);
    let r = rect.height() * 0.5;
    let lift = |c: Color32| {
        let add = (4.0 * h).round() as u8;
        Color32::from_rgb(
            c.r().saturating_add(add),
            c.g().saturating_add(add),
            c.b().saturating_add(add),
        )
    };
    let top_c = lift(theme::lerp_color(coal::TOGGLE_OFF_TOP, coal::TOGGLE_ON_TOP, t));
    let bot_c = lift(theme::lerp_color(coal::TOGGLE_OFF_BOT, coal::TOGGLE_ON_BOT, t));
    let fill_mesh = rounded_coal_gradient_mesh(rect, r, top_c, bot_c, 0.96 * op);
    painter.add(Shape::mesh(fill_mesh));

    if rect.width() >= 20.0 {
        let ga = 0.028 * op;
        if ga > 0.001 {
            let ctx = painter.ctx();
            let grain = coal_grain_texture(ctx);
            let grain_mesh = rounded_coal_grain_mesh(rect, r, ga, ctx.pixels_per_point(), grain.id());
            painter.add(Shape::mesh(grain_mesh));
        }
    }

    let rim_a = (egui::lerp(0.085..=0.20, t) + 0.04 * h) * op;
    painter.rect_stroke(
        rect,
        r,
        egui::Stroke::new(1.0, theme::with_alpha(Color32::WHITE, rim_a)),
        egui::StrokeKind::Inside,
    );
}

/// Paints a smooth vertical gradient mesh whose bottom corners curve inward with `bottom_radius`,
/// keeping scroll-edge fades cleanly tucked inside rounded modal panels.
pub(super) fn paint_rounded_bottom_vgradient(
    painter: &egui::Painter,
    rect: Rect,
    bottom_radius: f32,
    top: Color32,
    bottom: Color32,
) {
    let w = rect.width();
    let h = rect.height();
    if w <= 0.5 || h <= 0.5 {
        return;
    }
    let r = bottom_radius.min(w * 0.5).min(h).max(0.0);
    let mut ys: Vec<f32> = Vec::with_capacity(COAL_CORNER_STEPS + 12);
    let body_end = rect.bottom() - r;
    const BODY_STEPS: usize = 8;
    for i in 0..=BODY_STEPS {
        let t = i as f32 / BODY_STEPS as f32;
        ys.push(egui::lerp(rect.top()..=body_end, t));
    }
    if r > 0.5 {
        for i in 1..=COAL_CORNER_STEPS {
            let a = std::f32::consts::FRAC_PI_2 * (i as f32 / COAL_CORNER_STEPS as f32);
            ys.push(body_end + r * a.sin());
        }
    }
    let mut mesh = Mesh::default();
    for (i, y) in ys.into_iter().enumerate() {
        let inset = if r > 0.5 && y > body_end {
            let dy = y - body_end;
            r - (r * r - dy * dy).max(0.0).sqrt()
        } else {
            0.0
        };
        let t = ((y - rect.top()) / h).clamp(0.0, 1.0);
        let s = t * t * (3.0 - 2.0 * t);
        let c = top.lerp_to_gamma(bottom, s);
        mesh.colored_vertex(pos2(rect.left() + inset, y), c);
        mesh.colored_vertex(pos2(rect.right() - inset, y), c);
        if i > 0 {
            let at = (i * 2) as u32;
            mesh.add_triangle(at - 2, at - 1, at);
            mesh.add_triangle(at - 1, at + 1, at);
        }
    }
    painter.add(Shape::mesh(mesh));
}

/// Paints a frosted-glass surface over `rect` using `spec`.
pub(super) fn paint_surface(painter: &egui::Painter, ctx: &Context, rect: Rect, spec: GlassSpec) {
    let op = spec.opacity.clamp(0.0, 1.0);
    if op <= 0.004 || !rect.is_positive() {
        return;
    }
    let radius = spec.radius.max(0.0).min(rect.width() * 0.5).min(rect.height() * 0.5);
    let light = theme::light();
    let gpu_glass = crate::shader::glass_ready() && !light && spec.blur > 0.0;

    // 1. Optional soft drop shadow.
    if let Some((oy, blur, alpha)) = spec.shadow {
        let a = alpha * op;
        if a > 0.003 {
            let shadow = egui::epaint::Shadow {
                offset: [0, oy.round() as i8],
                blur: blur.clamp(0.0, 255.0) as u8,
                spread: 0,
                color: theme::shade(a),
            };
            painter.add(shadow.as_shape(rect, egui::CornerRadius::same(radius.round() as u8)));
        }
    }

    // 2. Backdrop blur (GPU frosted glass when available).
    if gpu_glass {
        let frost = crate::shader::Frost {
            look: [spec.blur, spec.saturate, spec.contrast],
            radius,
            opacity: op,
            fade: 0.0,
        };
        if spec.edge_feather > 0.0 {
            crate::shader::frost_contained(painter, rect, frost, spec.edge_feather);
        } else {
            crate::shader::frost(painter, rect, frost);
        }
    }

    // 3. Backdrop-matched dark tint (or themed light surface).
    let tint_a = (if gpu_glass { spec.tint_alpha } else { spec.fallback_alpha }) * op;
    let tint_base = if light { theme::panel(1.0) } else { spec.tint_color };
    if tint_a > 0.002 {
        if spec.edge_feather > 0.0 {
            paint_feathered_tint(painter, rect, tint_base, tint_a, spec.edge_feather);
        } else {
            painter.rect_filled(rect, radius, theme::with_alpha(tint_base, tint_a));
        }
    }

    // 4. Subtle grain/noise overlay to suppress banding.
    let grain_a = spec.grain_alpha * op;
    if grain_a > 0.001 && !light {
        let grain = grain_texture(ctx);
        let mesh = rounded_grain_mesh(rect, radius, grain_a, spec.edge_feather, grain.id());
        painter.add(Shape::mesh(mesh));
    }

    // 5. Subtle upper sheen over the top 35% of the surface.
    let sheen_a = spec.top_sheen_alpha * op;
    if sheen_a > 0.002 && !light {
        let sheen_h = (rect.height() * 0.35).max(1.0);
        let sheen_rect = Rect::from_min_size(rect.min, vec2(rect.width(), sheen_h));
        if spec.edge_feather > 0.0 {
            let mut m = Mesh::default();
            let fx = spec.edge_feather.min(rect.width() * 0.45);
            let xs = [rect.left(), rect.left() + fx, rect.right() - fx, rect.right()];
            let ys = [sheen_rect.top(), sheen_rect.bottom()];
            for (yi, &y) in ys.iter().enumerate() {
                let vy = if yi == 0 { 1.0 } else { 0.0 };
                for (xi, &x) in xs.iter().enumerate() {
                    let vx = if xi == 0 || xi == 3 { 0.0 } else { 1.0 };
                    m.colored_vertex(pos2(x, y), theme::with_alpha(Color32::WHITE, sheen_a * vx * vy));
                }
            }
            for xi in 0..3u32 {
                let i0 = xi;
                let i1 = xi + 1;
                let i2 = xi + 4;
                let i3 = xi + 5;
                m.add_triangle(i0, i1, i3);
                m.add_triangle(i0, i3, i2);
            }
            painter.add(Shape::mesh(m));
        } else {
            super::shell::smooth_vgradient(
                painter,
                sheen_rect,
                theme::with_alpha(Color32::WHITE, sheen_a),
                Color32::TRANSPARENT,
            );
        }
    }

    // 6. 1 px directional top-lit rim highlight fading downward.
    if (spec.rim_top_alpha > 0.001 || spec.rim_bottom_alpha > 0.001) && rect.width() >= 4.0 && rect.height() >= 4.0 {
        let rim = directional_rim_mesh(rect, radius, op, spec.rim_top_alpha, spec.rim_bottom_alpha, spec.edge_feather, light);
        painter.add(Shape::mesh(rim));
    }
}

fn smoothstep01(x: f32) -> f32 {
    let t = x.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn h_feather_factor(x: f32, rect: Rect, feather: f32) -> f32 {
    if feather <= 0.0 {
        return 1.0;
    }
    let d = (x - rect.left()).min(rect.right() - x);
    smoothstep01(d / feather)
}

fn v_feather_factor(y: f32, rect: Rect, feather: f32) -> f32 {
    if feather <= 0.0 {
        return 1.0;
    }
    let d = (y - rect.top()).min(rect.bottom() - y);
    smoothstep01(d / feather)
}

/// 3×3 feathered tint quad mesh so whisper-light glass edges dissolve softly without a hard pill border.
fn paint_feathered_tint(painter: &egui::Painter, rect: Rect, base: Color32, alpha: f32, feather: f32) {
    let fx = (feather * 1.35).min(rect.width() * 0.45);
    let fy = (feather * 0.65).min(rect.height() * 0.40);
    let xs = [rect.left(), rect.left() + fx, rect.right() - fx, rect.right()];
    let ys = [rect.top(), rect.top() + fy, rect.bottom() - fy, rect.bottom()];
    let mut mesh = Mesh::default();
    for (yi, &y) in ys.iter().enumerate() {
        let vy = if yi == 0 || yi == 3 { 0.0 } else { 1.0 };
        for (xi, &x) in xs.iter().enumerate() {
            let vx = if xi == 0 || xi == 3 { 0.0 } else { 1.0 };
            mesh.colored_vertex(pos2(x, y), theme::with_alpha(base, alpha * vx * vy));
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
    painter.add(Shape::mesh(mesh));
}

/// Returns a deterministic 64×64 repeating monochrome noise texture cached in egui temp data.
fn grain_texture(ctx: &Context) -> TextureHandle {
    let id = egui::Id::unique("glass-grain-tex");
    if let Some(tex) = ctx.data(|d| d.get_temp::<TextureHandle>(id)) {
        return tex;
    }
    let mut pixels = Vec::with_capacity(GRAIN_SIZE * GRAIN_SIZE);
    let mut state: u32 = 0x9E37_79B9;
    for _ in 0..(GRAIN_SIZE * GRAIN_SIZE) {
        // Xorshift32: deterministic, fast, zero external deps.
        state ^= state << 13;
        state ^= state >> 17;
        state ^= state << 5;
        let lum = (state >> 24) as u8;
        pixels.push(Color32::from_rgba_unmultiplied(lum, lum, lum, 255));
    }
    let img = egui::ColorImage::new([GRAIN_SIZE, GRAIN_SIZE], pixels);
    let opts = TextureOptions {
        magnification: egui::TextureFilter::Nearest,
        minification: egui::TextureFilter::Nearest,
        wrap_mode: egui::TextureWrapMode::Repeat,
        mipmap_mode: None,
    };
    let tex = ctx.load_texture("glass-grain", img, opts);
    ctx.data_mut(|d| d.insert_temp(id, tex.clone()));
    tex
}

/// Deterministic 2D hash returning a float in `[0.0, 1.0)` with zero external dependencies.
fn splitmix_hash(x: u32, y: u32, seed: u32) -> f32 {
    let mut z = (x.wrapping_mul(0x9E37_79B9) ^ y.wrapping_mul(0x85EB_CA6B) ^ seed).wrapping_add(0xC2B2_AE35);
    z = (z ^ (z >> 16)).wrapping_mul(0x7FEB_352D);
    z = (z ^ (z >> 15)).wrapping_mul(0x846C_A68B);
    z = z ^ (z >> 16);
    (z as f32) / (u32::MAX as f32 + 1.0)
}

/// Generates a seamless, tileable monochrome bead-blasted matte texture (`size × size`).
/// Blends tight triangular per-pixel micro-grit (0.78) with a toroidally wrapped 2 px coarse
/// speckle field (0.22) so seams are invisible and the grain reads dry and tactile.
fn build_bead_blasted_tile(size: usize) -> Vec<Color32> {
    let coarse_n = (size / 2).max(1) as u32;
    let coarse_val = |cx: u32, cy: u32| -> f32 {
        let wx = cx % coarse_n;
        let wy = cy % coarse_n;
        splitmix_hash(wx, wy, 0x517C_C1B7) * 2.0 - 1.0
    };
    let mut pixels = Vec::with_capacity(size * size);
    for y in 0..size {
        let fy = (y as f32) * 0.5;
        let y0 = fy.floor() as u32;
        let ty = fy - y0 as f32;
        let y1 = y0 + 1;
        for x in 0..size {
            let fx = (x as f32) * 0.5;
            let x0 = fx.floor() as u32;
            let tx = fx - x0 as f32;
            let x1 = x0 + 1;

            let u1 = splitmix_hash(x as u32, y as u32, 0x9E37_79B9);
            let u2 = splitmix_hash(x as u32, y as u32, 0x243F_6A88);
            let micro = u1 + u2 - 1.0;

            let c00 = coarse_val(x0, y0);
            let c10 = coarse_val(x1, y0);
            let c01 = coarse_val(x0, y1);
            let c11 = coarse_val(x1, y1);
            let top = c00 + (c10 - c00) * tx;
            let bot = c01 + (c11 - c01) * tx;
            let speckle = top + (bot - top) * ty;

            let v = (micro * 0.78 + speckle * 0.22).clamp(-1.0, 1.0);
            let lum = (118.0 + v * 114.0).round().clamp(8.0, 242.0) as u8;
            pixels.push(Color32::from_rgba_unmultiplied(lum, lum, lum, 255));
        }
    }
    pixels
}

/// Returns a deterministic 128×128 seamless bead-blasted matte grain texture cached per context.
fn coal_grain_texture(ctx: &Context) -> TextureHandle {
    let id = egui::Id::unique("coal-bead-grain-tex");
    if let Some(tex) = ctx.data(|d| d.get_temp::<TextureHandle>(id)) {
        return tex;
    }
    let pixels = build_bead_blasted_tile(COAL_GRAIN_SIZE);
    let img = egui::ColorImage::new([COAL_GRAIN_SIZE, COAL_GRAIN_SIZE], pixels);
    let opts = TextureOptions {
        magnification: egui::TextureFilter::Linear,
        minification: egui::TextureFilter::Linear,
        wrap_mode: egui::TextureWrapMode::Repeat,
        mipmap_mode: None,
    };
    let tex = ctx.load_texture("coal-bead-grain", img, opts);
    ctx.data_mut(|d| d.insert_temp(id, tex.clone()));
    tex
}

fn rounded_perimeter(rect: Rect, radius: f32) -> Vec<Pos2> {
    rounded_perimeter_steps(rect, radius, CORNER_STEPS)
}

fn rounded_perimeter_steps(rect: Rect, radius: f32, steps: usize) -> Vec<Pos2> {
    let r = radius.max(0.0).min(rect.width() * 0.5).min(rect.height() * 0.5);
    if r <= 0.5 {
        return vec![
            rect.left_top(),
            rect.right_top(),
            rect.right_bottom(),
            rect.left_bottom(),
        ];
    }
    let mut pts = Vec::with_capacity((steps + 1) * 4);
    let corners = [
        (pos2(rect.right() - r, rect.top() + r), -std::f32::consts::FRAC_PI_2, 0.0),
        (pos2(rect.right() - r, rect.bottom() - r), 0.0, std::f32::consts::FRAC_PI_2),
        (pos2(rect.left() + r, rect.bottom() - r), std::f32::consts::FRAC_PI_2, std::f32::consts::PI),
        (pos2(rect.left() + r, rect.top() + r), std::f32::consts::PI, std::f32::consts::PI * 1.5),
    ];
    for (center, a0, a1) in corners {
        for i in 0..=steps {
            let a = a0 + (a1 - a0) * (i as f32 / steps as f32);
            pts.push(center + vec2(a.cos(), a.sin()) * r);
        }
    }
    pts
}

fn rounded_coal_gradient_mesh(rect: Rect, radius: f32, top: Color32, bottom: Color32, alpha: f32) -> Mesh {
    let inner_rect = rect.shrink(0.5);
    let r_in = (radius - 0.5).max(0.0);
    let inner = rounded_perimeter_steps(inner_rect, r_in, COAL_CORNER_STEPS);
    let outer = rounded_perimeter_steps(rect, radius, COAL_CORNER_STEPS);
    let n = inner.len().min(outer.len());
    let h = rect.height().max(1.0);
    let color_at = |y: f32, a: f32| {
        let t = ((y - rect.top()) / h).clamp(0.0, 1.0);
        theme::with_alpha(theme::lerp_color(top, bottom, t), a)
    };
    let mut mesh = Mesh::default();
    let center = rect.center();
    mesh.colored_vertex(center, color_at(center.y, alpha));
    for i in 0..n {
        mesh.colored_vertex(inner[i], color_at(inner[i].y, alpha));
        mesh.colored_vertex(outer[i], color_at(outer[i].y, 0.0));
    }
    let nu = n as u32;
    for i in 0..nu {
        let j = (i + 1) % nu;
        let in0 = 1 + i * 2;
        let out0 = in0 + 1;
        let in1 = 1 + j * 2;
        let out1 = in1 + 1;
        mesh.add_triangle(0, in0, in1);
        mesh.add_triangle(in0, out0, out1);
        mesh.add_triangle(in0, out1, in1);
    }
    mesh
}

fn rounded_coal_grain_mesh(rect: Rect, radius: f32, alpha: f32, ppp: f32, tex_id: egui::TextureId) -> Mesh {
    let inner_rect = rect.shrink(0.5);
    let r_in = (radius - 0.5).max(0.0);
    let inner = rounded_perimeter_steps(inner_rect, r_in, COAL_CORNER_STEPS);
    let outer = rounded_perimeter_steps(rect, radius, COAL_CORNER_STEPS);
    let n = inner.len().min(outer.len());
    let inv_tile = ppp.max(1.0) / COAL_GRAIN_SIZE as f32;
    let uv_at = |p: Pos2| pos2((p.x - rect.left()) * inv_tile, (p.y - rect.top()) * inv_tile);
    let mut mesh = Mesh::with_texture(tex_id);
    let center = rect.center();
    mesh.vertices.push(Vertex {
        pos: center,
        uv: uv_at(center),
        color: theme::with_alpha(Color32::WHITE, alpha),
    });
    for i in 0..n {
        mesh.vertices.push(Vertex {
            pos: inner[i],
            uv: uv_at(inner[i]),
            color: theme::with_alpha(Color32::WHITE, alpha),
        });
        mesh.vertices.push(Vertex {
            pos: outer[i],
            uv: uv_at(outer[i]),
            color: Color32::TRANSPARENT,
        });
    }
    let nu = n as u32;
    for i in 0..nu {
        let j = (i + 1) % nu;
        let in0 = 1 + i * 2;
        let out0 = in0 + 1;
        let in1 = 1 + j * 2;
        let out1 = in1 + 1;
        mesh.add_triangle(0, in0, in1);
        mesh.add_triangle(in0, out0, out1);
        mesh.add_triangle(in0, out1, in1);
    }
    mesh
}

fn bottom_recess_mesh(rect: Rect, radius: f32, opacity: f32, alpha: f32) -> Mesh {
    let outer = rounded_perimeter_steps(rect, radius, COAL_CORNER_STEPS);
    let inner = rounded_perimeter_steps(rect.shrink(1.0), (radius - 1.0).max(0.0), COAL_CORNER_STEPS);
    let n = outer.len().min(inner.len());
    let h = rect.height().max(1.0);
    let mut mesh = Mesh::default();
    for i in 0..n {
        let po = outer[i];
        let pi = inner[i];
        let t = ((po.y - rect.top()) / h).clamp(0.0, 1.0);
        let grad = t.powf(2.0);
        let a = (alpha * grad * opacity).clamp(0.0, 1.0);
        let c = theme::with_alpha(Color32::BLACK, a);
        mesh.colored_vertex(po, c);
        mesh.colored_vertex(pi, c);
    }
    let nu = n as u32;
    for i in 0..nu {
        let j = (i + 1) % nu;
        let o0 = i * 2;
        let i0 = o0 + 1;
        let o1 = j * 2;
        let i1 = o1 + 1;
        mesh.add_triangle(o0, o1, i1);
        mesh.add_triangle(o0, i1, i0);
    }
    mesh
}

fn rounded_grain_mesh(rect: Rect, radius: f32, alpha: f32, feather: f32, tex_id: egui::TextureId) -> Mesh {
    let ring = rounded_perimeter(rect, radius);
    let mut mesh = Mesh::with_texture(tex_id);
    let uv_at = |p: Pos2| {
        pos2(
            (p.x - rect.left()) / GRAIN_SIZE as f32,
            (p.y - rect.top()) / GRAIN_SIZE as f32,
        )
    };
    let center = rect.center();
    let c_alpha = alpha * h_feather_factor(center.x, rect, feather);
    mesh.vertices.push(Vertex {
        pos: center,
        uv: uv_at(center),
        color: theme::with_alpha(Color32::WHITE, c_alpha),
    });
    for &p in &ring {
        let a = alpha * h_feather_factor(p.x, rect, feather) * v_feather_factor(p.y, rect, feather * 0.65);
        mesh.vertices.push(Vertex {
            pos: p,
            uv: uv_at(p),
            color: theme::with_alpha(Color32::WHITE, a),
        });
    }
    let n = ring.len() as u32;
    for i in 0..n {
        mesh.add_triangle(0, 1 + i, 1 + (i + 1) % n);
    }
    mesh
}

/// Builds a 1 px inner-ring quad strip around `rect` whose highlight fades from top to bottom.
fn directional_rim_mesh(
    rect: Rect,
    radius: f32,
    opacity: f32,
    top_alpha: f32,
    bottom_alpha: f32,
    feather: f32,
    light: bool,
) -> Mesh {
    let outer = rounded_perimeter(rect, radius);
    let inner = rounded_perimeter(rect.shrink(1.0), (radius - 1.0).max(0.0));
    let n = outer.len().min(inner.len());
    let h = rect.height().max(1.0);
    let rim_color = if light { Color32::BLACK } else { Color32::WHITE };
    let mut mesh = Mesh::default();
    let rim_feather = if feather > 0.0 { (feather * 2.4).min(rect.width() * 0.44) } else { 0.0 };
    for i in 0..n {
        let po = outer[i];
        let pi = inner[i];
        let t = ((po.y - rect.top()) / h).clamp(0.0, 1.0);
        let grad = bottom_alpha + (top_alpha - bottom_alpha) * (1.0 - t).powf(1.6);
        let a = (grad * opacity * h_feather_factor(po.x, rect, rim_feather)).clamp(0.0, 1.0);
        let c = theme::with_alpha(rim_color, a);
        mesh.colored_vertex(po, c);
        mesh.colored_vertex(pi, c);
    }
    let nu = n as u32;
    for i in 0..nu {
        let j = (i + 1) % nu;
        let o0 = i * 2;
        let i0 = o0 + 1;
        let o1 = j * 2;
        let i1 = o1 + 1;
        mesh.add_triangle(o0, o1, i1);
        mesh.add_triangle(o0, i1, i0);
    }
    mesh
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn backdrop_tint_stays_dark_and_preserves_monochrome() {
        let bright = backdrop_tint(Color32::from_rgb(255, 120, 40));
        assert!(bright.r() >= 10 && bright.r() <= 40);
        assert!(bright.g() >= 10 && bright.g() <= 40);
        assert!(bright.b() >= 10 && bright.b() <= 40);
        assert!(bright.r() > bright.b(), "warm accent should impart subtle warm cast");

        let gray = backdrop_tint(Color32::from_rgb(180, 180, 180));
        assert!(gray.r() >= 10 && gray.r() <= 40);
        assert!(gray.g() >= 10 && gray.g() <= 40);
        assert!(gray.b() >= 10 && gray.b() <= 40);
        assert!((gray.r() as i32 - gray.b() as i32).abs() <= 4, "monochrome art should stay near-neutral");
    }

    #[test]
    fn bead_blasted_tile_is_deterministic_and_wraps_seamlessly() {
        let size = COAL_GRAIN_SIZE;
        let a = build_bead_blasted_tile(size);
        let b = build_bead_blasted_tile(size);
        assert_eq!(a.len(), size * size);
        assert_eq!(a, b, "noise tile must be deterministic across calls");

        let lum = |x: usize, y: usize| a[y * size + x].r() as f64;
        let mut sum = 0.0;
        let mut sum_sq = 0.0;
        for y in 0..size {
            for x in 0..size {
                let v = lum(x, y);
                sum += v;
                sum_sq += v * v;
            }
        }
        let n = (size * size) as f64;
        let mean = sum / n;
        let variance = (sum_sq / n - mean * mean).max(0.0);
        let stddev = variance.sqrt();
        assert!((95.0..=145.0).contains(&mean), "mean {mean} should stay near neutral gray");
        assert!(stddev >= 20.0, "stddev {stddev} too flat for bead-blasted grit");

        let mut interior_diff = 0.0;
        let mut interior_count = 0.0;
        for y in 0..size {
            for x in 0..(size - 1) {
                interior_diff += (lum(x, y) - lum(x + 1, y)).abs();
                interior_count += 1.0;
            }
        }
        for y in 0..(size - 1) {
            for x in 0..size {
                interior_diff += (lum(x, y) - lum(x, y + 1)).abs();
                interior_count += 1.0;
            }
        }
        let avg_interior = interior_diff / interior_count;

        let mut seam_x_diff = 0.0;
        let mut seam_y_diff = 0.0;
        for y in 0..size {
            seam_x_diff += (lum(0, y) - lum(size - 1, y)).abs();
        }
        for x in 0..size {
            seam_y_diff += (lum(x, 0) - lum(x, size - 1)).abs();
        }
        let avg_seam_x = seam_x_diff / size as f64;
        let avg_seam_y = seam_y_diff / size as f64;
        assert!(
            avg_seam_x <= avg_interior * 1.15,
            "x wrap seam {avg_seam_x:.2} exceeds interior {avg_interior:.2}"
        );
        assert!(
            avg_seam_y <= avg_interior * 1.15,
            "y wrap seam {avg_seam_y:.2} exceeds interior {avg_interior:.2}"
        );
    }
}
