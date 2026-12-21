use egui::{
    vec2, Align, Color32, CornerRadius, FontId, Frame, Label, Layout, Margin, RichText, ScrollArea,
    TextEdit, Ui,
};

use crate::core::engine::log_store::{LogLevel, LogStore};
use crate::ui::theme::{bold_family, card, page_header, split_row, Palette};
use crate::ui::widgets::{icon_button, pill_button, segmented_control, IconKind};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LogFilterLevel {
    All,
    Info,
    Warn,
    Error,
}

impl LogFilterLevel {
    pub fn matches(self, level: LogLevel) -> bool {
        match self {
            LogFilterLevel::All => true,
            LogFilterLevel::Info => level >= LogLevel::Info,
            LogFilterLevel::Warn => level >= LogLevel::Warn,
            LogFilterLevel::Error => level >= LogLevel::Error,
        }
    }
}

pub enum LogsAction {
    Copy,
    Export,
}

/// Full-height single-scroll Logs console (must NOT be wrapped in an outer ScrollArea).
pub fn render_logs(
    ui: &mut Ui,
    log_store: &LogStore,
    log_filter: &mut LogFilterLevel,
    log_search: &mut String,
    auto_scroll: &mut bool,
    focus_search: bool,
    pal: Palette,
) -> Option<LogsAction> {
    let mut action = None;

    let all_entries = log_store.entries();
    let needle = log_search.trim().to_ascii_lowercase();
    let filtered: Vec<_> = all_entries
        .into_iter()
        .filter(|e| log_filter.matches(e.level))
        .filter(|e| needle.is_empty() || e.message.to_ascii_lowercase().contains(&needle))
        .collect();

    page_header(
        ui,
        "运行日志",
        &format!("实时诊断输出（已自动脱敏） · 当前显示 {} 条", filtered.len()),
        pal,
        118.0,
        |ui| {
            // Right-to-left: visual order left-to-right is [复制] [导出] [清空]
            if icon_button(
                ui,
                IconKind::Trash,
                32.0,
                pal.error,
                pal.error_soft,
                "清空日志",
            )
            .clicked()
            {
                log_store.clear();
            }
            if icon_button(
                ui,
                IconKind::Download,
                32.0,
                pal.text_secondary,
                pal.card_hover,
                "导出 TXT",
            )
            .clicked()
            {
                action = Some(LogsAction::Export);
            }
            if icon_button(
                ui,
                IconKind::Copy,
                32.0,
                pal.text_secondary,
                pal.card_hover,
                "复制全部",
            )
            .clicked()
            {
                action = Some(LogsAction::Copy);
            }
        },
    );

    let remaining_h = ui.available_height().max(240.0);
    card(pal)
        .inner_margin(Margin::same(14))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            let draw_search_controls = |ui: &mut Ui| {
                let (as_bg, as_hover, as_fg, as_border) = if *auto_scroll {
                    (
                        pal.primary_soft,
                        Color32::from_rgba_unmultiplied(
                            pal.primary.r(),
                            pal.primary.g(),
                            pal.primary.b(),
                            46,
                        ),
                        pal.primary,
                        None,
                    )
                } else {
                    (pal.card_alt, pal.card_hover, pal.muted, Some(pal.border))
                };
                if pill_button(
                    ui,
                    "自动滚动",
                    None,
                    as_bg,
                    as_hover,
                    as_fg,
                    as_border,
                    vec2(72.0, 28.0),
                )
                .clicked()
                {
                    *auto_scroll = !*auto_scroll;
                }
                if !log_search.is_empty()
                    && icon_button(
                        ui,
                        IconKind::Close,
                        26.0,
                        pal.muted,
                        pal.card_hover,
                        "清除搜索",
                    )
                    .clicked()
                {
                    log_search.clear();
                }
                let edit_w = ui.available_width().clamp(110.0, 220.0);
                let resp = ui.add(
                    TextEdit::singleline(log_search)
                        .hint_text("搜索关键词... (Ctrl+F)")
                        .margin(Margin::symmetric(8, 5))
                        .desired_width(edit_w),
                );
                if focus_search {
                    resp.request_focus();
                }
            };

            if ui.available_width() >= 540.0 {
                split_row(
                    ui,
                    10.0,
                    290.0,
                    |ui| {
                        segmented_control(
                            ui,
                            log_filter,
                            &[
                                (LogFilterLevel::All, "全部"),
                                (LogFilterLevel::Info, "INFO+"),
                                (LogFilterLevel::Warn, "WARN+"),
                                (LogFilterLevel::Error, "ERROR"),
                            ],
                            pal,
                        );
                    },
                    draw_search_controls,
                );
            } else {
                segmented_control(
                    ui,
                    log_filter,
                    &[
                        (LogFilterLevel::All, "全部"),
                        (LogFilterLevel::Info, "INFO+"),
                        (LogFilterLevel::Warn, "WARN+"),
                        (LogFilterLevel::Error, "ERROR"),
                    ],
                    pal,
                );
                ui.add_space(8.0);
                ui.with_layout(Layout::right_to_left(Align::Center), draw_search_controls);
            }

            ui.add_space(10.0);

            let console_h = (remaining_h - 104.0).max(160.0);
            let console_bg = if pal.dark {
                Color32::from_rgb(13, 16, 21)
            } else {
                Color32::from_rgb(248, 250, 253)
            };
            Frame::NONE
                .fill(console_bg)
                .corner_radius(CornerRadius::same(10))
                .inner_margin(Margin::same(10))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.set_height(console_h);
                    ScrollArea::vertical()
                        .id_salt("logs_console_scroll_v3")
                        .auto_shrink([false, false])
                        .stick_to_bottom(*auto_scroll)
                        .show(ui, |ui| {
                            if filtered.is_empty() {
                                ui.vertical_centered(|ui| {
                                    ui.add_space(56.0);
                                    ui.label(
                                        RichText::new("暂无匹配日志").color(pal.muted).size(13.0),
                                    );
                                });
                                return;
                            }
                            for (idx, entry) in filtered.iter().enumerate() {
                                let (tag, col) = match entry.level {
                                    LogLevel::Debug => ("DBG", pal.muted),
                                    LogLevel::Info => ("INF", pal.primary),
                                    LogLevel::Warn => ("WRN", pal.warn),
                                    LogLevel::Error => ("ERR", pal.error),
                                };
                                let row_bg = if idx % 2 == 1 {
                                    Color32::from_rgba_unmultiplied(
                                        pal.text.r(),
                                        pal.text.g(),
                                        pal.text.b(),
                                        6,
                                    )
                                } else {
                                    Color32::TRANSPARENT
                                };
                                Frame::NONE
                                    .fill(row_bg)
                                    .corner_radius(CornerRadius::same(5))
                                    .inner_margin(Margin::symmetric(6, 3))
                                    .show(ui, |ui| {
                                        ui.set_width(ui.available_width());
                                        let old_sx = ui.spacing().item_spacing.x;
                                        let msg_w = (ui.available_width() - 104.0).max(80.0);
                                        ui.horizontal_top(|ui| {
                                            ui.spacing_mut().item_spacing.x = 6.0;
                                            ui.label(
                                                RichText::new(&entry.time)
                                                    .size(11.3)
                                                    .color(pal.muted)
                                                    .monospace(),
                                            );
                                            let pill_bg = Color32::from_rgba_unmultiplied(
                                                col.r(),
                                                col.g(),
                                                col.b(),
                                                26,
                                            );
                                            Frame::NONE
                                                .fill(pill_bg)
                                                .corner_radius(CornerRadius::same(4))
                                                .inner_margin(Margin::symmetric(5, 1))
                                                .show(ui, |ui| {
                                                    ui.label(
                                                        RichText::new(tag)
                                                            .font(FontId::new(9.8, bold_family()))
                                                            .color(col),
                                                    );
                                                });
                                            ui.allocate_ui_with_layout(
                                                egui::vec2(msg_w, 0.0),
                                                Layout::top_down(Align::LEFT),
                                                |ui| {
                                                    ui.set_max_width(msg_w);
                                                    ui.spacing_mut().item_spacing.x = old_sx;
                                                    ui.add(
                                                        Label::new(
                                                            RichText::new(&entry.message)
                                                                .size(11.6)
                                                                .color(
                                                                    if entry.level
                                                                        == LogLevel::Error
                                                                    {
                                                                        pal.error
                                                                    } else {
                                                                        pal.text
                                                                    },
                                                                )
                                                                .monospace(),
                                                        )
                                                        .wrap()
                                                        .selectable(true),
                                                    );
                                                },
                                            );
                                        });
                                    });
                            }
                        });
                });
        });

    action
}
