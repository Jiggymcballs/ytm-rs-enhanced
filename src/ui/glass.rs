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
/// Tile size for the cached monochrome noise texture.
const GRAIN_SIZE: usize = 64;
/// Number of tessellation steps per rounded corner.
const CORNER_STEPS: usize = 6;

/// Centralized matte coal frosted glass design tokens shared by the shell, Home, Explore,
/// and floating bottom player bar.
pub(super) mod coal {
    use egui::Color32;

    /// Deep cool matte charcoal base (`#101014`, slight slate/graphite bias, never muddy).
    pub(in crate::ui) const BASE: Color32 = Color32::from_rgb(16, 16, 20);
    /// Crisp off-white primary text (`#F2F2F5`).
    pub(in crate::ui) const TEXT_PRIMARY: Color32 = Color32::from_rgb(242, 242, 245);
    /// Neutral muted secondary / metadata text (`0.56` alpha, premultiplied).
    pub(in crate::ui) const TEXT_SECONDARY: Color32 = Color32::from_rgba_premultiplied(136, 136, 137, 143);
    /// Subtle tertiary labels (`0.40` alpha, premultiplied).
    #[allow(dead_code)]
    pub(in crate::ui) const TEXT_TERTIARY: Color32 = Color32::from_rgba_premultiplied(97, 97, 98, 102);
    /// Restrained outer hairline stroke alpha (`0.06–0.08`).
    pub(in crate::ui) const HAIRLINE_ALPHA: f32 = 0.07;
    /// Crisp 1 px top inner specular sheen alpha (`0.09–0.11`).
    pub(in crate::ui) const TOP_SHEEN_ALPHA: f32 = 0.10;
    /// Subtle tonal lift alphas for resting, hover, and active controls.
    pub(in crate::ui) const TONAL_REST: f32 = 0.03;
    pub(in crate::ui) const TONAL_HOVER: f32 = 0.07;
    pub(in crate::ui) const TONAL_ACTIVE: f32 = 0.12;
    /// Opaque-ish matte charcoal opacity behind pills to block colored backdrop bleed.
    pub(in crate::ui) const PILL_COAL_REST_ALPHA: f32 = 0.84;
    pub(in crate::ui) const PILL_COAL_HOVER_ALPHA: f32 = 0.88;
    pub(in crate::ui) const PILL_COAL_ACTIVE_ALPHA: f32 = 0.92;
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

/// Paints a borderless matte coal glass pill with optional subtle 1 px top inner sheen.
pub(super) fn paint_coal_pill(
    painter: &egui::Painter,
    rect: Rect,
    radius: f32,
    hover: f32,
    active: bool,
    with_sheen: bool,
) {
    let h = hover.clamp(0.0, 1.0);
    let r = radius.max(0.0).min(rect.width() * 0.5).min(rect.height() * 0.5);
    if theme::light() {
        let a = if active { 0.94 } else { 0.82 + 0.08 * h };
        painter.rect_filled(rect, r, theme::panel(a));
        return;
    }
    let shadow = egui::epaint::Shadow {
        offset: [0, 4],
        blur: 14,
        spread: 0,
        color: theme::shade(0.28),
    };
    painter.add(shadow.as_shape(rect, egui::CornerRadius::same(r.round() as u8)));
    let coal_a = if active {
        coal::PILL_COAL_ACTIVE_ALPHA
    } else {
        egui::lerp(coal::PILL_COAL_REST_ALPHA..=coal::PILL_COAL_HOVER_ALPHA, h)
    };
    painter.rect_filled(rect, r, theme::with_alpha(coal::BASE, coal_a));
    let lift_a = if active {
        coal::TONAL_ACTIVE
    } else {
        egui::lerp(coal::TONAL_REST..=coal::TONAL_HOVER, h)
    };
    painter.rect_filled(rect, r, theme::with_alpha(Color32::WHITE, lift_a));
    painter.rect_stroke(
        rect,
        r,
        egui::Stroke::new(1.0, theme::with_alpha(Color32::WHITE, coal::HAIRLINE_ALPHA)),
        egui::StrokeKind::Inside,
    );
    if with_sheen && rect.width() >= 4.0 && rect.height() >= 4.0 {
        let top_a = if active { 0.11 } else { 0.09 + 0.02 * h };
        let rim = directional_rim_mesh(rect, r, 1.0, top_a, 0.0, 0.0, false);
        painter.add(Shape::mesh(rim));
    }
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

fn rounded_perimeter(rect: Rect, radius: f32) -> Vec<Pos2> {
    let r = radius.max(0.0).min(rect.width() * 0.5).min(rect.height() * 0.5);
    if r <= 0.5 {
        return vec![
            rect.left_top(),
            rect.right_top(),
            rect.right_bottom(),
            rect.left_bottom(),
        ];
    }
    let mut pts = Vec::with_capacity((CORNER_STEPS + 1) * 4);
    let corners = [
        (pos2(rect.right() - r, rect.top() + r), -std::f32::consts::FRAC_PI_2, 0.0),
        (pos2(rect.right() - r, rect.bottom() - r), 0.0, std::f32::consts::FRAC_PI_2),
        (pos2(rect.left() + r, rect.bottom() - r), std::f32::consts::FRAC_PI_2, std::f32::consts::PI),
        (pos2(rect.left() + r, rect.top() + r), std::f32::consts::PI, std::f32::consts::PI * 1.5),
    ];
    for (center, a0, a1) in corners {
        for i in 0..=CORNER_STEPS {
            let a = a0 + (a1 - a0) * (i as f32 / CORNER_STEPS as f32);
            pts.push(center + vec2(a.cos(), a.sin()) * r);
        }
    }
    pts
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
}
