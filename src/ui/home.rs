use chrono::{Local, TimeZone, Utc};
use egui::{vec2, Align, Color32, Label, Layout, RichText, Ui};

use crate::core::engine::status::{DialerPhase, DialerSnapshot};
use crate::data::settings::AccountProfile;
use crate::ui::theme::{
    card, kv_row_copyable, page_header, responsive_grid, responsive_pair, semibold, split_row,
    status_badge, Palette,
};
use crate::ui::widgets::{
    heartbeat_sparkline, kpi_card, pill_button, radial_countdown, signal_bars, status_orb,
    IconKind,
};

pub enum HomeAction {
    Start,
    Stop,
    Reauth,
    ChangeIp,
    SendKeep,
    OpenHistory,
    GoToAccounts,
    SwitchAccount(String),
    CopyField(String, String),
}

pub fn render_home(
    ui: &mut Ui,
    snap: &DialerSnapshot,
    accounts: &[AccountProfile],
    active_account_id: &str,
    pal: Palette,
    has_account: bool,
) -> Option<HomeAction> {
    let mut action = None;

    page_header(ui, "概览", "实时连接状态、心跳保活与网络会话", pal, 110.0, |ui| {
        let phase_color = phase_accent(snap.phase, pal);
        status_badge(
            ui,
            if snap.running { "引擎运行中" } else { "已待机" },
            phase_color,
        );
    });

    let phase_color = phase_accent(snap.phase, pal);
    let is_pulsing = matches!(
        snap.phase,
        DialerPhase::Online
            | DialerPhase::Probing
            | DialerPhase::Authenticating
            | DialerPhase::WaitingSms
    );

    // 1. Hero Connection Card
    card(pal).show(ui, |ui| {
        ui.set_width(ui.available_width());

        let show_ring = snap.phase == DialerPhase::Online && snap.keep_interval_sec > 0;
        let right_w = if show_ring { 190.0 } else { 132.0 };
        let mut switch_account_id: Option<String> = None;

        split_row(
            ui,
            16.0,
            right_w,
            |ui| {
                let total = ui.available_width();
                let orb_size = 58.0_f32;
                let orb_gap = 14.0_f32;
                let text_w = (total - orb_size - orb_gap).max(80.0);
                let old_sx = ui.spacing().item_spacing.x;
                let orb_icon = if snap.adapter_connected && !snap.is_wifi {
                    IconKind::Ethernet
                } else {
                    IconKind::Wifi
                };
                let resp = ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 0.0;
                    ui.add_space(orb_size + orb_gap);
                    ui.allocate_ui_with_layout(
                        vec2(text_w, 0.0),
                        Layout::top_down(Align::LEFT),
                        |ui| {
                            ui.set_max_width(text_w);
                            ui.spacing_mut().item_spacing.x = old_sx;
                            status_badge(ui, snap.phase.display_title(), phase_color);
                            ui.add_space(4.0);
                            ui.add(
                                Label::new(semibold(&snap.detail_message, 15.0, pal.text)).wrap(),
                            );
                            ui.add_space(2.0);
                            let meta = if !snap.active_account_label.is_empty() {
                                if snap.secondary_connected {
                                    format!(
                                        "账号：{}  ·  多网卡源 IP 绑定已启用",
                                        snap.active_account_label
                                    )
                                } else {
                                    format!("账号：{}", snap.active_account_label)
                                }
                            } else if !has_account {
                                "尚未配置账号，点击右侧按钮前往添加".to_string()
                            } else {
                                "已就绪，点击右侧按钮即可开始认证".to_string()
                            };
                            ui.horizontal_wrapped(|ui| {
                                ui.spacing_mut().item_spacing.x = 8.0;
                                ui.add(
                                    Label::new(RichText::new(meta).size(12.0).color(pal.muted))
                                        .wrap(),
                                );
                                if accounts.len() >= 2 {
                                    let current_name = accounts
                                        .iter()
                                        .find(|a| a.id == active_account_id)
                                        .map(|a| {
                                            if a.label.trim().is_empty() {
                                                "未命名账号"
                                            } else {
                                                a.label.as_str()
                                            }
                                        })
                                        .unwrap_or("切换账号");
                                    let mut selected_id = active_account_id.to_string();
                                    egui::ComboBox::from_id_salt("home_acc_switcher")
                                        .selected_text(RichText::new(current_name).size(11.5))
                                        .width(118.0)
                                        .show_ui(ui, |ui| {
                                            for acc in accounts {
                                                let lbl = if acc.label.trim().is_empty() {
                                                    "未命名账号"
                                                } else {
                                                    acc.label.as_str()
                                                };
                                                if ui
                                                    .selectable_value(
                                                        &mut selected_id,
                                                        acc.id.clone(),
                                                        lbl,
                                                    )
                                                    .clicked()
                                                    && acc.id != active_account_id
                                                {
                                                    switch_account_id = Some(acc.id.clone());
                                                }
                                            }
                                        });
                                }
                            });
                        },
                    );
                });
                let orb_rect = egui::Rect::from_center_size(
                    egui::pos2(
                        resp.response.rect.left() + orb_size * 0.5,
                        resp.response.rect.center().y,
                    ),
                    vec2(orb_size, orb_size),
                );
                ui.allocate_new_ui(egui::UiBuilder::new().max_rect(orb_rect), |ui| {
                    status_orb(ui, orb_size, phase_color, is_pulsing, orb_icon);
                });
            },
            |ui| {
                ui.horizontal(|ui| {
                    if show_ring {
                        let prog = 1.0
                            - (snap.next_keep_remaining_sec as f32 / snap.keep_interval_sec as f32)
                                .clamp(0.0, 1.0);
                        radial_countdown(
                            ui,
                            50.0,
                            prog,
                            &format!("{}s", snap.next_keep_remaining_sec),
                            pal.online,
                            pal,
                        );
                    }
                    if !has_account && !snap.running {
                        if pill_button(
                            ui,
                            "去添加账号",
                            Some(IconKind::Plus),
                            pal.primary,
                            pal.primary_hover,
                            Color32::WHITE,
                            None,
                            vec2(124.0, 40.0),
                        )
                        .clicked()
                        {
                            action = Some(HomeAction::GoToAccounts);
                        }
                    } else {
                        let (label, fill, hover) = if snap.running {
                            ("断开连接", pal.error, Color32::from_rgb(239, 68, 68))
                        } else {
                            ("连接校园网", pal.primary, pal.primary_hover)
                        };
                        if pill_button(
                            ui,
                            label,
                            Some(IconKind::Bolt),
                            fill,
                            hover,
                            Color32::WHITE,
                            None,
                            vec2(124.0, 40.0),
                        )
                        .clicked()
                        {
                            action = Some(if snap.running {
                                HomeAction::Stop
                            } else {
                                HomeAction::Start
                            });
                        }
                    }
                });
            },
        );
        if let Some(id) = switch_account_id {
            action = Some(HomeAction::SwitchAccount(id));
        }
    });

    ui.add_space(12.0);

    // 2. Responsive KPI Grid (4 cols wide, 2x2 medium, 1 col narrow)
    let last_latency = snap
        .heartbeat_history
        .last()
        .map(|r| format!("{} ms", r.latency_ms))
        .unwrap_or_else(|| "-".into());
    let keep_period = if snap.keep_interval_sec > 0 {
        format!("{} s", snap.keep_interval_sec)
    } else {
        "-".into()
    };
    let kpis = [
        (IconKind::Clock, "在线时长", format_uptime(snap.connected_since_ms), pal.primary),
        (IconKind::Shield, "保活次数", format!("{} 次", snap.keep_success_count), pal.online),
        (IconKind::Refresh, "心跳周期", keep_period, pal.warn),
        (IconKind::Pulse, "最近延迟", last_latency, pal.primary),
    ];
    responsive_grid(ui, &kpis, 148.0, 4, 12.0, |ui, (icon, label, val, col)| {
        kpi_card(ui, *icon, label, val, *col, pal);
    });

    ui.add_space(12.0);

    // 3. Responsive Lower Pair: Heartbeat Chart | Active Network (equal height when side-by-side)
    let side_by_side = ui.available_width() >= 580.0;
    let mut lower_left_action: Option<HomeAction> = None;
    let mut lower_right_action: Option<HomeAction> = None;
    responsive_pair(
        ui,
        12.0,
        580.0,
        0.54,
        |ui| {
            card(pal).show(ui, |ui| {
                ui.set_width(ui.available_width());
                if side_by_side {
                    ui.set_min_height(198.0);
                }
                split_row(
                    ui,
                    8.0,
                    92.0,
                    |ui| {
                        ui.horizontal_wrapped(|ui| {
                            ui.label(semibold("心跳延迟曲线", 14.5, pal.text));
                            if !snap.heartbeat_history.is_empty() {
                                let total = snap.heartbeat_history.len();
                                let ok_count = snap
                                    .heartbeat_history
                                    .iter()
                                    .filter(|r| r.success)
                                    .count();
                                let rate = (ok_count as f32 / total as f32 * 100.0).round() as u32;
                                let avg = if ok_count > 0 {
                                    let sum: u64 = snap
                                        .heartbeat_history
                                        .iter()
                                        .filter(|r| r.success)
                                        .map(|r| r.latency_ms)
                                        .sum();
                                    sum / ok_count as u64
                                } else {
                                    0
                                };
                                let summary = if ok_count > 0 {
                                    format!("成功率 {rate}% · 均 {avg}ms")
                                } else {
                                    format!("成功率 {rate}%")
                                };
                                ui.label(RichText::new(summary).size(11.5).color(pal.muted));
                            }
                        });
                    },
                    |ui| {
                        if ui
                            .small_button(format!("历史 ({})", snap.heartbeat_history.len()))
                            .clicked()
                        {
                            lower_left_action = Some(HomeAction::OpenHistory);
                        }
                    },
                );
                ui.add_space(8.0);
                heartbeat_sparkline(ui, &snap.heartbeat_history, 102.0, pal);
                ui.add_space(10.0);
                ui.horizontal_wrapped(|ui| {
                    ui.add_enabled_ui(snap.running, |ui| {
                        if pill_button(
                            ui,
                            "重新认证",
                            Some(IconKind::Refresh),
                            pal.card_alt,
                            pal.card_hover,
                            pal.text,
                            Some(pal.border),
                            vec2(96.0, 32.0),
                        )
                        .clicked()
                        {
                            lower_left_action = Some(HomeAction::Reauth);
                        }
                    });
                    ui.add_enabled_ui(!snap.ip_renew_running, |ui| {
                        let lbl = if snap.ip_renew_running {
                            "更换中..."
                        } else {
                            "更换 IP"
                        };
                        if pill_button(
                            ui,
                            lbl,
                            Some(IconKind::Swap),
                            pal.card_alt,
                            pal.card_hover,
                            pal.text,
                            Some(pal.border),
                            vec2(96.0, 32.0),
                        )
                        .on_hover_text("释放并重新获取 DHCP 租约以申请新的校园网 IPv4（需约 5–15 秒，重认证后恢复在线）")
                        .clicked()
                        {
                            lower_left_action = Some(HomeAction::ChangeIp);
                        }
                    });
                    ui.add_enabled_ui(snap.phase == DialerPhase::Online, |ui| {
                        if pill_button(
                            ui,
                            "发送 KEEP",
                            Some(IconKind::Send),
                            pal.primary_soft,
                            Color32::from_rgba_unmultiplied(
                                pal.primary.r(),
                                pal.primary.g(),
                                pal.primary.b(),
                                46,
                            ),
                            pal.primary,
                            None,
                            vec2(96.0, 32.0),
                        )
                        .clicked()
                        {
                            lower_left_action = Some(HomeAction::SendKeep);
                        }
                    });
                });
                if !snap.ip_renew_message.is_empty() {
                    ui.add_space(6.0);
                    ui.add(
                        Label::new(
                            RichText::new(&snap.ip_renew_message)
                                .size(11.5)
                                .color(if snap.ip_renew_running { pal.warn } else { pal.muted }),
                        )
                        .wrap(),
                    );
                }
            });
        },
        |ui| {
            card(pal).show(ui, |ui| {
                ui.set_width(ui.available_width());
                if side_by_side {
                    ui.set_min_height(198.0);
                }
                split_row(
                    ui,
                    8.0,
                    90.0,
                    |ui| {
                        ui.horizontal_wrapped(|ui| {
                            ui.label(semibold("当前网络", 14.5, pal.text));
                            if snap.adapter_connected {
                                status_badge(
                                    ui,
                                    if snap.is_wifi { "Wi-Fi" } else { "有线" },
                                    pal.primary,
                                );
                            } else {
                                status_badge(ui, "未连接", pal.error);
                            }
                        });
                    },
                    |ui| {
                        if snap.adapter_connected && snap.is_wifi {
                            signal_bars(ui, snap.signal_quality, pal);
                        }
                    },
                );
                ui.add_space(10.0);
                if snap.adapter_connected {
                    ui.spacing_mut().item_spacing.y = 7.0;
                    if kv_row_copyable(ui, "网卡", &snap.adapter_name, 52.0, pal) {
                        lower_right_action = Some(HomeAction::CopyField(
                            "网卡".into(),
                            snap.adapter_name.clone(),
                        ));
                    }
                    if let Some(ref ssid) = snap.ssid {
                        let sig = match (snap.signal_quality, snap.rssi_dbm) {
                            (Some(q), Some(dbm)) => format!("{ssid} ({q}% / {dbm}dBm)"),
                            _ => ssid.clone(),
                        };
                        if kv_row_copyable(ui, "SSID", &sig, 52.0, pal) {
                            lower_right_action =
                                Some(HomeAction::CopyField("SSID".into(), ssid.clone()));
                        }
                    }
                    let ipv4 = snap.ipv4.as_deref().unwrap_or("-");
                    if kv_row_copyable(ui, "IPv4", ipv4, 52.0, pal) {
                        lower_right_action =
                            Some(HomeAction::CopyField("IPv4".into(), ipv4.to_string()));
                    }
                    let mac = snap.mac.as_deref().unwrap_or("-");
                    if kv_row_copyable(ui, "MAC", mac, 52.0, pal) {
                        lower_right_action =
                            Some(HomeAction::CopyField("MAC".into(), mac.to_string()));
                    }
                    let gw = or_dash(&snap.gateway_ip);
                    if kv_row_copyable(ui, "网关", gw, 52.0, pal) {
                        lower_right_action =
                            Some(HomeAction::CopyField("网关".into(), gw.to_string()));
                    }
                    if snap.link_speed_mbps > 0 {
                        let speed = format!("{} Mbps", snap.link_speed_mbps);
                        if kv_row_copyable(ui, "速率", &speed, 52.0, pal) {
                            lower_right_action = Some(HomeAction::CopyField("速率".into(), speed));
                        }
                    }
                } else {
                    ui.add_space(12.0);
                    ui.label(
                        RichText::new("未检测到可用 Wi-Fi 或有线网卡，请接入校园网。")
                            .color(pal.muted)
                            .size(12.5),
                    );
                }
            });
        },
    );
    if let Some(a) = lower_left_action.or(lower_right_action) {
        action = Some(a);
    }

    ui.add_space(12.0);

    // 4. CCTP Session Summary Card
    card(pal).show(ui, |ui| {
        ui.set_width(ui.available_width());
        split_row(
            ui,
            8.0,
            130.0,
            |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.label(semibold("CCTP 会话参数", 14.5, pal.text));
                    if snap.session.dynamic_zsm {
                        status_badge(ui, "动态 ZSM v2", pal.primary);
                    }
                });
            },
            |ui| {
                if snap.last_keep_at_ms > 0 {
                    ui.label(
                        RichText::new(format!("最近心跳 {}", format_ts(snap.last_keep_at_ms)))
                            .size(11.5)
                            .color(pal.muted),
                    );
                }
            },
        );
        ui.add_space(10.0);
        let s = &snap.session;
        let mut sess_left_action: Option<HomeAction> = None;
        let mut sess_right_action: Option<HomeAction> = None;
        responsive_pair(
            ui,
            20.0,
            460.0,
            0.5,
            |ui| {
                ui.spacing_mut().item_spacing.y = 6.0;
                if kv_row_copyable(ui, "加密算法", &s.algorithm_name, 74.0, pal) {
                    sess_left_action = Some(HomeAction::CopyField(
                        "加密算法".into(),
                        s.algorithm_name.clone(),
                    ));
                }
                let uip = or_dash(&s.user_ip);
                if kv_row_copyable(ui, "认证 IP", uip, 74.0, pal) {
                    sess_left_action =
                        Some(HomeAction::CopyField("认证 IP".into(), uip.to_string()));
                }
                let ac = or_dash(&s.ac_ip);
                if kv_row_copyable(ui, "AC IP", ac, 74.0, pal) {
                    sess_left_action = Some(HomeAction::CopyField("AC IP".into(), ac.to_string()));
                }
            },
            |ui| {
                ui.spacing_mut().item_spacing.y = 6.0;
                let amac = or_dash(&s.active_mac);
                if kv_row_copyable(ui, "认证 MAC", amac, 74.0, pal) {
                    sess_right_action =
                        Some(HomeAction::CopyField("认证 MAC".into(), amac.to_string()));
                }
                let cid = or_dash(&s.client_id_hash);
                if kv_row_copyable(ui, "Client-ID", cid, 74.0, pal) {
                    sess_right_action =
                        Some(HomeAction::CopyField("Client-ID".into(), cid.to_string()));
                }
                let kh = or_dash(&s.keep_host);
                if kv_row_copyable(ui, "保活主机", kh, 74.0, pal) {
                    sess_right_action =
                        Some(HomeAction::CopyField("保活主机".into(), kh.to_string()));
                }
            },
        );
        if let Some(a) = sess_left_action.or(sess_right_action) {
            action = Some(a);
        }
        if !s.school_id.is_empty() || !s.domain.is_empty() || !s.area.is_empty() {
            ui.add_space(8.0);
            ui.add(
                Label::new(
                    RichText::new(format!(
                        "school={}  ·  domain={}  ·  area={}",
                        or_dash(&s.school_id),
                        or_dash(&s.domain),
                        or_dash(&s.area)
                    ))
                    .size(11.5)
                    .color(pal.muted)
                    .monospace(),
                )
                .wrap(),
            );
        }
    });

    action
}

fn phase_accent(phase: DialerPhase, pal: Palette) -> Color32 {
    match phase {
        DialerPhase::Online | DialerPhase::ExternalOnline => pal.online,
        DialerPhase::Probing | DialerPhase::Authenticating | DialerPhase::WaitingSms => pal.warn,
        DialerPhase::ErrorBackoff => pal.error,
        DialerPhase::LinkUnreachable => pal.error,
        DialerPhase::Stopped | DialerPhase::WaitingNetwork | DialerPhase::SsidSkipped => pal.muted,
    }
}

fn or_dash(s: &str) -> &str {
    if s.is_empty() {
        "-"
    } else {
        s
    }
}

pub fn format_ts(ms: i64) -> String {
    if ms <= 0 {
        return "-".into();
    }
    Utc.timestamp_millis_opt(ms)
        .single()
        .map(|dt| dt.with_timezone(&Local).format("%H:%M:%S").to_string())
        .unwrap_or_else(|| "-".into())
}

fn format_uptime(since_ms: i64) -> String {
    if since_ms <= 0 {
        return "-".into();
    }
    let elapsed_sec = ((Utc::now().timestamp_millis() - since_ms).max(0)) / 1000;
    let h = elapsed_sec / 3600;
    let m = (elapsed_sec % 3600) / 60;
    let s = elapsed_sec % 60;
    if h > 0 {
        format!("{h}h {m:02}m")
    } else if m > 0 {
        format!("{m}m {s:02}s")
    } else {
        format!("{s}s")
    }
}
