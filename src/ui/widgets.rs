use std::f32::consts::PI;

use egui::{
    pos2, vec2, Align, Color32, CornerRadius, FontId, Label, Layout, Margin, Painter, Pos2,
    Rect, Response, RichText, Sense, Shape, Stroke, StrokeKind, Ui, Vec2,
};

use crate::core::engine::status::HeartbeatRecord;
use crate::ui::theme::{bold_family, card, icon_tile_bg, split_row, Palette};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum IconKind {
    Home,
    Accounts,
    Diagnostics,
    Logs,
    Settings,
    Wifi,
    Ethernet,
    Shield,
    Refresh,
    Swap,
    Send,
    Plus,
    Trash,
    Edit,
    Copy,
    Download,
    Sun,
    Moon,
    Minimize,
    Maximize,
    Restore,
    Close,
    Bolt,
    Clock,
    Pulse,
    Key,
    Folder,
    Eye,
    EyeOff,
}

pub fn paint_icon(painter: &Painter, center: Pos2, size: f32, kind: IconKind, color: Color32) {
    let s = size * 0.5;
    let st = Stroke::new((size * 0.095).clamp(1.2, 1.9), color);

    match kind {
        IconKind::Home => {
            let roof = vec![
                pos2(center.x - s * 0.85, center.y - s * 0.05),
                pos2(center.x, center.y - s * 0.82),
                pos2(center.x + s * 0.85, center.y - s * 0.05),
            ];
            painter.add(Shape::line(roof, st));
            let body = vec![
                pos2(center.x - s * 0.62, center.y - s * 0.15),
                pos2(center.x - s * 0.62, center.y + s * 0.78),
                pos2(center.x + s * 0.62, center.y + s * 0.78),
                pos2(center.x + s * 0.62, center.y - s * 0.15),
            ];
            painter.add(Shape::line(body, st));
            painter.rect_stroke(
                Rect::from_min_max(
                    pos2(center.x - s * 0.2, center.y + s * 0.22),
                    pos2(center.x + s * 0.2, center.y + s * 0.78),
                ),
                CornerRadius::same(1),
                st,
                StrokeKind::Middle,
            );
        }
        IconKind::Accounts => {
            painter.circle_stroke(pos2(center.x, center.y - s * 0.34), s * 0.34, st);
            arc_stroke(
                painter,
                pos2(center.x, center.y + s * 0.88),
                s * 0.68,
                PI * 1.15,
                PI * 1.85,
                st,
            );
        }
        IconKind::Diagnostics | IconKind::Pulse => {
            let pts = vec![
                pos2(center.x - s * 0.9, center.y + s * 0.05),
                pos2(center.x - s * 0.45, center.y + s * 0.05),
                pos2(center.x - s * 0.22, center.y - s * 0.68),
                pos2(center.x + s * 0.18, center.y + s * 0.68),
                pos2(center.x + s * 0.45, center.y + s * 0.05),
                pos2(center.x + s * 0.9, center.y + s * 0.05),
            ];
            painter.add(Shape::line(pts, st));
        }
        IconKind::Logs => {
            let r = Rect::from_center_size(center, vec2(s * 1.5, s * 1.65));
            painter.rect_stroke(r, CornerRadius::same(2), st, StrokeKind::Middle);
            for dy in [-0.36_f32, 0.0, 0.36] {
                let y = center.y + dy * s;
                painter.line_segment(
                    [pos2(center.x - s * 0.42, y), pos2(center.x + s * 0.42, y)],
                    st,
                );
            }
        }
        IconKind::Settings => {
            for (dy, knob_x) in [(-0.48_f32, 0.25_f32), (0.0, -0.3), (0.48, 0.35)] {
                let y = center.y + dy * s;
                painter.line_segment(
                    [pos2(center.x - s * 0.8, y), pos2(center.x + s * 0.8, y)],
                    st,
                );
                painter.circle_filled(pos2(center.x + knob_x * s, y), s * 0.18, color);
            }
        }
        IconKind::Wifi => {
            let base = pos2(center.x, center.y + s * 0.56);
            painter.circle_filled(base, (s * 0.17).max(1.5), color);
            arc_stroke(painter, base, s * 0.56, -PI * 0.78, -PI * 0.22, st);
            arc_stroke(painter, base, s * 0.98, -PI * 0.76, -PI * 0.24, st);
            arc_stroke(painter, base, s * 1.38, -PI * 0.74, -PI * 0.26, st);
        }
        IconKind::Ethernet => {
            let r = Rect::from_center_size(
                pos2(center.x, center.y - s * 0.08),
                vec2(s * 1.5, s * 1.25),
            );
            painter.rect_stroke(r, CornerRadius::same(2), st, StrokeKind::Middle);
            for dx in [-0.36_f32, 0.0, 0.36] {
                painter.line_segment(
                    [
                        pos2(center.x + dx * s, center.y - s * 0.4),
                        pos2(center.x + dx * s, center.y + s * 0.08),
                    ],
                    st,
                );
            }
            painter.line_segment(
                [
                    pos2(center.x - s * 0.35, center.y + s * 0.78),
                    pos2(center.x + s * 0.35, center.y + s * 0.78),
                ],
                st,
            );
        }
        IconKind::Shield => {
            let pts = vec![
                pos2(center.x, center.y - s * 0.85),
                pos2(center.x + s * 0.72, center.y - s * 0.52),
                pos2(center.x + s * 0.62, center.y + s * 0.2),
                pos2(center.x, center.y + s * 0.85),
                pos2(center.x - s * 0.62, center.y + s * 0.2),
                pos2(center.x - s * 0.72, center.y - s * 0.52),
                pos2(center.x, center.y - s * 0.85),
            ];
            painter.add(Shape::line(pts, st));
        }
        IconKind::Refresh => {
            arc_stroke(painter, center, s * 0.72, -PI * 0.25, PI * 1.45, st);
            let tip = pos2(center.x + s * 0.52, center.y - s * 0.52);
            painter.add(Shape::line(
                vec![
                    pos2(tip.x - s * 0.36, tip.y),
                    tip,
                    pos2(tip.x, tip.y + s * 0.36),
                ],
                st,
            ));
        }
        IconKind::Swap => {
            // Two opposing arrows (upper right-going, lower left-going).
            let y1 = center.y - s * 0.34;
            let y2 = center.y + s * 0.34;
            painter.line_segment([pos2(center.x - s * 0.78, y1), pos2(center.x + s * 0.72, y1)], st);
            painter.add(Shape::line(
                vec![
                    pos2(center.x + s * 0.36, y1 - s * 0.36),
                    pos2(center.x + s * 0.74, y1),
                    pos2(center.x + s * 0.36, y1 + s * 0.36),
                ],
                st,
            ));
            painter.line_segment([pos2(center.x + s * 0.78, y2), pos2(center.x - s * 0.72, y2)], st);
            painter.add(Shape::line(
                vec![
                    pos2(center.x - s * 0.36, y2 - s * 0.36),
                    pos2(center.x - s * 0.74, y2),
                    pos2(center.x - s * 0.36, y2 + s * 0.36),
                ],
                st,
            ));
        }
        IconKind::Send => {
            let pts = vec![
                pos2(center.x - s * 0.8, center.y - s * 0.1),
                pos2(center.x + s * 0.85, center.y - s * 0.72),
                pos2(center.x + s * 0.2, center.y + s * 0.8),
                pos2(center.x - s * 0.08, center.y + s * 0.12),
                pos2(center.x - s * 0.8, center.y - s * 0.1),
            ];
            painter.add(Shape::line(pts, st));
        }
        IconKind::Plus => {
            painter.line_segment(
                [pos2(center.x - s * 0.68, center.y), pos2(center.x + s * 0.68, center.y)],
                st,
            );
            painter.line_segment(
                [pos2(center.x, center.y - s * 0.68), pos2(center.x, center.y + s * 0.68)],
                st,
            );
        }
        IconKind::Trash => {
            painter.line_segment(
                [
                    pos2(center.x - s * 0.72, center.y - s * 0.45),
                    pos2(center.x + s * 0.72, center.y - s * 0.45),
                ],
                st,
            );
            painter.rect_stroke(
                Rect::from_min_max(
                    pos2(center.x - s * 0.52, center.y - s * 0.45),
                    pos2(center.x + s * 0.52, center.y + s * 0.75),
                ),
                CornerRadius::same(2),
                st,
                StrokeKind::Middle,
            );
            painter.line_segment(
                [
                    pos2(center.x - s * 0.25, center.y - s * 0.75),
                    pos2(center.x + s * 0.25, center.y - s * 0.75),
                ],
                st,
            );
        }
        IconKind::Edit => {
            let pts = vec![
                pos2(center.x - s * 0.65, center.y + s * 0.65),
                pos2(center.x - s * 0.48, center.y + s * 0.15),
                pos2(center.x + s * 0.42, center.y - s * 0.72),
                pos2(center.x + s * 0.75, center.y - s * 0.38),
                pos2(center.x - s * 0.15, center.y + s * 0.52),
                pos2(center.x - s * 0.65, center.y + s * 0.65),
            ];
            painter.add(Shape::line(pts, st));
        }
        IconKind::Copy => {
            painter.rect_stroke(
                Rect::from_center_size(
                    pos2(center.x + s * 0.18, center.y - s * 0.18),
                    vec2(s * 1.05, s * 1.15),
                ),
                CornerRadius::same(2),
                st,
                StrokeKind::Middle,
            );
            painter.add(Shape::line(
                vec![
                    pos2(center.x - s * 0.35, center.y - s * 0.25),
                    pos2(center.x - s * 0.68, center.y - s * 0.25),
                    pos2(center.x - s * 0.68, center.y + s * 0.78),
                    pos2(center.x + s * 0.22, center.y + s * 0.78),
                    pos2(center.x + s * 0.22, center.y + s * 0.48),
                ],
                st,
            ));
        }
        IconKind::Download => {
            painter.line_segment(
                [pos2(center.x, center.y - s * 0.72), pos2(center.x, center.y + s * 0.32)],
                st,
            );
            painter.add(Shape::line(
                vec![
                    pos2(center.x - s * 0.42, center.y - s * 0.08),
                    pos2(center.x, center.y + s * 0.34),
                    pos2(center.x + s * 0.42, center.y - s * 0.08),
                ],
                st,
            ));
            painter.line_segment(
                [
                    pos2(center.x - s * 0.7, center.y + s * 0.72),
                    pos2(center.x + s * 0.7, center.y + s * 0.72),
                ],
                st,
            );
        }
        IconKind::Sun => {
            painter.circle_stroke(center, s * 0.36, st);
            for i in 0..8 {
                let a = (i as f32) * PI / 4.0;
                painter.line_segment(
                    [
                        pos2(center.x + a.cos() * s * 0.6, center.y + a.sin() * s * 0.6),
                        pos2(center.x + a.cos() * s * 0.88, center.y + a.sin() * s * 0.88),
                    ],
                    st,
                );
            }
        }
        IconKind::Moon => {
            arc_stroke(painter, center, s * 0.68, PI * 0.2, PI * 1.55, st);
            arc_stroke(
                painter,
                pos2(center.x + s * 0.28, center.y - s * 0.24),
                s * 0.56,
                PI * 0.62,
                PI * 1.55,
                st,
            );
        }
        IconKind::Minimize => {
            painter.line_segment(
                [pos2(center.x - s * 0.65, center.y), pos2(center.x + s * 0.65, center.y)],
                Stroke::new(1.2_f32, color),
            );
        }
        IconKind::Maximize => {
            painter.rect_stroke(
                Rect::from_center_size(center, vec2(s * 1.15, s * 1.15)),
                CornerRadius::same(1),
                Stroke::new(1.2_f32, color),
                StrokeKind::Middle,
            );
        }
        IconKind::Restore => {
            let back = Rect::from_center_size(
                pos2(center.x + s * 0.14, center.y - s * 0.14),
                vec2(s * 0.9, s * 0.9),
            );
            let front = Rect::from_center_size(
                pos2(center.x - s * 0.14, center.y + s * 0.14),
                vec2(s * 0.9, s * 0.9),
            );
            painter.rect_stroke(
                back,
                CornerRadius::same(1),
                Stroke::new(1.1_f32, color),
                StrokeKind::Middle,
            );
            painter.rect_stroke(
                front,
                CornerRadius::same(1),
                Stroke::new(1.1_f32, color),
                StrokeKind::Middle,
            );
        }
        IconKind::Close => {
            let cst = Stroke::new(1.25_f32, color);
            painter.line_segment(
                [
                    pos2(center.x - s * 0.56, center.y - s * 0.56),
                    pos2(center.x + s * 0.56, center.y + s * 0.56),
                ],
                cst,
            );
            painter.line_segment(
                [
                    pos2(center.x + s * 0.56, center.y - s * 0.56),
                    pos2(center.x - s * 0.56, center.y + s * 0.56),
                ],
                cst,
            );
        }
        IconKind::Bolt => {
            let pts = vec![
                pos2(center.x + s * 0.15, center.y - s * 0.85),
                pos2(center.x - s * 0.55, center.y + s * 0.08),
                pos2(center.x + s * 0.05, center.y + s * 0.08),
                pos2(center.x - s * 0.15, center.y + s * 0.85),
                pos2(center.x + s * 0.55, center.y - s * 0.08),
                pos2(center.x - s * 0.05, center.y - s * 0.08),
                pos2(center.x + s * 0.15, center.y - s * 0.85),
            ];
            painter.add(Shape::line(pts, st));
        }
        IconKind::Clock => {
            painter.circle_stroke(center, s * 0.78, st);
            painter.line_segment([center, pos2(center.x, center.y - s * 0.45)], st);
            painter.line_segment([center, pos2(center.x + s * 0.36, center.y + s * 0.15)], st);
        }
        IconKind::Key => {
            painter.circle_stroke(pos2(center.x - s * 0.38, center.y), s * 0.34, st);
            painter.line_segment(
                [pos2(center.x - s * 0.04, center.y), pos2(center.x + s * 0.8, center.y)],
                st,
            );
            painter.line_segment(
                [
                    pos2(center.x + s * 0.52, center.y),
                    pos2(center.x + s * 0.52, center.y + s * 0.34),
                ],
                st,
            );
        }
        IconKind::Folder => {
            let pts = vec![
                pos2(center.x - s * 0.78, center.y - s * 0.55),
                pos2(center.x - s * 0.18, center.y - s * 0.55),
                pos2(center.x, center.y - s * 0.3),
                pos2(center.x + s * 0.78, center.y - s * 0.3),
                pos2(center.x + s * 0.78, center.y + s * 0.62),
                pos2(center.x - s * 0.78, center.y + s * 0.62),
                pos2(center.x - s * 0.78, center.y - s * 0.55),
            ];
            painter.add(Shape::line(pts, st));
        }
        IconKind::Eye => {
            arc_stroke(
                painter,
                pos2(center.x, center.y + s * 0.42),
                s * 0.9,
                -PI * 0.82,
                -PI * 0.18,
                st,
            );
            arc_stroke(
                painter,
                pos2(center.x, center.y - s * 0.42),
                s * 0.9,
                PI * 0.18,
                PI * 0.82,
                st,
            );
            painter.circle_filled(center, s * 0.22, color);
        }
        IconKind::EyeOff => {
            arc_stroke(
                painter,
                pos2(center.x, center.y + s * 0.42),
                s * 0.9,
                -PI * 0.82,
                -PI * 0.18,
                st,
            );
            arc_stroke(
                painter,
                pos2(center.x, center.y - s * 0.42),
                s * 0.9,
                PI * 0.18,
                PI * 0.82,
                st,
            );
            painter.line_segment(
                [
                    pos2(center.x - s * 0.68, center.y + s * 0.56),
                    pos2(center.x + s * 0.68, center.y - s * 0.56),
                ],
                st,
            );
        }
    }
}

fn arc_stroke(painter: &Painter, center: Pos2, radius: f32, start: f32, end: f32, stroke: Stroke) {
    const STEPS: usize = 18;
    let pts: Vec<Pos2> = (0..=STEPS)
        .map(|i| {
            let t = i as f32 / STEPS as f32;
            let a = start + (end - start) * t;
            pos2(center.x + a.cos() * radius, center.y + a.sin() * radius)
        })
        .collect();
    painter.add(Shape::line(pts, stroke));
}

pub fn toggle_switch(ui: &mut Ui, on: &mut bool, pal: Palette) -> Response {
    let desired_size = vec2(40.0, 22.0);
    let (rect, mut response) = ui.allocate_exact_size(desired_size, Sense::click());
    if response.clicked() {
        *on = !*on;
        response.mark_changed();
    }
    let how_on = ui.ctx().animate_bool_responsive(response.id, *on);
    let painter = ui.painter();

    let bg = lerp_color(
        if pal.dark {
            Color32::from_rgb(56, 65, 82)
        } else {
            Color32::from_rgb(203, 213, 225)
        },
        pal.primary,
        how_on,
    );
    let radius = rect.height() * 0.5;
    painter.rect_filled(rect, CornerRadius::same(radius as u8), bg);

    let thumb_r = radius - 3.0;
    let x = egui::lerp((rect.left() + radius)..=(rect.right() - radius), how_on);
    let center = pos2(x, rect.center().y);
    painter.circle_filled(
        pos2(center.x, center.y + 1.0),
        thumb_r,
        Color32::from_black_alpha(30),
    );
    painter.circle_filled(center, thumb_r, Color32::WHITE);
    if response.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    response
}

pub fn status_orb(ui: &mut Ui, size: f32, color: Color32, pulsing: bool, icon: IconKind) {
    let (rect, _) = ui.allocate_exact_size(vec2(size, size), Sense::hover());
    let painter = ui.painter();
    let center = rect.center();
    let t = ui.input(|i| i.time) as f32;

    if pulsing {
        let wave1 = (t * 1.4).sin() * 0.5 + 0.5;
        let wave2 = ((t * 1.4) + 1.8).sin() * 0.5 + 0.5;
        painter.circle_filled(
            center,
            size * (0.42 + wave1 * 0.12),
            Color32::from_rgba_unmultiplied(
                color.r(),
                color.g(),
                color.b(),
                ((1.0 - wave1) * 40.0) as u8,
            ),
        );
        painter.circle_filled(
            center,
            size * (0.37 + wave2 * 0.13),
            Color32::from_rgba_unmultiplied(
                color.r(),
                color.g(),
                color.b(),
                ((1.0 - wave2) * 28.0) as u8,
            ),
        );
    } else {
        painter.circle_filled(
            center,
            size * 0.46,
            Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), 18),
        );
    }

    painter.circle_filled(
        center,
        size * 0.36,
        Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), 32),
    );
    painter.circle_filled(center, size * 0.28, color);
    paint_icon(painter, center, size * 0.3, icon, Color32::WHITE);
}

pub fn radial_countdown(
    ui: &mut Ui,
    size: f32,
    progress: f32,
    label: &str,
    color: Color32,
    pal: Palette,
) {
    let (rect, _) = ui.allocate_exact_size(vec2(size, size), Sense::hover());
    let p = ui.painter();
    let c = rect.center();
    let r = size * 0.42;
    let track = if pal.dark {
        Color32::from_rgb(44, 52, 68)
    } else {
        Color32::from_rgb(226, 232, 240)
    };
    p.circle_stroke(c, r, Stroke::new(3.2_f32, track));
    let clamped = progress.clamp(0.0, 1.0);
    if clamped > 0.01 {
        let start = -PI * 0.5;
        let end = start + clamped * PI * 2.0;
        let steps = ((clamped * 32.0).ceil() as usize).max(4);
        let pts: Vec<Pos2> = (0..=steps)
            .map(|i| {
                let a = start + (end - start) * (i as f32 / steps as f32);
                pos2(c.x + a.cos() * r, c.y + a.sin() * r)
            })
            .collect();
        p.add(Shape::line(pts, Stroke::new(3.2_f32, color)));
    }
    p.text(
        c,
        egui::Align2::CENTER_CENTER,
        label,
        FontId::new(11.0, bold_family()),
        pal.text,
    );
}

#[allow(clippy::too_many_arguments)]
pub fn pill_button(
    ui: &mut Ui,
    text: &str,
    icon: Option<IconKind>,
    fill: Color32,
    hover_fill: Color32,
    fg: Color32,
    border: Option<Color32>,
    min_size: Vec2,
) -> Response {
    let enabled = ui.is_enabled();
    let is_dark = ui.visuals().dark_mode;
    let text_col = if enabled {
        fg
    } else if is_dark {
        Color32::from_rgb(142, 156, 178)
    } else {
        Color32::from_rgb(100, 116, 139)
    };
    let font_id = FontId::new(12.8, bold_family());
    let galley = ui
        .painter()
        .layout_no_wrap(text.to_string(), font_id, text_col);
    let icon_space = if icon.is_some() { 18.0 } else { 0.0 };
    let w = (galley.size().x + icon_space + 26.0).max(min_size.x);
    let h = (galley.size().y + 12.0).max(min_size.y);
    let (rect, resp) = ui.allocate_exact_size(vec2(w, h), Sense::click());
    let p = ui.painter();

    let (bg, eff_border) = if !enabled {
        let dbg = if is_dark {
            Color32::from_rgb(30, 35, 46)
        } else {
            Color32::from_rgb(236, 240, 246)
        };
        let dbd = if is_dark {
            Color32::from_rgb(56, 66, 82)
        } else {
            Color32::from_rgb(203, 213, 225)
        };
        (dbg, Some(border.unwrap_or(dbd)))
    } else if resp.is_pointer_button_down_on() {
        (hover_fill.linear_multiply(0.9), border)
    } else if resp.hovered() {
        (hover_fill, border)
    } else {
        (fill, border)
    };
    let radius = CornerRadius::same((h * 0.5).min(10.0) as u8);
    p.rect_filled(rect, radius, bg);
    if let Some(bc) = eff_border {
        p.rect_stroke(rect, radius, Stroke::new(1.0_f32, bc), StrokeKind::Inside);
    }

    let content_w = galley.size().x + icon_space;
    let start_x = rect.center().x - content_w * 0.5;
    if let Some(k) = icon {
        paint_icon(p, pos2(start_x + 6.5, rect.center().y), 13.5, k, text_col);
    }
    p.galley(
        pos2(start_x + icon_space, rect.center().y - galley.size().y * 0.5),
        galley,
        text_col,
    );
    if resp.hovered() && enabled {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    resp
}

pub fn icon_button(
    ui: &mut Ui,
    kind: IconKind,
    size: f32,
    color: Color32,
    hover_bg: Color32,
    tooltip: &str,
) -> Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(size, size), Sense::click());
    if resp.hovered() {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(7), hover_bg);
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    paint_icon(ui.painter(), rect.center(), size * 0.5, kind, color);
    resp.on_hover_text(tooltip)
}

/// Full-height rectangular Win11 titlebar button (no rounding gap at edges).
pub fn window_ctrl_button(
    ui: &mut Ui,
    kind: IconKind,
    width: f32,
    height: f32,
    fg: Color32,
    hover_fg: Color32,
    hover_bg: Color32,
    tooltip: &str,
) -> Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(width, height), Sense::click());
    let hovered = resp.hovered();
    if hovered {
        ui.painter().rect_filled(rect, CornerRadius::ZERO, hover_bg);
    }
    paint_icon(
        ui.painter(),
        rect.center(),
        12.0,
        kind,
        if hovered { hover_fg } else { fg },
    );
    resp.on_hover_text(tooltip)
}

pub fn segmented_control<T: Copy + PartialEq>(
    ui: &mut Ui,
    current: &mut T,
    options: &[(T, &str)],
    pal: Palette,
) -> bool {
    let mut changed = false;
    let gap = 2.0_f32;
    let pad = 3.0_f32;
    let btn_h = 24.0_f32;

    let mut items = Vec::with_capacity(options.len());
    let mut sum_w = 0.0_f32;
    for &(val, label) in options {
        let active = *current == val;
        let font = FontId::new(
            12.0,
            if active {
                bold_family()
            } else {
                egui::FontFamily::Proportional
            },
        );
        let col = if active { pal.text } else { pal.muted };
        let galley = ui.painter().layout_no_wrap(label.to_string(), font, col);
        let w = galley.size().x + 18.0;
        sum_w += w;
        items.push((val, active, col, galley, w));
    }

    let total_w = sum_w + gap * (items.len().saturating_sub(1)) as f32 + pad * 2.0;
    let total_h = btn_h + pad * 2.0;
    // Allocating the exact outer pill size makes it flush-right inside right_to_left layouts.
    let (outer_rect, _) = ui.allocate_exact_size(vec2(total_w, total_h), Sense::hover());
    ui.painter()
        .rect_filled(outer_rect, CornerRadius::same(9), pal.card_alt);

    let inner = outer_rect.shrink(pad);
    let mut x = inner.left();
    for (idx, (val, active, col, galley, w)) in items.into_iter().enumerate() {
        let btn_rect = Rect::from_min_size(pos2(x, inner.top()), vec2(w, btn_h));
        let resp = ui.interact(btn_rect, ui.id().with(("seg", idx)), Sense::click());
        if active {
            ui.painter()
                .rect_filled(btn_rect, CornerRadius::same(6), pal.card);
            ui.painter().rect_stroke(
                btn_rect,
                CornerRadius::same(6),
                Stroke::new(1.0_f32, pal.border),
                StrokeKind::Inside,
            );
        } else if resp.hovered() {
            ui.painter().rect_filled(
                btn_rect,
                CornerRadius::same(6),
                Color32::from_rgba_unmultiplied(pal.text.r(), pal.text.g(), pal.text.b(), 12),
            );
        }
        ui.painter().galley(
            pos2(
                btn_rect.center().x - galley.size().x * 0.5,
                btn_rect.center().y - galley.size().y * 0.5,
            ),
            galley,
            col,
        );
        if resp.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        if resp.clicked() && !active {
            *current = val;
            changed = true;
        }
        x += w + gap;
    }
    changed
}

/// Clean KPI card with guaranteed width containment (never overflows neighbors).
pub fn kpi_card(
    ui: &mut Ui,
    icon: IconKind,
    label: &str,
    value: &str,
    accent: Color32,
    pal: Palette,
) {
    card(pal)
        .inner_margin(Margin::symmetric(14, 13))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            let old_sx = ui.spacing().item_spacing.x;
            let icon_box = 32.0_f32;
            let gap = 11.0_f32;
            let inner_w = ui.available_width();
            let text_w = (inner_w - icon_box - gap).max(40.0);

            let resp = ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                ui.add_space(icon_box + gap);
                ui.allocate_ui_with_layout(
                    vec2(text_w, 0.0),
                    Layout::top_down(Align::LEFT),
                    |ui| {
                        ui.set_max_width(text_w);
                        ui.spacing_mut().item_spacing.x = old_sx;
                        ui.spacing_mut().item_spacing.y = 2.0;
                        ui.add(
                            Label::new(RichText::new(label).size(11.5).color(pal.muted)).truncate(),
                        );
                        ui.add(
                            Label::new(
                                RichText::new(value)
                                    .font(FontId::new(15.5, bold_family()))
                                    .color(pal.text),
                            )
                            .truncate(),
                        );
                    },
                );
            });

            // Draw icon box vertically centered to the final rendered row height
            let ir = Rect::from_center_size(
                pos2(resp.response.rect.left() + icon_box * 0.5, resp.response.rect.center().y),
                vec2(icon_box, icon_box),
            );
            ui.painter()
                .rect_filled(ir, CornerRadius::same(9), icon_tile_bg(accent, pal));
            paint_icon(ui.painter(), ir.center(), 15.5, icon, accent);
        });
}

#[allow(clippy::too_many_arguments)]
pub fn preference_row(
    ui: &mut Ui,
    icon: IconKind,
    icon_color: Color32,
    title: &str,
    subtitle: &str,
    pal: Palette,
    right_width: f32,
    right_ui: impl FnOnce(&mut Ui),
) {
    split_row(
        ui,
        16.0,
        right_width,
        |ui| {
            let total = ui.available_width();
            let icon_box = 32.0_f32;
            let gap = 12.0_f32;
            let text_w = (total - icon_box - gap).max(60.0);
            let old_sx = ui.spacing().item_spacing.x;

            let resp = ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                ui.add_space(icon_box + gap);
                ui.allocate_ui_with_layout(
                    vec2(text_w, 0.0),
                    Layout::top_down(Align::LEFT),
                    |ui| {
                        ui.set_max_width(text_w);
                        ui.spacing_mut().item_spacing.x = old_sx;
                        ui.spacing_mut().item_spacing.y = 2.0;
                        ui.add(
                            Label::new(
                                RichText::new(title)
                                    .font(FontId::new(13.2, bold_family()))
                                    .color(pal.text),
                            )
                            .wrap(),
                        );
                        if !subtitle.is_empty() {
                            ui.add(
                                Label::new(RichText::new(subtitle).size(11.8).color(pal.muted))
                                    .wrap(),
                            );
                        }
                    },
                );
            });

            let ir = Rect::from_center_size(
                pos2(resp.response.rect.left() + icon_box * 0.5, resp.response.rect.center().y),
                vec2(icon_box, icon_box),
            );
            ui.painter()
                .rect_filled(ir, CornerRadius::same(9), icon_tile_bg(icon_color, pal));
            paint_icon(ui.painter(), ir.center(), 15.0, icon, icon_color);
        },
        right_ui,
    );
}

pub fn signal_bars(ui: &mut Ui, quality: Option<u32>, pal: Palette) {
    let q = quality.unwrap_or(0);
    let active_bars = if q >= 80 {
        4
    } else if q >= 55 {
        3
    } else if q >= 30 {
        2
    } else if q > 0 {
        1
    } else {
        0
    };
    let (rect, _) = ui.allocate_exact_size(vec2(20.0, 14.0), Sense::hover());
    let p = ui.painter();
    let inactive_col = if pal.dark {
        Color32::from_rgb(56, 65, 82)
    } else {
        Color32::from_rgb(203, 213, 225)
    };
    let active_col = if active_bars >= 3 {
        pal.online
    } else if active_bars == 2 {
        pal.warn
    } else {
        pal.error
    };
    for i in 0..4 {
        let h = 4.0 + i as f32 * 3.0;
        let x = rect.left() + i as f32 * 5.0;
        let bar = Rect::from_min_max(pos2(x, rect.bottom() - h), pos2(x + 3.2, rect.bottom()));
        p.rect_filled(
            bar,
            CornerRadius::same(1),
            if i < active_bars {
                active_col
            } else {
                inactive_col
            },
        );
    }
}

pub fn heartbeat_sparkline(ui: &mut Ui, history: &[HeartbeatRecord], height: f32, pal: Palette) {
    let width = ui.available_width().max(120.0);
    let (rect, resp) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
    let p = ui.painter();

    p.rect_filled(rect, CornerRadius::same(10), pal.card_alt);

    let recent: Vec<&HeartbeatRecord> = history.iter().rev().take(24).rev().collect();
    if recent.is_empty() {
        p.text(
            rect.center(),
            egui::Align2::CENTER_CENTER,
            "暂无心跳数据，连接后实时绘制延迟曲线",
            FontId::new(12.0, egui::FontFamily::Proportional),
            pal.muted,
        );
        return;
    }

    let plot = rect.shrink2(vec2(14.0, 18.0));
    let max_ms = recent
        .iter()
        .map(|r| r.latency_ms)
        .max()
        .unwrap_or(50)
        .max(20) as f32;

    for frac in [0.0_f32, 0.5, 1.0] {
        let y = plot.bottom() - frac * plot.height();
        p.line_segment(
            [pos2(plot.left(), y), pos2(plot.right(), y)],
            Stroke::new(
                1.0_f32,
                Color32::from_rgba_unmultiplied(pal.muted.r(), pal.muted.g(), pal.muted.b(), 30),
            ),
        );
    }

    let step = if recent.len() > 1 {
        plot.width() / (recent.len() - 1) as f32
    } else {
        0.0
    };

    let pts: Vec<Pos2> = recent
        .iter()
        .enumerate()
        .map(|(i, r)| {
            let x = if recent.len() == 1 {
                plot.center().x
            } else {
                plot.left() + i as f32 * step
            };
            let norm = (r.latency_ms as f32 / max_ms).clamp(0.05, 1.0);
            let y = plot.bottom() - norm * plot.height();
            pos2(x, y)
        })
        .collect();

    if pts.len() >= 2 {
        for i in 0..pts.len() - 1 {
            let a = pts[i];
            let b = pts[i + 1];
            let poly = vec![pos2(a.x, plot.bottom()), a, b, pos2(b.x, plot.bottom())];
            p.add(Shape::convex_polygon(
                poly,
                Color32::from_rgba_unmultiplied(pal.online.r(), pal.online.g(), pal.online.b(), 28),
                Stroke::NONE,
            ));
        }
        p.add(Shape::line(pts.clone(), Stroke::new(2.0_f32, pal.online)));
    }

    let hover_idx = resp.hover_pos().and_then(|hp| {
        pts.iter()
            .enumerate()
            .min_by(|(_, a), (_, b)| {
                (a.x - hp.x)
                    .abs()
                    .partial_cmp(&(b.x - hp.x).abs())
                    .unwrap_or(std::cmp::Ordering::Equal)
            })
            .map(|(idx, _)| idx)
    });

    for (i, (&pt, rec)) in pts.iter().zip(recent.iter()).enumerate() {
        let col = if rec.success { pal.online } else { pal.error };
        let r = if hover_idx == Some(i) { 4.2 } else { 2.5 };
        p.circle_filled(pt, r, col);
        if hover_idx == Some(i) {
            p.circle_stroke(pt, r + 2.5, Stroke::new(1.2_f32, col));
        }
    }

    p.text(
        pos2(plot.left(), rect.top() + 4.0),
        egui::Align2::LEFT_TOP,
        format!("峰值 {} ms", max_ms as u64),
        FontId::new(10.0, egui::FontFamily::Proportional),
        pal.muted,
    );

    if let Some(i) = hover_idx {
        let rec = recent[i];
        resp.on_hover_text(format!(
            "#{} {} · {}ms ({})",
            rec.seq,
            if rec.success { "成功" } else { "失败" },
            rec.latency_ms,
            rec.trigger
        ));
    }
}

fn lerp_color(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    Color32::from_rgba_unmultiplied(
        (a.r() as f32 + (b.r() as f32 - a.r() as f32) * t).round() as u8,
        (a.g() as f32 + (b.g() as f32 - a.g() as f32) * t).round() as u8,
        (a.b() as f32 + (b.b() as f32 - a.b() as f32) * t).round() as u8,
        (a.a() as f32 + (b.a() as f32 - a.a() as f32) * t).round() as u8,
    )
}
