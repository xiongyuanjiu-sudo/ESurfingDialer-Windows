use std::fs;
use std::sync::Arc;

use egui::{
    vec2, Align, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Frame,
    Label, Layout, Margin, RichText, Shadow, Stroke, TextStyle, Ui, Visuals,
};

use crate::data::settings::ThemeMode;

#[derive(Clone, Copy)]
pub struct Palette {
    pub dark: bool,
    pub bg: Color32,
    pub sidebar: Color32,
    pub titlebar: Color32,
    pub card: Color32,
    pub card_alt: Color32,
    pub card_hover: Color32,
    pub border: Color32,
    pub divider: Color32,
    pub text: Color32,
    pub text_secondary: Color32,
    pub muted: Color32,
    pub primary: Color32,
    pub primary_hover: Color32,
    pub primary_soft: Color32,
    pub online: Color32,
    pub online_soft: Color32,
    pub warn: Color32,
    pub error: Color32,
    pub error_soft: Color32,
    pub shadow_color: Color32,
}

impl Palette {
    pub fn from_dark(dark: bool) -> Self {
        if dark {
            Self {
                dark: true,
                bg: Color32::from_rgb(13, 16, 22),
                sidebar: Color32::from_rgb(18, 21, 29),
                titlebar: Color32::from_rgb(18, 21, 29),
                card: Color32::from_rgb(24, 28, 37),
                card_alt: Color32::from_rgb(31, 36, 48),
                card_hover: Color32::from_rgb(38, 44, 58),
                border: Color32::from_rgb(42, 49, 64),
                divider: Color32::from_rgba_unmultiplied(255, 255, 255, 16),
                text: Color32::from_rgb(241, 245, 249),
                text_secondary: Color32::from_rgb(200, 210, 224),
                muted: Color32::from_rgb(138, 150, 168),
                primary: Color32::from_rgb(82, 160, 255),
                primary_hover: Color32::from_rgb(110, 176, 255),
                primary_soft: Color32::from_rgba_unmultiplied(82, 160, 255, 28),
                online: Color32::from_rgb(52, 211, 153),
                online_soft: Color32::from_rgba_unmultiplied(52, 211, 153, 28),
                warn: Color32::from_rgb(251, 191, 36),
                error: Color32::from_rgb(248, 113, 113),
                error_soft: Color32::from_rgba_unmultiplied(248, 113, 113, 28),
                shadow_color: Color32::from_black_alpha(70),
            }
        } else {
            Self {
                dark: false,
                bg: Color32::from_rgb(244, 246, 250),
                sidebar: Color32::from_rgb(236, 240, 247),
                titlebar: Color32::from_rgb(236, 240, 247),
                card: Color32::from_rgb(255, 255, 255),
                card_alt: Color32::from_rgb(246, 248, 252),
                card_hover: Color32::from_rgb(237, 241, 248),
                border: Color32::from_rgb(226, 232, 240),
                divider: Color32::from_rgba_unmultiplied(15, 23, 42, 16),
                text: Color32::from_rgb(17, 24, 39),
                text_secondary: Color32::from_rgb(55, 65, 81),
                muted: Color32::from_rgb(100, 116, 139),
                primary: Color32::from_rgb(37, 99, 235),
                primary_hover: Color32::from_rgb(29, 78, 216),
                primary_soft: Color32::from_rgba_unmultiplied(37, 99, 235, 24),
                online: Color32::from_rgb(16, 163, 108),
                online_soft: Color32::from_rgba_unmultiplied(16, 163, 108, 24),
                warn: Color32::from_rgb(217, 119, 6),
                error: Color32::from_rgb(220, 38, 38),
                error_soft: Color32::from_rgba_unmultiplied(220, 38, 38, 22),
                shadow_color: Color32::from_rgba_unmultiplied(15, 23, 42, 12),
            }
        }
    }
}

pub fn bold_family() -> FontFamily {
    FontFamily::Name("cjk_bold".into())
}

pub fn semibold(text: impl Into<String>, size: f32, color: Color32) -> RichText {
    RichText::new(text)
        .font(FontId::new(size, bold_family()))
        .color(color)
}

pub fn install_cjk_fonts(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();

    let regular_candidates = [
        r"C:\Windows\Fonts\msyh.ttc",
        r"C:\Windows\Fonts\msyh.ttf",
        r"C:\Windows\Fonts\simhei.ttf",
        r"C:\Windows\Fonts\simsun.ttc",
    ];
    let mut regular_loaded = false;
    for path in regular_candidates {
        if let Ok(bytes) = fs::read(path) {
            fonts
                .font_data
                .insert("cjk_reg".to_owned(), Arc::new(FontData::from_owned(bytes)));
            fonts
                .families
                .entry(FontFamily::Proportional)
                .or_default()
                .insert(0, "cjk_reg".to_owned());
            fonts
                .families
                .entry(FontFamily::Monospace)
                .or_default()
                .push("cjk_reg".to_owned());
            regular_loaded = true;
            break;
        }
    }

    let bold_candidates = [
        r"C:\Windows\Fonts\msyhbd.ttc",
        r"C:\Windows\Fonts\msyhbd.ttf",
    ];
    let mut bold_loaded = false;
    for path in bold_candidates {
        if let Ok(bytes) = fs::read(path) {
            fonts
                .font_data
                .insert("cjk_bold".to_owned(), Arc::new(FontData::from_owned(bytes)));
            fonts
                .families
                .insert(bold_family(), vec!["cjk_bold".to_owned()]);
            bold_loaded = true;
            break;
        }
    }
    if !bold_loaded {
        let fallback = if regular_loaded {
            vec!["cjk_reg".to_owned()]
        } else {
            fonts
                .families
                .get(&FontFamily::Proportional)
                .cloned()
                .unwrap_or_default()
        };
        fonts.families.insert(bold_family(), fallback);
    } else if let Some(prop) = fonts.families.get(&FontFamily::Proportional).cloned() {
        let entry = fonts.families.entry(bold_family()).or_default();
        for name in prop {
            if !entry.contains(&name) {
                entry.push(name);
            }
        }
    }

    ctx.set_fonts(fonts);
}

pub fn resolve_is_dark(ctx: &egui::Context, mode: ThemeMode) -> bool {
    match mode {
        ThemeMode::Light => false,
        ThemeMode::Dark => true,
        ThemeMode::System => ctx.system_theme() == Some(egui::Theme::Dark),
    }
}

pub fn apply_theme_if_needed(
    ctx: &egui::Context,
    mode: ThemeMode,
    last_dark: &mut Option<bool>,
) -> Palette {
    let dark = resolve_is_dark(ctx, mode);
    let pal = Palette::from_dark(dark);
    if *last_dark == Some(dark) {
        return pal;
    }
    *last_dark = Some(dark);

    let mut visuals = if dark {
        Visuals::dark()
    } else {
        Visuals::light()
    };
    visuals.panel_fill = pal.bg;
    visuals.window_fill = pal.card;
    visuals.extreme_bg_color = pal.card_alt;
    visuals.faint_bg_color = pal.card_alt;
    visuals.window_corner_radius = CornerRadius::same(14);
    visuals.window_stroke = Stroke::new(1.0_f32, pal.border);
    visuals.popup_shadow = Shadow {
        offset: [0, 8],
        blur: 20,
        spread: 0,
        color: pal.shadow_color,
    };
    visuals.widgets.noninteractive.bg_fill = pal.card;
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, pal.divider);
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, pal.text);
    visuals.widgets.inactive.bg_fill = pal.card_alt;
    visuals.widgets.inactive.weak_bg_fill = pal.card_alt;
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, pal.border);
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, pal.text_secondary);
    visuals.widgets.inactive.corner_radius = CornerRadius::same(8);
    visuals.widgets.hovered.bg_fill = pal.card_hover;
    visuals.widgets.hovered.weak_bg_fill = pal.card_hover;
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, pal.primary);
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.0_f32, pal.text);
    visuals.widgets.hovered.corner_radius = CornerRadius::same(8);
    visuals.widgets.active.bg_fill = pal.primary_soft;
    visuals.widgets.active.bg_stroke = Stroke::new(1.0_f32, pal.primary);
    visuals.widgets.active.fg_stroke = Stroke::new(1.0_f32, pal.primary);
    visuals.widgets.active.corner_radius = CornerRadius::same(8);
    visuals.widgets.open.bg_fill = pal.card_alt;
    visuals.widgets.open.bg_stroke = Stroke::new(1.0_f32, pal.primary);
    visuals.widgets.open.corner_radius = CornerRadius::same(8);
    visuals.selection.bg_fill = pal.primary;
    visuals.selection.stroke = Stroke::new(1.0_f32, Color32::WHITE);
    visuals.text_cursor.stroke = Stroke::new(1.5_f32, pal.primary);
    ctx.set_visuals(visuals);

    let mut style = (*ctx.style()).clone();
    style.spacing.item_spacing = vec2(8.0, 8.0);
    style.spacing.button_padding = vec2(12.0, 6.0);
    style.spacing.text_edit_width = 220.0;
    style.spacing.scroll.floating = true;
    style.spacing.scroll.bar_width = 5.0;
    style.spacing.scroll.bar_inner_margin = 2.0;
    style.spacing.scroll.bar_outer_margin = 2.0;
    style.text_styles.insert(
        TextStyle::Heading,
        FontId::new(19.0, bold_family()),
    );
    style
        .text_styles
        .insert(TextStyle::Body, FontId::new(13.0, FontFamily::Proportional));
    style.text_styles.insert(
        TextStyle::Button,
        FontId::new(13.0, FontFamily::Proportional),
    );
    style.text_styles.insert(
        TextStyle::Small,
        FontId::new(11.5, FontFamily::Proportional),
    );
    style.text_styles.insert(
        TextStyle::Monospace,
        FontId::new(12.0, FontFamily::Monospace),
    );
    ctx.set_style(style);

    pal
}

/// Clean elevated surface card with zero harsh inner stripes.
pub fn card(pal: Palette) -> Frame {
    Frame::NONE
        .fill(pal.card)
        .stroke(Stroke::new(1.0_f32, pal.border))
        .corner_radius(CornerRadius::same(14))
        .inner_margin(Margin::same(16))
        .shadow(Shadow {
            offset: [0, 2],
            blur: 10,
            spread: 0,
            color: pal.shadow_color,
        })
}

/// Subtle tonal inset surface (no heavy border — prevents nested wireframe clutter).
pub fn inset_box(pal: Palette) -> Frame {
    Frame::NONE
        .fill(pal.card_alt)
        .corner_radius(CornerRadius::same(10))
        .inner_margin(Margin::symmetric(14, 10))
}

pub fn modal_frame(pal: Palette) -> Frame {
    Frame::NONE
        .fill(pal.card)
        .stroke(Stroke::new(1.0_f32, pal.border))
        .corner_radius(CornerRadius::same(16))
        .inner_margin(Margin::same(22))
        .shadow(Shadow {
            offset: [0, 12],
            blur: 32,
            spread: 0,
            color: Color32::from_black_alpha(if pal.dark { 150 } else { 55 }),
        })
}

pub fn status_badge(ui: &mut Ui, text: &str, color: Color32) {
    let is_neutral = (color.r() as i32 - color.g() as i32).abs() < 28
        && (color.g() as i32 - color.b() as i32).abs() < 34;
    let (bg, fg) = if is_neutral {
        let dark = ui.visuals().dark_mode;
        if dark {
            (Color32::from_rgb(42, 50, 66), Color32::from_rgb(203, 213, 225))
        } else {
            (Color32::from_rgb(232, 237, 245), Color32::from_rgb(71, 85, 105))
        }
    } else {
        (Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), 28), color)
    };
    Frame::NONE
        .fill(bg)
        .corner_radius(CornerRadius::same(99))
        .inner_margin(Margin::symmetric(10, 3))
        .show(ui, |ui| {
            ui.add(
                Label::new(
                    RichText::new(text)
                        .font(FontId::new(11.0, bold_family()))
                        .color(fg),
                )
                .wrap_mode(egui::TextWrapMode::Extend),
            );
        });
}

/// Mathematically overlap-proof two-column row with natural left-to-right content inside the right slot.
/// `left_w + gap + right_w == available_width` exactly.
pub fn split_row(
    ui: &mut Ui,
    gap: f32,
    right_w: f32,
    left: impl FnOnce(&mut Ui),
    right: impl FnOnce(&mut Ui),
) {
    let total = ui.available_width();
    let rw = right_w.min((total * 0.56).max(48.0));
    let lw = (total - rw - gap).max(60.0);
    let old_sx = ui.spacing().item_spacing.x;

    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        ui.allocate_ui_with_layout(vec2(lw, 0.0), Layout::top_down(Align::LEFT), |ui| {
            ui.set_min_width(lw);
            ui.set_max_width(lw);
            ui.spacing_mut().item_spacing.x = old_sx;
            left(ui);
        });
        ui.add_space(gap);
        ui.allocate_ui_with_layout(vec2(rw, 0.0), Layout::right_to_left(Align::Center), |ui| {
            ui.set_min_width(rw);
            ui.set_max_width(rw);
            ui.spacing_mut().item_spacing.x = old_sx;
            right(ui);
        });
    });
}

/// Returns a visible soft icon tile background even when `accent` is neutral/muted.
pub fn icon_tile_bg(accent: Color32, pal: Palette) -> Color32 {
    let is_neutral = (accent.r() as i32 - accent.g() as i32).abs() < 28
        && (accent.g() as i32 - accent.b() as i32).abs() < 34;
    if is_neutral {
        if pal.dark {
            Color32::from_rgb(42, 50, 66)
        } else {
            Color32::from_rgb(233, 238, 246)
        }
    } else {
        Color32::from_rgba_unmultiplied(accent.r(), accent.g(), accent.b(), 26)
    }
}

/// Top-aligned overlap-proof two-column layout with automatic stacking below `stack_threshold`.
pub fn responsive_pair(
    ui: &mut Ui,
    gap: f32,
    stack_threshold: f32,
    left_ratio: f32,
    left: impl FnOnce(&mut Ui),
    right: impl FnOnce(&mut Ui),
) {
    let total = ui.available_width();
    if total < stack_threshold {
        left(ui);
        ui.add_space(gap);
        right(ui);
        return;
    }
    let lw = ((total - gap) * left_ratio).floor();
    let rw = (total - gap - lw).max(80.0);
    let old_sx = ui.spacing().item_spacing.x;
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        ui.allocate_ui_with_layout(vec2(lw, 0.0), Layout::top_down(Align::LEFT), |ui| {
            ui.set_max_width(lw);
            ui.spacing_mut().item_spacing.x = old_sx;
            left(ui);
        });
        ui.add_space(gap);
        ui.allocate_ui_with_layout(vec2(rw, 0.0), Layout::top_down(Align::LEFT), |ui| {
            ui.set_max_width(rw);
            ui.spacing_mut().item_spacing.x = old_sx;
            right(ui);
        });
    });
}

/// Exact non-overlapping multi-column grid that automatically collapses to fewer columns on narrow windows.
pub fn responsive_grid<T>(
    ui: &mut Ui,
    items: &[T],
    min_col_w: f32,
    max_cols: usize,
    gap: f32,
    mut draw: impl FnMut(&mut Ui, &T),
) {
    if items.is_empty() {
        return;
    }
    let total = ui.available_width();
    let raw_cols = ((total + gap) / (min_col_w + gap)).floor() as usize;
    let mut cols = raw_cols.clamp(1, max_cols.min(items.len()));
    // Avoid ugly 3+1 orphan rows for 4-item grids (use 2x2 instead)
    if cols > 2 && items.len() % cols == 1 && items.len() % (cols - 1) == 0 {
        cols -= 1;
    }
    let col_w = ((total - gap * (cols.saturating_sub(1)) as f32) / cols as f32).max(80.0);
    let old_sx = ui.spacing().item_spacing.x;

    for (row_idx, chunk) in items.chunks(cols).enumerate() {
        if row_idx > 0 {
            ui.add_space(gap);
        }
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            for (c_idx, item) in chunk.iter().enumerate() {
                if c_idx > 0 {
                    ui.add_space(gap);
                }
                ui.allocate_ui_with_layout(
                    vec2(col_w, 0.0),
                    Layout::top_down(Align::LEFT),
                    |ui| {
                        ui.set_max_width(col_w);
                        ui.spacing_mut().item_spacing.x = old_sx;
                        draw(ui, item);
                    },
                );
            }
        });
    }
}

/// Subtle inset horizontal divider.
pub fn hairline(ui: &mut Ui, pal: Palette) {
    let rect = ui.available_rect_before_wrap();
    let y = rect.top();
    ui.painter().line_segment(
        [egui::pos2(rect.left(), y), egui::pos2(rect.right(), y)],
        Stroke::new(1.0_f32, pal.divider),
    );
    ui.add_space(1.0);
}

/// Consistent page header row at top of every view.
pub fn page_header(
    ui: &mut Ui,
    title: &str,
    subtitle: &str,
    pal: Palette,
    right_w: f32,
    right: impl FnOnce(&mut Ui),
) {
    split_row(
        ui,
        12.0,
        right_w,
        |ui| {
            ui.label(semibold(title, 20.0, pal.text));
            if !subtitle.is_empty() {
                ui.add_space(2.0);
                ui.add(Label::new(RichText::new(subtitle).size(12.5).color(pal.muted)).wrap());
            }
        },
        right,
    );
    ui.add_space(12.0);
}

/// Safe wrapped key-value row with selectable monospace value (guaranteed no overflow).
pub fn kv_row(ui: &mut Ui, label: &str, value: &str, label_w: f32, pal: Palette) {
    let total = ui.available_width();
    let val_w = (total - label_w - 8.0).max(60.0);
    let old_sx = ui.spacing().item_spacing.x;
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        ui.allocate_ui_with_layout(vec2(label_w, 0.0), Layout::left_to_right(Align::Min), |ui| {
            ui.label(RichText::new(label).size(12.2).color(pal.muted));
        });
        ui.add_space(8.0);
        ui.allocate_ui_with_layout(vec2(val_w, 0.0), Layout::left_to_right(Align::Min), |ui| {
            ui.set_max_width(val_w);
            ui.spacing_mut().item_spacing.x = old_sx;
            ui.add(
                Label::new(
                    RichText::new(value)
                        .size(12.2)
                        .color(pal.text)
                        .monospace(),
                )
                .wrap()
                .selectable(true),
            );
        });
    });
}

/// Key-value row whose value highlights on hover and copies on click. Returns `true` if clicked.
pub fn kv_row_copyable(ui: &mut Ui, label: &str, value: &str, label_w: f32, pal: Palette) -> bool {
    let can_copy = !value.trim().is_empty() && value.trim() != "-";
    if !can_copy {
        kv_row(ui, label, value, label_w, pal);
        return false;
    }

    let mut clicked = false;
    let total = ui.available_width();
    let val_w = (total - label_w - 8.0).max(60.0);
    let old_sx = ui.spacing().item_spacing.x;
    let pad_x = 4.0_f32;
    let inner_val_w = (val_w - pad_x * 2.0).max(40.0);
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        ui.allocate_ui_with_layout(vec2(label_w, 0.0), Layout::left_to_right(Align::Min), |ui| {
            ui.label(RichText::new(label).size(12.2).color(pal.muted));
        });
        ui.add_space(8.0);
        let resp = ui.allocate_ui_with_layout(
            vec2(val_w, 0.0),
            Layout::left_to_right(Align::Min),
            |ui| {
                ui.set_max_width(val_w);
                ui.spacing_mut().item_spacing.x = old_sx;
                let bg_slot = ui.painter().add(egui::Shape::Noop);
                let text_resp = ui.allocate_ui_with_layout(
                    vec2(inner_val_w, 0.0),
                    Layout::left_to_right(Align::Min),
                    |ui| {
                        ui.add_space(pad_x);
                        ui.add(
                            Label::new(
                                RichText::new(value)
                                    .size(12.2)
                                    .color(pal.text)
                                    .monospace(),
                            )
                            .wrap()
                            .sense(egui::Sense::click()),
                        )
                    },
                );
                let hit_rect = text_resp.response.rect.expand2(vec2(pad_x, 1.0));
                let interact = ui.interact(
                    hit_rect,
                    ui.id().with(("kv_copy", label)),
                    egui::Sense::click(),
                );
                if interact.hovered() || text_resp.inner.hovered() {
                    ui.painter().set(
                        bg_slot,
                        egui::Shape::rect_filled(hit_rect, CornerRadius::same(5), pal.card_hover),
                    );
                    ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                }
                if interact.clicked() || text_resp.inner.clicked() {
                    clicked = true;
                }
                interact.on_hover_text("点击复制");
            },
        );
        let _ = resp;
    });
    clicked
}
