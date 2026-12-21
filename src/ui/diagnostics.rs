use egui::{vec2, Align, Color32, CornerRadius, Label, Layout, RichText, Stroke, Ui};

use crate::core::engine::status::DialerSnapshot;
use crate::core::network::net_info::AdapterChoice;
use crate::ui::home::format_ts;
use crate::ui::theme::{
    card, icon_tile_bg, inset_box, page_header, responsive_grid, semibold, split_row,
    status_badge, Palette,
};
use crate::ui::widgets::{kpi_card, paint_icon, pill_button, IconKind};

pub enum DiagnosticsAction {
    ProbeNow,
    ForceTerm,
    CopyReport,
    RefreshAdapters,
    SelectAdapter(String),
}

pub fn render_diagnostics(
    ui: &mut Ui,
    snap: &DialerSnapshot,
    preferred_adapter: &str,
    adapters: &[AdapterChoice],
    pal: Palette,
) -> Option<DiagnosticsAction> {
    let mut action = None;

    let subtitle = if snap.diagnostic_probe.timestamp_ms > 0 {
        format!(
            "上次体检 {}  ·  {}",
            format_ts(snap.diagnostic_probe.timestamp_ms),
            snap.diagnostic_probe.captive_status_label
        )
    } else {
        "检测绑定网卡的 DNS、网关 TCP RTT 与公网 204 连通性".to_string()
    };

    page_header(ui, "网络诊断", &subtitle, pal, 316.0, |ui| {
        // Right-to-left order: primary CTA rendered flush-right.
        ui.add_enabled_ui(!snap.diagnostic_probe.running, |ui| {
            let lbl = if snap.diagnostic_probe.running {
                "体检中..."
            } else {
                "一键体检"
            };
            if pill_button(
                ui,
                lbl,
                Some(IconKind::Pulse),
                pal.primary,
                pal.primary_hover,
                Color32::WHITE,
                None,
                vec2(100.0, 34.0),
            )
            .clicked()
            {
                action = Some(DiagnosticsAction::ProbeNow);
            }
        });
        if pill_button(
            ui,
            "复制报告",
            Some(IconKind::Copy),
            pal.card,
            pal.card_hover,
            pal.text,
            Some(pal.border),
            vec2(96.0, 34.0),
        )
        .clicked()
        {
            action = Some(DiagnosticsAction::CopyReport);
        }
        ui.add_enabled_ui(snap.running, |ui| {
            if pill_button(
                ui,
                "强制 TERM",
                None,
                pal.error_soft,
                Color32::from_rgba_unmultiplied(pal.error.r(), pal.error.g(), pal.error.b(), 46),
                pal.error,
                None,
                vec2(88.0, 34.0),
            )
            .clicked()
            {
                action = Some(DiagnosticsAction::ForceTerm);
            }
        });
    });

    // Responsive 4-metric probe grid
    let p = &snap.diagnostic_probe;
    let status_val = if p.captive_status_label.is_empty() {
        "待检测"
    } else {
        &p.captive_status_label
    };
    let status_col = if p.captive_status_label.contains("正常") {
        pal.online
    } else if p.captive_status_label.contains("待") {
        pal.warn
    } else if p.captive_status_label.contains("超时") {
        pal.error
    } else {
        pal.muted
    };
    let rtt_str = match (p.public_rtt_avg_ms, p.public_rtt_jitter_ms) {
        (Some(avg), Some(j)) => format!("{avg} ms (±{j})"),
        (Some(avg), None) => format!("{avg} ms"),
        _ => "-".into(),
    };
    let metrics = [
        (IconKind::Shield, "认证状态", status_val.to_string(), status_col),
        (IconKind::Bolt, "DNS 解析", fmt_ms(p.dns_latency_ms), pal.primary),
        (IconKind::Ethernet, "网关 RTT", fmt_ms(p.gateway_latency_ms), pal.online),
        (IconKind::Pulse, "公网 204", rtt_str, pal.warn),
    ];
    responsive_grid(ui, &metrics, 152.0, 4, 12.0, |ui, (icon, lbl, val, col)| {
        kpi_card(ui, *icon, lbl, val, *col, pal);
    });

    ui.add_space(14.0);

    // Active Adapters List
    card(pal).show(ui, |ui| {
        ui.set_width(ui.available_width());
        let hdr_right_w = if preferred_adapter.is_empty() {
            86.0
        } else {
            174.0
        };
        split_row(
            ui,
            12.0,
            hdr_right_w,
            |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.label(semibold("活动网络适配器", 15.0, pal.text));
                    if preferred_adapter.is_empty() {
                        status_badge(ui, "自动选择", pal.primary);
                    } else {
                        status_badge(ui, &format!("已绑定：{preferred_adapter}"), pal.online);
                    }
                });
            },
            |ui| {
                // Right-to-left: keep 刷新 flush-right
                if pill_button(
                    ui,
                    "刷新",
                    Some(IconKind::Refresh),
                    pal.card_alt,
                    pal.card_hover,
                    pal.text,
                    Some(pal.border),
                    vec2(76.0, 30.0),
                )
                .clicked()
                {
                    action = Some(DiagnosticsAction::RefreshAdapters);
                }
                if !preferred_adapter.is_empty()
                    && pill_button(
                        ui,
                        "恢复自动",
                        None,
                        pal.primary_soft,
                        Color32::from_rgba_unmultiplied(
                            pal.primary.r(),
                            pal.primary.g(),
                            pal.primary.b(),
                            46,
                        ),
                        pal.primary,
                        None,
                        vec2(82.0, 30.0),
                    )
                    .clicked()
                {
                    action = Some(DiagnosticsAction::SelectAdapter(String::new()));
                }
            },
        );
        ui.add_space(12.0);

        if adapters.is_empty() {
            inset_box(pal).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(
                    RichText::new("未检测到活动的 Wi-Fi 或有线适配器")
                        .color(pal.muted)
                        .size(12.5),
                );
            });
            return;
        }

        for a in adapters {
            let is_bound = !preferred_adapter.is_empty()
                && preferred_adapter.eq_ignore_ascii_case(&a.name);
            let frame = inset_box(pal).stroke(Stroke::new(
                if is_bound { 1.3_f32 } else { 0.0_f32 },
                if is_bound { pal.primary } else { Color32::TRANSPARENT },
            ));
            frame.show(ui, |ui| {
                ui.set_width(ui.available_width());
                split_row(
                    ui,
                    12.0,
                    96.0,
                    |ui| {
                        let total = ui.available_width();
                        let icon_box = 36.0_f32;
                        let gap = 12.0_f32;
                        let text_w = (total - icon_box - gap).max(80.0);
                        let old_sx = ui.spacing().item_spacing.x;
                        let col = if a.is_wifi { pal.primary } else { pal.online };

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
                                    ui.horizontal_wrapped(|ui| {
                                        ui.label(semibold(&a.name, 13.5, pal.text));
                                        status_badge(
                                            ui,
                                            if a.is_wifi { "Wi-Fi" } else { "有线" },
                                            col,
                                        );
                                        if is_bound {
                                            status_badge(ui, "已锁定", pal.primary);
                                        }
                                    });
                                    let line1 = format!(
                                        "IPv4 {}  ·  {} Mbps",
                                        a.ipv4, a.link_speed_mbps
                                    );
                                    let line2 = format!(
                                        "MAC {}  ·  网关 {}",
                                        a.mac.as_deref().unwrap_or("-"),
                                        if a.gateway_ip.is_empty() {
                                            "-"
                                        } else {
                                            &a.gateway_ip
                                        }
                                    );
                                    ui.add(
                                        Label::new(
                                            RichText::new(line1)
                                                .size(11.5)
                                                .color(pal.muted)
                                                .monospace(),
                                        )
                                        .wrap(),
                                    );
                                    ui.add(
                                        Label::new(
                                            RichText::new(line2)
                                                .size(11.5)
                                                .color(pal.muted)
                                                .monospace(),
                                        )
                                        .wrap(),
                                    );
                                },
                            );
                        });
                        let ir = egui::Rect::from_center_size(
                            egui::pos2(
                                resp.response.rect.left() + icon_box * 0.5,
                                resp.response.rect.center().y,
                            ),
                            vec2(icon_box, icon_box),
                        );
                        ui.painter()
                            .rect_filled(ir, CornerRadius::same(10), icon_tile_bg(col, pal));
                        paint_icon(
                            ui.painter(),
                            ir.center(),
                            17.0,
                            if a.is_wifi {
                                IconKind::Wifi
                            } else {
                                IconKind::Ethernet
                            },
                            col,
                        );
                    },
                    |ui| {
                        if !is_bound
                            && pill_button(
                                ui,
                                "绑定网卡",
                                None,
                                pal.card,
                                pal.card_hover,
                                pal.text,
                                Some(pal.border),
                                vec2(84.0, 28.0),
                            )
                            .clicked()
                        {
                            action = Some(DiagnosticsAction::SelectAdapter(a.name.clone()));
                        }
                    },
                );
            });
            ui.add_space(8.0);
        }
    });

    action
}

fn fmt_ms(v: Option<u64>) -> String {
    v.map(|ms| format!("{ms} ms")).unwrap_or_else(|| "-".into())
}
