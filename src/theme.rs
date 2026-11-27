use crate::models::AppTheme;
use egui::{
    pos2, vec2, Color32, FontData, FontDefinitions, FontFamily, Painter, Rect, Rounding, Stroke,
    Style, Theme, Visuals,
};

#[derive(Debug, Clone, Copy)]
pub struct ThemePalette {
    pub is_light: bool,
    pub swatch: Color32,
    pub bg_canvas: Color32,
    pub bg_sidebar: Color32,
    pub bg_card: Color32,
    pub bg_card_hover: Color32,
    pub bg_input: Color32,
    pub bg_subtle: Color32,
    pub nav_selected_bg: Color32,
    pub nav_hover_bg: Color32,

    pub border_subtle: Color32,
    pub border_hover: Color32,

    pub text_primary: Color32,
    pub text_secondary: Color32,
    pub text_muted: Color32,

    pub accent: Color32,
    pub accent_hover: Color32,
    pub accent_dim: Color32,

    pub glow_primary: Color32,
    pub glow_secondary: Color32,
    pub grid_dot: Color32,

    pub green_ok: Color32,
    pub green_dim: Color32,
    pub amber_warn: Color32,
    pub amber_dim: Color32,
    pub red_err: Color32,
    pub red_dim: Color32,
}

pub fn palette_for(theme: AppTheme) -> ThemePalette {
    match theme {
        AppTheme::Aurora => ThemePalette {
            is_light: false,
            swatch: Color32::from_rgb(56, 189, 248),
            bg_canvas: Color32::from_rgb(11, 15, 24),
            bg_sidebar: Color32::from_rgb(15, 20, 31),
            bg_card: Color32::from_rgba_unmultiplied(22, 29, 44, 232),
            bg_card_hover: Color32::from_rgba_unmultiplied(30, 39, 58, 244),
            bg_input: Color32::from_rgb(16, 22, 34),
            bg_subtle: Color32::from_rgb(28, 37, 54),
            nav_selected_bg: Color32::from_rgb(26, 41, 66),
            nav_hover_bg: Color32::from_rgb(21, 29, 45),
            border_subtle: Color32::from_rgb(38, 49, 71),
            border_hover: Color32::from_rgb(66, 92, 136),
            text_primary: Color32::from_rgb(242, 246, 255),
            text_secondary: Color32::from_rgb(168, 181, 206),
            text_muted: Color32::from_rgb(114, 128, 156),
            accent: Color32::from_rgb(37, 118, 245),
            accent_hover: Color32::from_rgb(56, 189, 248),
            accent_dim: Color32::from_rgba_unmultiplied(37, 118, 245, 42),
            glow_primary: Color32::from_rgb(14, 165, 233),
            glow_secondary: Color32::from_rgb(99, 102, 241),
            grid_dot: Color32::from_rgba_unmultiplied(125, 211, 252, 20),
            green_ok: Color32::from_rgb(16, 185, 129),
            green_dim: Color32::from_rgba_unmultiplied(16, 185, 129, 38),
            amber_warn: Color32::from_rgb(245, 158, 11),
            amber_dim: Color32::from_rgba_unmultiplied(245, 158, 11, 40),
            red_err: Color32::from_rgb(244, 63, 94),
            red_dim: Color32::from_rgba_unmultiplied(244, 63, 94, 42),
        },
        AppTheme::CyberViolet => ThemePalette {
            is_light: false,
            swatch: Color32::from_rgb(168, 85, 247),
            bg_canvas: Color32::from_rgb(10, 9, 18),
            bg_sidebar: Color32::from_rgb(15, 13, 26),
            bg_card: Color32::from_rgba_unmultiplied(23, 20, 39, 232),
            bg_card_hover: Color32::from_rgba_unmultiplied(33, 28, 56, 244),
            bg_input: Color32::from_rgb(17, 14, 30),
            bg_subtle: Color32::from_rgb(31, 26, 52),
            nav_selected_bg: Color32::from_rgb(44, 29, 77),
            nav_hover_bg: Color32::from_rgb(26, 22, 44),
            border_subtle: Color32::from_rgb(48, 39, 79),
            border_hover: Color32::from_rgb(112, 74, 178),
            text_primary: Color32::from_rgb(248, 245, 255),
            text_secondary: Color32::from_rgb(182, 171, 212),
            text_muted: Color32::from_rgb(126, 114, 158),
            accent: Color32::from_rgb(147, 51, 234),
            accent_hover: Color32::from_rgb(192, 132, 252),
            accent_dim: Color32::from_rgba_unmultiplied(168, 85, 247, 46),
            glow_primary: Color32::from_rgb(168, 85, 247),
            glow_secondary: Color32::from_rgb(236, 72, 153),
            grid_dot: Color32::from_rgba_unmultiplied(216, 180, 254, 20),
            green_ok: Color32::from_rgb(34, 197, 94),
            green_dim: Color32::from_rgba_unmultiplied(34, 197, 94, 38),
            amber_warn: Color32::from_rgb(251, 191, 36),
            amber_dim: Color32::from_rgba_unmultiplied(251, 191, 36, 40),
            red_err: Color32::from_rgb(251, 113, 133),
            red_dim: Color32::from_rgba_unmultiplied(251, 113, 133, 44),
        },
        AppTheme::Emerald => ThemePalette {
            is_light: false,
            swatch: Color32::from_rgb(16, 185, 129),
            bg_canvas: Color32::from_rgb(9, 16, 14),
            bg_sidebar: Color32::from_rgb(13, 22, 19),
            bg_card: Color32::from_rgba_unmultiplied(19, 32, 28, 232),
            bg_card_hover: Color32::from_rgba_unmultiplied(26, 44, 38, 244),
            bg_input: Color32::from_rgb(14, 25, 21),
            bg_subtle: Color32::from_rgb(24, 41, 35),
            nav_selected_bg: Color32::from_rgb(19, 54, 43),
            nav_hover_bg: Color32::from_rgb(20, 34, 29),
            border_subtle: Color32::from_rgb(34, 58, 49),
            border_hover: Color32::from_rgb(45, 118, 92),
            text_primary: Color32::from_rgb(240, 253, 248),
            text_secondary: Color32::from_rgb(163, 196, 184),
            text_muted: Color32::from_rgb(108, 142, 130),
            accent: Color32::from_rgb(16, 163, 115),
            accent_hover: Color32::from_rgb(52, 211, 153),
            accent_dim: Color32::from_rgba_unmultiplied(16, 185, 129, 44),
            glow_primary: Color32::from_rgb(16, 185, 129),
            glow_secondary: Color32::from_rgb(6, 182, 212),
            grid_dot: Color32::from_rgba_unmultiplied(110, 231, 183, 20),
            green_ok: Color32::from_rgb(52, 211, 153),
            green_dim: Color32::from_rgba_unmultiplied(52, 211, 153, 38),
            amber_warn: Color32::from_rgb(245, 158, 11),
            amber_dim: Color32::from_rgba_unmultiplied(245, 158, 11, 40),
            red_err: Color32::from_rgb(248, 113, 113),
            red_dim: Color32::from_rgba_unmultiplied(248, 113, 113, 42),
        },
        AppTheme::SunsetEmber => ThemePalette {
            is_light: false,
            swatch: Color32::from_rgb(249, 115, 22),
            bg_canvas: Color32::from_rgb(17, 13, 12),
            bg_sidebar: Color32::from_rgb(23, 18, 16),
            bg_card: Color32::from_rgba_unmultiplied(32, 25, 22, 234),
            bg_card_hover: Color32::from_rgba_unmultiplied(44, 34, 30, 244),
            bg_input: Color32::from_rgb(24, 19, 17),
            bg_subtle: Color32::from_rgb(42, 32, 28),
            nav_selected_bg: Color32::from_rgb(64, 36, 24),
            nav_hover_bg: Color32::from_rgb(34, 26, 23),
            border_subtle: Color32::from_rgb(58, 44, 38),
            border_hover: Color32::from_rgb(138, 78, 46),
            text_primary: Color32::from_rgb(255, 247, 240),
            text_secondary: Color32::from_rgb(204, 182, 168),
            text_muted: Color32::from_rgb(146, 124, 112),
            accent: Color32::from_rgb(234, 88, 12),
            accent_hover: Color32::from_rgb(251, 146, 60),
            accent_dim: Color32::from_rgba_unmultiplied(249, 115, 22, 44),
            glow_primary: Color32::from_rgb(249, 115, 22),
            glow_secondary: Color32::from_rgb(225, 29, 72),
            grid_dot: Color32::from_rgba_unmultiplied(253, 186, 116, 20),
            green_ok: Color32::from_rgb(34, 197, 94),
            green_dim: Color32::from_rgba_unmultiplied(34, 197, 94, 38),
            amber_warn: Color32::from_rgb(251, 191, 36),
            amber_dim: Color32::from_rgba_unmultiplied(251, 191, 36, 40),
            red_err: Color32::from_rgb(244, 63, 94),
            red_dim: Color32::from_rgba_unmultiplied(244, 63, 94, 42),
        },
        AppTheme::NordicLight => ThemePalette {
            is_light: true,
            swatch: Color32::from_rgb(226, 236, 252),
            bg_canvas: Color32::from_rgb(240, 244, 251),
            bg_sidebar: Color32::from_rgb(248, 250, 254),
            bg_card: Color32::from_rgba_unmultiplied(255, 255, 255, 236),
            bg_card_hover: Color32::from_rgba_unmultiplied(247, 250, 255, 250),
            bg_input: Color32::from_rgb(255, 255, 255),
            bg_subtle: Color32::from_rgb(229, 236, 246),
            nav_selected_bg: Color32::from_rgb(219, 234, 254),
            nav_hover_bg: Color32::from_rgb(235, 241, 250),
            border_subtle: Color32::from_rgb(206, 217, 232),
            border_hover: Color32::from_rgb(132, 164, 218),
            text_primary: Color32::from_rgb(15, 23, 42),
            text_secondary: Color32::from_rgb(71, 85, 105),
            text_muted: Color32::from_rgb(116, 130, 152),
            accent: Color32::from_rgb(37, 99, 235),
            accent_hover: Color32::from_rgb(29, 78, 216),
            accent_dim: Color32::from_rgba_unmultiplied(37, 99, 235, 28),
            glow_primary: Color32::from_rgb(56, 189, 248),
            glow_secondary: Color32::from_rgb(129, 140, 248),
            grid_dot: Color32::from_rgba_unmultiplied(37, 99, 235, 22),
            green_ok: Color32::from_rgb(5, 150, 105),
            green_dim: Color32::from_rgba_unmultiplied(16, 185, 129, 32),
            amber_warn: Color32::from_rgb(180, 83, 9),
            amber_dim: Color32::from_rgba_unmultiplied(245, 158, 11, 36),
            red_err: Color32::from_rgb(220, 38, 38),
            red_dim: Color32::from_rgba_unmultiplied(239, 68, 68, 32),
        },
    }
}

pub fn install_fonts(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();

    let win_fonts = std::path::Path::new(r"C:\Windows\Fonts");
    let segoe_candidates = [
        win_fonts.join("SegoeUIVF.ttf"),
        win_fonts.join("segoeui.ttf"),
    ];
    for path in &segoe_candidates {
        if let Ok(bytes) = std::fs::read(path) {
            fonts
                .font_data
                .insert("segoe".to_owned(), FontData::from_owned(bytes));
            fonts
                .families
                .entry(FontFamily::Proportional)
                .or_default()
                .insert(0, "segoe".to_owned());
            break;
        }
    }

    let sym_path = win_fonts.join("seguisym.ttf");
    if let Ok(bytes) = std::fs::read(&sym_path) {
        fonts
            .font_data
            .insert("seguisym".to_owned(), FontData::from_owned(bytes));
        if let Some(prop) = fonts.families.get_mut(&FontFamily::Proportional) {
            let idx = prop.len().min(1);
            prop.insert(idx, "seguisym".to_owned());
        }
    }

    let mono_candidates = [
        win_fonts.join("CascadiaCode.ttf"),
        win_fonts.join("consola.ttf"),
    ];
    for path in &mono_candidates {
        if let Ok(bytes) = std::fs::read(path) {
            fonts
                .font_data
                .insert("winmono".to_owned(), FontData::from_owned(bytes));
            fonts
                .families
                .entry(FontFamily::Monospace)
                .or_default()
                .insert(0, "winmono".to_owned());
            break;
        }
    }

    ctx.set_fonts(fonts);
}

pub fn apply_theme(ctx: &egui::Context, theme: AppTheme) {
    let pal = palette_for(theme);

    // Pin egui's theme explicitly so Windows Light/Dark OS mode never overrides our colors!
    ctx.set_theme(if pal.is_light {
        Theme::Light
    } else {
        Theme::Dark
    });

    let mut style = Style::default();
    style.animation_time = 0.11;
    style.spacing.item_spacing = vec2(8.0, 7.0);
    style.spacing.button_padding = vec2(12.0, 6.0);
    style.spacing.window_margin = egui::Margin::same(14.0);
    style.spacing.scroll.bar_width = 6.0;
    style.spacing.scroll.floating = true;

    let mut visuals = if pal.is_light {
        Visuals::light()
    } else {
        Visuals::dark()
    };
    visuals.panel_fill = pal.bg_canvas;
    visuals.window_fill = pal.bg_card;
    visuals.extreme_bg_color = pal.bg_input;
    visuals.faint_bg_color = pal.bg_subtle;
    visuals.override_text_color = Some(pal.text_primary);
    visuals.window_rounding = Rounding::same(10.0);
    visuals.window_stroke = Stroke::new(1.0_f32, pal.border_subtle);

    visuals.widgets.noninteractive.bg_fill = pal.bg_card;
    visuals.widgets.noninteractive.weak_bg_fill = pal.bg_card;
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, pal.border_subtle);
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, pal.text_primary);
    visuals.widgets.noninteractive.rounding = Rounding::same(7.0);

    visuals.widgets.inactive.bg_fill = pal.bg_subtle;
    visuals.widgets.inactive.weak_bg_fill = pal.bg_subtle;
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, pal.border_subtle);
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, pal.text_primary);
    visuals.widgets.inactive.rounding = Rounding::same(7.0);

    visuals.widgets.hovered.bg_fill = pal.bg_card_hover;
    visuals.widgets.hovered.weak_bg_fill = pal.bg_card_hover;
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, pal.border_hover);
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.0_f32, pal.text_primary);
    visuals.widgets.hovered.rounding = Rounding::same(7.0);
    visuals.widgets.hovered.expansion = 0.5;

    visuals.widgets.active.bg_fill = pal.accent;
    visuals.widgets.active.weak_bg_fill = pal.accent;
    visuals.widgets.active.bg_stroke = Stroke::new(1.0_f32, pal.accent_hover);
    visuals.widgets.active.fg_stroke = Stroke::new(1.0_f32, Color32::WHITE);
    visuals.widgets.active.rounding = Rounding::same(7.0);

    visuals.selection.bg_fill = pal.accent_dim;
    visuals.selection.stroke = Stroke::new(1.0_f32, pal.accent_hover);

    style.visuals = visuals;

    // Apply to BOTH Dark and Light slots so OS theme notifications cannot cause dark-on-dark or black-on-dark!
    ctx.set_style_of(Theme::Dark, style.clone());
    ctx.set_style_of(Theme::Light, style);
}

/// Paints soft ambient aurora radial glows + delicate geometric dot-grid behind the CentralPanel content.
pub fn draw_ambient_background(painter: &Painter, rect: Rect, pal: &ThemePalette) {
    let painter = painter.with_clip_rect(rect);

    // 1. Multi-step soft radial aurora orb in top-right
    let orb1_center = pos2(rect.right() - rect.width() * 0.16, rect.top() + 55.0);
    let max_r1 = rect.width().max(650.0) * 0.48;
    draw_soft_glow(&painter, orb1_center, max_r1, pal.glow_primary, if pal.is_light { 16 } else { 24 });

    // 2. Secondary ambient nebula orb in bottom-left
    let orb2_center = pos2(rect.left() + rect.width() * 0.14, rect.bottom() - 40.0);
    let max_r2 = rect.width().max(650.0) * 0.42;
    draw_soft_glow(&painter, orb2_center, max_r2, pal.glow_secondary, if pal.is_light { 14 } else { 20 });

    // 3. Subtle architectural dot-grid in upper canvas fading smoothly downward
    let step = 26.0_f32;
    let max_y = (rect.top() + 250.0).min(rect.bottom());
    let mut y = rect.top() + 14.0;
    while y < max_y {
        let fade = 1.0 - ((y - rect.top()) / 250.0).clamp(0.0, 1.0);
        let alpha = (pal.grid_dot.a() as f32 * fade) as u8;
        if alpha > 1 {
            let dot_col = Color32::from_rgba_unmultiplied(
                pal.grid_dot.r(),
                pal.grid_dot.g(),
                pal.grid_dot.b(),
                alpha,
            );
            let mut x = rect.left() + 18.0;
            while x < rect.right() - 10.0 {
                painter.circle_filled(pos2(x, y), 1.15, dot_col);
                x += step;
            }
        }
        y += step;
    }

    // 4. Subtle top edge horizon highlight line
    let top_glow = Color32::from_rgba_unmultiplied(
        pal.glow_primary.r(),
        pal.glow_primary.g(),
        pal.glow_primary.b(),
        if pal.is_light { 35 } else { 55 },
    );
    painter.line_segment(
        [pos2(rect.left() + 24.0, rect.top() + 0.5), pos2(rect.right() - 24.0, rect.top() + 0.5)],
        Stroke::new(1.0_f32, top_glow),
    );
}

fn draw_soft_glow(painter: &Painter, center: egui::Pos2, max_radius: f32, color: Color32, peak_alpha: u8) {
    let steps = 16;
    for i in 0..steps {
        let frac = 1.0 - (i as f32 / steps as f32);
        let radius = max_radius * frac;
        // Smooth quadratic falloff per concentric layer
        let layer_alpha = ((peak_alpha as f32 / steps as f32) * (1.35 - frac * 0.65)).max(1.0) as u8;
        let col = Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), layer_alpha);
        painter.circle_filled(center, radius, col);
    }
}

pub fn lerp_color(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let inv = 1.0 - t;
    Color32::from_rgba_unmultiplied(
        (a.r() as f32 * inv + b.r() as f32 * t) as u8,
        (a.g() as f32 * inv + b.g() as f32 * t) as u8,
        (a.b() as f32 * inv + b.b() as f32 * t) as u8,
        (a.a() as f32 * inv + b.a() as f32 * t) as u8,
    )
}
