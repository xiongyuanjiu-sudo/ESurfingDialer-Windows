use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use eframe::egui::{
    self, pos2, vec2, Align, Align2, Area, CentralPanel, Color32, CornerRadius, Frame, Id, Key,
    Layout, Margin, Modal, Order, ResizeDirection, RichText, ScrollArea, Sense, SidePanel, Stroke,
    TextEdit, TopBottomPanel, Ui, Vec2, ViewportCommand,
};

use crate::core::engine::dialer::DialerEngine;
use crate::core::engine::log_store::{LogLevel, LogStore};
use crate::core::engine::status::{DialerPhase, HeartbeatRecord};
use crate::core::network::net_info::{list_active_adapters, AdapterChoice};
use crate::data::settings::{AppSettings, ThemeMode};
use crate::data::storage::{app_data_dir, save_settings};
use crate::platform::autostart::set_autostart;
use crate::platform::spawn_show_window_listener;
use crate::platform::tray::{AppTray, TrayAction};
use crate::platform::window_chrome::WindowChrome;
use crate::ui::accounts::{
    render_account_editor, render_accounts, AccountEditorState, AccountsAction, EditorOutcome,
};
use crate::ui::diagnostics::{render_diagnostics, DiagnosticsAction};
use crate::ui::home::{format_ts, render_home, HomeAction};
use crate::ui::logs::{render_logs, LogFilterLevel, LogsAction};
use crate::ui::settings_view::{render_settings, SettingsAction, SettingsDraft};
use crate::ui::theme::{
    apply_theme_if_needed, install_cjk_fonts, modal_frame, semibold, status_badge, Palette,
};
use crate::ui::widgets::{paint_icon, pill_button, window_ctrl_button, IconKind};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum Tab {
    Home,
    Accounts,
    Diagnostics,
    Logs,
    Settings,
}

#[derive(Clone, Copy)]
enum ToastKind {
    Info,
    Success,
    Error,
}

struct ToastState {
    message: String,
    kind: ToastKind,
    at: Instant,
}

pub struct ESurfingApp {
    engine: Arc<DialerEngine>,
    log_store: LogStore,
    settings: AppSettings,
    settings_draft: SettingsDraft,
    tray: Option<AppTray>,
    window_chrome: WindowChrome,
    active_tab: Tab,
    adapters: Vec<AdapterChoice>,
    editor: Option<AccountEditorState>,
    confirm_delete_id: Option<String>,
    show_history_modal: bool,
    sms_input: String,
    sms_error: Option<String>,
    log_filter: LogFilterLevel,
    log_search: String,
    log_auto_scroll: bool,
    focus_log_search: bool,
    last_applied_dark: Option<bool>,
    window_hidden: bool,
    allow_exit: bool,
    show_requested: Arc<AtomicBool>,
    toast: Option<ToastState>,
}

impl ESurfingApp {
    pub fn new(
        cc: &eframe::CreationContext<'_>,
        mut settings: AppSettings,
        log_store: LogStore,
        start_minimized: bool,
    ) -> Self {
        install_cjk_fonts(&cc.egui_ctx);
        log_store.set_min_level(if settings.debug_logging {
            LogLevel::Debug
        } else {
            LogLevel::Info
        });
        #[cfg(windows)]
        {
            settings.auto_start_on_boot = crate::platform::autostart::is_autostart_enabled();
        }

        let initial_cfg = settings.to_dialer_config();
        let engine = Arc::new(DialerEngine::new(log_store.clone(), initial_cfg.clone()));
        if settings.auto_connect_on_launch && initial_cfg.has_credentials() {
            engine.start(initial_cfg);
        }

        let engine_for_quit = engine.clone();
        let quit_failsafe: Arc<dyn Fn() + Send + Sync + 'static> = Arc::new(move || {
            engine_for_quit.shutdown_with_timeout(Duration::from_secs(3));
        });
        let tray = match AppTray::new(cc.egui_ctx.clone(), quit_failsafe) {
            Ok(t) => Some(t),
            Err(e) => {
                log_store.warn(e);
                None
            }
        };

        let settings_draft = SettingsDraft::from_settings(&settings);
        let log_filter = if settings.debug_logging {
            LogFilterLevel::All
        } else {
            LogFilterLevel::Info
        };
        let adapters = list_active_adapters();
        let show_requested = Arc::new(AtomicBool::new(false));
        {
            let flag = show_requested.clone();
            let wake_ctx = cc.egui_ctx.clone();
            spawn_show_window_listener(move || {
                flag.store(true, Ordering::SeqCst);
                wake_ctx.request_repaint();
            });
        }

        let window_chrome = WindowChrome::from_creation_context(cc);

        let mut app = Self {
            engine,
            log_store,
            settings,
            settings_draft,
            tray,
            window_chrome,
            active_tab: Tab::Home,
            adapters,
            editor: None,
            confirm_delete_id: None,
            show_history_modal: false,
            sms_input: String::new(),
            sms_error: None,
            log_filter,
            log_search: String::new(),
            log_auto_scroll: true,
            focus_log_search: false,
            last_applied_dark: None,
            window_hidden: false,
            allow_exit: false,
            show_requested,
            toast: None,
        };

        if start_minimized && app.tray.is_some() {
            app.hide_to_tray(&cc.egui_ctx);
        }
        app
    }

    fn persist_and_sync(&mut self) {
        if let Err(e) = save_settings(&self.settings) {
            self.log_store.error(format!("保存配置失败: {e}"));
            self.show_toast(e, ToastKind::Error);
        }
        self.engine.update_config(self.settings.to_dialer_config());
    }

    fn show_toast(&mut self, msg: impl Into<String>, kind: ToastKind) {
        self.toast = Some(ToastState {
            message: msg.into(),
            kind,
            at: Instant::now(),
        });
    }

    fn switch_account(&mut self, account_id: String, is_running: bool) {
        self.settings.active_account_id = account_id;
        self.persist_and_sync();
        if is_running {
            self.engine.trigger_reauth_now();
            self.show_toast("已切换账号，正在重新认证...", ToastKind::Info);
        } else {
            self.show_toast("已切换当前账号", ToastKind::Success);
        }
    }

    fn build_diagnostic_report(
        &self,
        snap: &crate::core::engine::status::DialerSnapshot,
    ) -> String {
        let mut lines = Vec::new();
        lines.push(format!(
            "ESurfingDialer 脱敏诊断报告 ({})",
            chrono::Local::now().format("%Y-%m-%d %H:%M:%S")
        ));
        lines.push("========================================".into());
        lines.push(format!(
            "运行状态: {} / {}",
            if snap.running { "运行中" } else { "已停止" },
            snap.phase.display_title()
        ));
        lines.push(format!("状态详情: {}", snap.detail_message));
        lines.push(format!(
            "网卡绑定: {}",
            if self.settings.preferred_adapter.trim().is_empty() {
                "自动选择"
            } else {
                self.settings.preferred_adapter.trim()
            }
        ));
        lines.push(format!(
            "活动网卡: {} ({})",
            if snap.adapter_name.is_empty() {
                "-"
            } else {
                &snap.adapter_name
            },
            if snap.adapter_connected {
                if snap.is_wifi { "Wi-Fi" } else { "有线" }
            } else {
                "未连接"
            }
        ));
        if let Some(ref ssid) = snap.ssid {
            lines.push(format!("Wi-Fi SSID: {ssid}"));
        }
        lines.push(format!(
            "IPv4: {} | MAC: {} | 网关: {}",
            snap.ipv4.as_deref().unwrap_or("-"),
            snap.mac.as_deref().unwrap_or("-"),
            if snap.gateway_ip.is_empty() {
                "-"
            } else {
                &snap.gateway_ip
            }
        ));
        lines.push(format!(
            "DNS: {}",
            if snap.dns_servers.is_empty() {
                "-".into()
            } else {
                snap.dns_servers.join(", ")
            }
        ));
        let p = &snap.diagnostic_probe;
        lines.push(format!(
            "最近体检: {} | DNS={}ms | 网关={}ms | 公网204={}ms (抖动={}ms)",
            if p.captive_status_label.is_empty() {
                "待检测"
            } else {
                &p.captive_status_label
            },
            p.dns_latency_ms
                .map(|v| v.to_string())
                .unwrap_or_else(|| "-".into()),
            p.gateway_latency_ms
                .map(|v| v.to_string())
                .unwrap_or_else(|| "-".into()),
            p.public_rtt_avg_ms
                .map(|v| v.to_string())
                .unwrap_or_else(|| "-".into()),
            p.public_rtt_jitter_ms
                .map(|v| v.to_string())
                .unwrap_or_else(|| "-".into())
        ));
        let s = &snap.session;
        lines.push(format!(
            "CCTP 会话: algo={} | 动态ZSM={} | AC={} | 保活主机={} | ClientID={}",
            s.algorithm_name,
            if s.dynamic_zsm { "是" } else { "否" },
            if s.ac_ip.is_empty() { "-" } else { &s.ac_ip },
            if s.keep_host.is_empty() {
                "-"
            } else {
                &s.keep_host
            },
            if s.client_id_hash.is_empty() {
                "-"
            } else {
                &s.client_id_hash
            }
        ));
        lines.push("----------------------------------------".into());
        lines.push("最近 30 条脱敏日志:".into());
        let entries = self.log_store.entries();
        let start = entries.len().saturating_sub(30);
        for e in &entries[start..] {
            lines.push(format!("[{}] [{}] {}", e.time, e.level.label(), e.message));
        }
        lines.join("\n")
    }

    fn handle_shortcuts(&mut self, ctx: &egui::Context, modal_open: bool) {
        if modal_open {
            return;
        }
        let ctrl_f = ctx.input(|i| i.modifiers.command && i.key_pressed(Key::F));
        if ctrl_f && self.active_tab == Tab::Logs {
            self.focus_log_search = true;
            return;
        }
        let ctrl_s = ctx.input(|i| i.modifiers.command && i.key_pressed(Key::S));
        if ctrl_s && self.active_tab == Tab::Settings {
            if self.settings_draft.is_dirty(&self.settings)
                && self.settings_draft.apply_to(&mut self.settings)
            {
                self.persist_and_sync();
                self.show_toast("设置已保存", ToastKind::Success);
            }
            return;
        }
        if ctx.wants_keyboard_input() {
            return;
        }
        let ctrl_enter = ctx.input(|i| i.modifiers.command && i.key_pressed(Key::Enter));
        if ctrl_enter {
            if self.engine.snapshot().running {
                self.engine.stop();
            } else if self.settings.to_dialer_config().has_credentials() {
                self.engine.start(self.settings.to_dialer_config());
            } else {
                self.active_tab = Tab::Accounts;
                self.show_toast("请先添加并保存校园网账号", ToastKind::Error);
            }
            return;
        }
        let switch = ctx.input(|i| {
            if !i.modifiers.command {
                return None;
            }
            if i.key_pressed(Key::Num1) {
                Some(Tab::Home)
            } else if i.key_pressed(Key::Num2) {
                Some(Tab::Accounts)
            } else if i.key_pressed(Key::Num3) {
                Some(Tab::Diagnostics)
            } else if i.key_pressed(Key::Num4) {
                Some(Tab::Logs)
            } else if i.key_pressed(Key::Num5) {
                Some(Tab::Settings)
            } else {
                None
            }
        });
        if let Some(tab) = switch {
            if self.active_tab != tab {
                self.active_tab = tab;
                self.confirm_delete_id = None;
                if tab == Tab::Diagnostics {
                    self.adapters = list_active_adapters();
                }
            }
        }
    }

    fn hide_to_tray(&mut self, ctx: &egui::Context) {
        self.window_hidden = true;
        ctx.send_viewport_cmd(ViewportCommand::Visible(false));
    }

    fn show_from_tray(&mut self, ctx: &egui::Context) {
        self.window_hidden = false;
        ctx.send_viewport_cmd(ViewportCommand::Visible(true));
        ctx.send_viewport_cmd(ViewportCommand::Minimized(false));
        ctx.send_viewport_cmd(ViewportCommand::Focus);
    }

    fn request_quit(&mut self, ctx: &egui::Context) {
        self.allow_exit = true;
        if let Some(tray) = self.tray.take() {
            tray.mark_quit_handled();
            tray.hide();
            drop(tray);
        }
        self.engine.shutdown_with_timeout(Duration::from_secs(3));
        ctx.send_viewport_cmd(ViewportCommand::Close);
        ctx.request_repaint();
        std::process::exit(0);
    }

    fn handle_tray_events(&mut self, ctx: &egui::Context) {
        let actions = match self.tray.as_ref() {
            Some(t) => t.poll_actions(),
            None => Vec::new(),
        };
        if actions.is_empty() {
            return;
        }
        let is_minimized = ctx.input(|i| i.viewport().minimized.unwrap_or(false));
        for act in actions {
            match act {
                TrayAction::ToggleWindow => {
                    if self.window_hidden || is_minimized {
                        self.show_from_tray(ctx);
                    } else {
                        self.hide_to_tray(ctx);
                    }
                }
                TrayAction::ToggleConnect => {
                    if self.engine.snapshot().running {
                        self.engine.stop();
                    } else if self.settings.to_dialer_config().has_credentials() {
                        self.engine.start(self.settings.to_dialer_config());
                    } else {
                        self.show_from_tray(ctx);
                        self.active_tab = Tab::Accounts;
                        self.show_toast("请先添加并保存校园网账号", ToastKind::Error);
                    }
                }
                TrayAction::SendKeep => self.engine.send_keep_now(),
                TrayAction::Reauth => self.engine.trigger_reauth_now(),
                TrayAction::Quit => self.request_quit(ctx),
            }
        }
    }

    fn render_titlebar(&mut self, ctx: &egui::Context, pal: Palette, phase: DialerPhase) {
        let is_maximized = ctx.input(|i| i.viewport().maximized.unwrap_or(false));
        let bar_h = 38.0_f32;
        TopBottomPanel::top("custom_titlebar")
            .exact_height(bar_h)
            .frame(Frame::NONE.fill(pal.titlebar))
            .show(ctx, |ui| {
                let rect = ui.max_rect();
                let ctrl_w = 46.0_f32;
                let theme_w = 40.0_f32;
                let right_buttons_w = ctrl_w * 3.0 + theme_w;
                let drag_rect = egui::Rect::from_min_max(
                    rect.min,
                    pos2((rect.right() - right_buttons_w).max(rect.left()), rect.bottom()),
                );

                // Strictly separate drag zone (left) from button zone (right) — zero overlap!
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 0.0;
                    let drag_resp = ui.allocate_rect(drag_rect, Sense::click_and_drag());
                    if drag_resp.drag_started_by(egui::PointerButton::Primary) {
                        ctx.send_viewport_cmd(ViewportCommand::StartDrag);
                    }
                    if drag_resp.double_clicked() {
                        ctx.send_viewport_cmd(ViewportCommand::Maximized(!is_maximized));
                    }

                    // Brand mark & title painted directly inside drag area so clicks pass cleanly
                    let p = ui.painter();
                    let badge = egui::Rect::from_center_size(
                        pos2(rect.left() + 24.0, rect.center().y),
                        vec2(20.0, 20.0),
                    );
                    p.rect_filled(badge, CornerRadius::same(6), pal.primary);
                    paint_icon(p, badge.center(), 12.0, IconKind::Wifi, Color32::WHITE);
                    let galley = p.layout_no_wrap(
                        "ESurfingDialer".to_string(),
                        egui::FontId::new(12.5, crate::ui::theme::bold_family()),
                        pal.text,
                    );
                    let tx = badge.right() + 8.0;
                    let tw = galley.size().x;
                    p.galley(pos2(tx, rect.center().y - galley.size().y * 0.5), galley, pal.text);

                    let dot_col = match phase {
                        DialerPhase::Online | DialerPhase::ExternalOnline => pal.online,
                        DialerPhase::Probing
                        | DialerPhase::Authenticating
                        | DialerPhase::WaitingSms => pal.warn,
                        DialerPhase::ErrorBackoff => pal.error,
                        _ => pal.muted,
                    };
                    p.circle_filled(pos2(tx + tw + 12.0, rect.center().y), 3.5, dot_col);

                    // Flush right-side theme & Win11 window control buttons
                    let hover_bg = if pal.dark {
                        Color32::from_rgba_unmultiplied(255, 255, 255, 18)
                    } else {
                        Color32::from_rgba_unmultiplied(0, 0, 0, 14)
                    };
                    if window_ctrl_button(
                        ui,
                        if pal.dark { IconKind::Sun } else { IconKind::Moon },
                        theme_w,
                        bar_h,
                        pal.muted,
                        pal.text,
                        hover_bg,
                        "切换浅色 / 深色模式",
                    )
                    .clicked()
                    {
                        self.settings.theme_mode = if pal.dark {
                            ThemeMode::Light
                        } else {
                            ThemeMode::Dark
                        };
                        self.last_applied_dark = None;
                        self.persist_and_sync();
                    }
                    if window_ctrl_button(
                        ui,
                        IconKind::Minimize,
                        ctrl_w,
                        bar_h,
                        pal.text_secondary,
                        pal.text,
                        hover_bg,
                        "最小化",
                    )
                    .clicked()
                    {
                        ctx.send_viewport_cmd(ViewportCommand::Minimized(true));
                    }
                    if window_ctrl_button(
                        ui,
                        if is_maximized {
                            IconKind::Restore
                        } else {
                            IconKind::Maximize
                        },
                        ctrl_w,
                        bar_h,
                        pal.text_secondary,
                        pal.text,
                        hover_bg,
                        if is_maximized { "还原" } else { "最大化" },
                    )
                    .clicked()
                    {
                        ctx.send_viewport_cmd(ViewportCommand::Maximized(!is_maximized));
                    }
                    if window_ctrl_button(
                        ui,
                        IconKind::Close,
                        ctrl_w,
                        bar_h,
                        pal.text_secondary,
                        Color32::WHITE,
                        Color32::from_rgb(232, 17, 35),
                        "关闭",
                    )
                    .clicked()
                    {
                        if self.settings.minimize_to_tray_on_close && self.tray.is_some() {
                            self.hide_to_tray(ctx);
                        } else {
                            self.request_quit(ctx);
                        }
                    }
                });

                // Subtle bottom hairline separator
                ui.painter().line_segment(
                    [rect.left_bottom(), rect.right_bottom()],
                    Stroke::new(1.0_f32, pal.divider),
                );
            });
    }

    fn render_sidebar(
        &mut self,
        ctx: &egui::Context,
        pal: Palette,
        snap: &crate::core::engine::status::DialerSnapshot,
    ) {
        SidePanel::left("nav_sidebar")
            .resizable(false)
            .exact_width(178.0)
            .frame(
                Frame::NONE
                    .fill(pal.sidebar)
                    .inner_margin(Margin::symmetric(10, 14)),
            )
            .show(ctx, |ui| {
                let panel_rect = ui.max_rect();
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 4.0;
                    for (tab, icon, label, tip) in [
                        (Tab::Home, IconKind::Home, "概览", "概览 (Ctrl+1)"),
                        (Tab::Accounts, IconKind::Accounts, "账号", "账号 (Ctrl+2)"),
                        (Tab::Diagnostics, IconKind::Diagnostics, "网络诊断", "网络诊断 (Ctrl+3)"),
                        (Tab::Logs, IconKind::Logs, "日志", "日志 (Ctrl+4)"),
                        (Tab::Settings, IconKind::Settings, "设置", "设置 (Ctrl+5)"),
                    ] {
                        let selected = self.active_tab == tab;
                        let (rect, resp) = ui.allocate_exact_size(
                            vec2(ui.available_width(), 38.0),
                            Sense::click(),
                        );
                        if selected {
                            ui.painter().rect_filled(
                                rect,
                                CornerRadius::same(9),
                                pal.primary_soft,
                            );
                            let bar = egui::Rect::from_min_max(
                                pos2(rect.left() + 2.0, rect.center().y - 9.0),
                                pos2(rect.left() + 5.0, rect.center().y + 9.0),
                            );
                            ui.painter()
                                .rect_filled(bar, CornerRadius::same(2), pal.primary);
                        } else if resp.hovered() {
                            ui.painter().rect_filled(
                                rect,
                                CornerRadius::same(9),
                                Color32::from_rgba_unmultiplied(
                                    pal.text.r(),
                                    pal.text.g(),
                                    pal.text.b(),
                                    10,
                                ),
                            );
                        }

                        let fg = if selected {
                            pal.primary
                        } else {
                            pal.text_secondary
                        };
                        paint_icon(
                            ui.painter(),
                            pos2(rect.left() + 21.0, rect.center().y),
                            15.5,
                            icon,
                            fg,
                        );
                        ui.painter().text(
                            pos2(rect.left() + 40.0, rect.center().y),
                            Align2::LEFT_CENTER,
                            label,
                            egui::FontId::new(
                                13.2,
                                if selected {
                                    crate::ui::theme::bold_family()
                                } else {
                                    egui::FontFamily::Proportional
                                },
                            ),
                            fg,
                        );
                        if resp.hovered() {
                            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                        }
                        if resp.on_hover_text(tip).clicked() && !selected {
                            self.active_tab = tab;
                            self.confirm_delete_id = None;
                            if tab == Tab::Diagnostics {
                                self.adapters = list_active_adapters();
                            }
                        }
                    }
                });

                // Bottom live status card (clickable -> Diagnostics)
                ui.with_layout(Layout::bottom_up(Align::LEFT), |ui| {
                    ui.add_space(12.0);
                    let chip_resp = Frame::NONE
                        .fill(pal.card)
                        .corner_radius(CornerRadius::same(11))
                        .inner_margin(Margin::symmetric(10, 10))
                        .stroke(Stroke::new(1.0_f32, pal.border))
                        .show(ui, |ui| {
                            let w = ui.available_width();
                            ui.set_width(w);
                            let dot_col = match snap.phase {
                                DialerPhase::Online | DialerPhase::ExternalOnline => pal.online,
                                DialerPhase::Probing
                                | DialerPhase::Authenticating
                                | DialerPhase::WaitingSms => pal.warn,
                                DialerPhase::ErrorBackoff => pal.error,
                                _ => pal.muted,
                            };
                            let text_w = (w - 18.0).max(60.0);
                            let resp = ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 0.0;
                                ui.add_space(18.0);
                                ui.allocate_ui_with_layout(
                                    vec2(text_w, 0.0),
                                    Layout::top_down(Align::LEFT),
                                    |ui| {
                                        ui.set_max_width(text_w);
                                        ui.spacing_mut().item_spacing.y = 1.0;
                                        let title = snap
                                            .ssid
                                            .as_deref()
                                            .or_else(|| {
                                                if snap.adapter_name.is_empty() {
                                                    None
                                                } else {
                                                    Some(&snap.adapter_name)
                                                }
                                            })
                                            .unwrap_or("未连接网络");
                                        ui.add(
                                            egui::Label::new(semibold(title, 12.0, pal.text))
                                                .truncate(),
                                        );
                                        ui.add(
                                            egui::Label::new(
                                                RichText::new(
                                                    snap.ipv4.as_deref().unwrap_or("等待接入"),
                                                )
                                                .size(10.8)
                                                .color(pal.muted)
                                                .monospace(),
                                            )
                                            .truncate(),
                                        );
                                    },
                                );
                            });
                            ui.painter().circle_filled(
                                pos2(resp.response.rect.left() + 5.0, resp.response.rect.center().y),
                                3.8,
                                dot_col,
                            );
                        });
                    let interact = ui.interact(
                        chip_resp.response.rect,
                        Id::new("sidebar_net_chip"),
                        Sense::click(),
                    );
                    if interact.hovered() {
                        ui.painter().rect_stroke(
                            chip_resp.response.rect,
                            CornerRadius::same(11),
                            Stroke::new(1.2_f32, pal.primary),
                            egui::StrokeKind::Inside,
                        );
                        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                    }
                    if interact
                        .on_hover_text("点击前往网络诊断与网卡绑定")
                        .clicked()
                    {
                        self.active_tab = Tab::Diagnostics;
                        self.confirm_delete_id = None;
                        self.adapters = list_active_adapters();
                    }
                });

                // Single clean right divider line separating sidebar from canvas
                ui.painter().line_segment(
                    [
                        pos2(panel_rect.right() + 10.0, panel_rect.top() - 14.0),
                        pos2(panel_rect.right() + 10.0, panel_rect.bottom() + 14.0),
                    ],
                    Stroke::new(1.0_f32, pal.divider),
                );
            });
    }

    fn render_resize_handles(&self, ctx: &egui::Context) {
        if ctx.input(|i| i.viewport().maximized.unwrap_or(false)) {
            return;
        }
        let sr = ctx.screen_rect();
        let edge = 5.0_f32;
        let top_edge = 4.0_f32;
        let handles = [
            // 4 edges
            (
                "rs_north",
                egui::Rect::from_min_max(
                    pos2(sr.left() + 10.0, sr.top()),
                    pos2(sr.right() - 10.0, sr.top() + top_edge),
                ),
                ResizeDirection::North,
                egui::CursorIcon::ResizeVertical,
            ),
            (
                "rs_south",
                egui::Rect::from_min_max(
                    pos2(sr.left() + 10.0, sr.bottom() - edge),
                    pos2(sr.right() - 12.0, sr.bottom()),
                ),
                ResizeDirection::South,
                egui::CursorIcon::ResizeVertical,
            ),
            (
                "rs_west",
                egui::Rect::from_min_max(
                    pos2(sr.left(), sr.top() + 10.0),
                    pos2(sr.left() + edge, sr.bottom() - 10.0),
                ),
                ResizeDirection::West,
                egui::CursorIcon::ResizeHorizontal,
            ),
            (
                "rs_east",
                egui::Rect::from_min_max(
                    pos2(sr.right() - edge, sr.top() + 10.0),
                    pos2(sr.right(), sr.bottom() - 12.0),
                ),
                ResizeDirection::East,
                egui::CursorIcon::ResizeHorizontal,
            ),
            // 4 corners (keep NE tiny so Win11 close button stays easy to hit)
            (
                "rs_nw",
                egui::Rect::from_min_max(sr.min, pos2(sr.left() + 10.0, sr.top() + 10.0)),
                ResizeDirection::NorthWest,
                egui::CursorIcon::ResizeNwSe,
            ),
            (
                "rs_ne",
                egui::Rect::from_min_max(pos2(sr.right() - 6.0, sr.top()), pos2(sr.right(), sr.top() + 6.0)),
                ResizeDirection::NorthEast,
                egui::CursorIcon::ResizeNeSw,
            ),
            (
                "rs_sw",
                egui::Rect::from_min_max(
                    pos2(sr.left(), sr.bottom() - 10.0),
                    pos2(sr.left() + 10.0, sr.bottom()),
                ),
                ResizeDirection::SouthWest,
                egui::CursorIcon::ResizeNeSw,
            ),
            (
                "rs_se",
                egui::Rect::from_min_max(pos2(sr.right() - 12.0, sr.bottom() - 12.0), sr.max),
                ResizeDirection::SouthEast,
                egui::CursorIcon::ResizeNwSe,
            ),
        ];
        for (id, rect, dir, cursor) in handles {
            Area::new(Id::new(id))
                .order(Order::Foreground)
                .fixed_pos(rect.min)
                .show(ctx, |ui| {
                    let (_, r) = ui.allocate_exact_size(rect.size(), Sense::drag());
                    if r.hovered() || r.dragged() {
                        ctx.set_cursor_icon(cursor);
                    }
                    if r.drag_started() {
                        ctx.send_viewport_cmd(ViewportCommand::BeginResize(dir));
                    }
                });
        }
    }

    fn render_sms_modal(&mut self, ctx: &egui::Context, pal: Palette) {
        Modal::new(Id::new("sms_verify_modal"))
            .frame(modal_frame(pal))
            .show(ctx, |ui| {
                ui.set_width(360.0);
                ui.label(semibold("需要短信验证码", 17.0, pal.text));
                ui.add_space(6.0);
                ui.label(
                    RichText::new("运营商已下发短信验证码，请输入后继续认证：")
                        .size(13.0)
                        .color(pal.muted),
                );
                ui.add_space(10.0);
                let resp = ui.add(
                    TextEdit::singleline(&mut self.sms_input)
                        .hint_text("请输入短信验证码")
                        .desired_width(320.0),
                );
                if !ui.ctx().memory(|m| m.focused().is_some()) {
                    resp.request_focus();
                }
                if let Some(ref err) = self.sms_error {
                    ui.add_space(4.0);
                    ui.label(RichText::new(err).color(pal.error).size(12.0));
                }
                ui.add_space(14.0);
                ui.horizontal(|ui| {
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let enter = ui.input(|i| i.key_pressed(Key::Enter));
                        if pill_button(
                            ui,
                            "提交",
                            None,
                            pal.primary,
                            pal.primary_hover,
                            Color32::WHITE,
                            None,
                            vec2(78.0, 34.0),
                        )
                        .clicked()
                            || enter
                        {
                            let code = self.sms_input.trim().to_string();
                            if code.is_empty() {
                                self.sms_error = Some("验证码不能为空".into());
                            } else {
                                self.sms_input.clear();
                                self.sms_error = None;
                                self.engine.submit_sms_code(code);
                            }
                        }
                        if pill_button(
                            ui,
                            "取消",
                            None,
                            pal.card_alt,
                            pal.card_hover,
                            pal.text,
                            Some(pal.border),
                            vec2(72.0, 34.0),
                        )
                        .clicked()
                        {
                            self.sms_input.clear();
                            self.sms_error = None;
                            self.engine.submit_sms_code(String::new());
                        }
                    });
                });
            });
    }

    fn render_history_modal(
        &mut self,
        ctx: &egui::Context,
        history: &[HeartbeatRecord],
        pal: Palette,
    ) {
        let max_w = (ctx.screen_rect().width() - 64.0).clamp(400.0, 620.0);
        let max_h = (ctx.screen_rect().height() - 96.0).clamp(260.0, 440.0);

        let modal_resp = Modal::new(Id::new("heartbeat_history_modal"))
            .frame(modal_frame(pal))
            .show(ctx, |ui| {
                ui.set_width(max_w);
                ui.set_max_height(max_h);

                ui.horizontal(|ui| {
                    ui.label(semibold("心跳历史记录", 17.0, pal.text));
                    ui.label(
                        RichText::new(format!("共 {} 条", history.len()))
                            .color(pal.muted)
                            .size(12.5),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui.small_button("关闭").clicked() {
                            self.show_history_modal = false;
                        }
                        if !history.is_empty() && ui.small_button("清空记录").clicked() {
                            self.engine.clear_heartbeat_history();
                        }
                    });
                });
                ui.add_space(8.0);
                ui.separator();
                ui.add_space(8.0);

                ScrollArea::vertical()
                    .max_height((max_h - 84.0).max(160.0))
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        if history.is_empty() {
                            ui.vertical_centered(|ui| {
                                ui.add_space(36.0);
                                ui.label(RichText::new("暂无心跳记录").color(pal.muted));
                                ui.add_space(36.0);
                            });
                            return;
                        }
                        egui::Grid::new("hb_history_grid_v3")
                            .num_columns(6)
                            .striped(true)
                            .spacing([14.0, 7.0])
                            .show(ui, |ui| {
                                for h in ["状态", "序号", "时间", "触发", "耗时", "详情"] {
                                    ui.label(semibold(h, 12.0, pal.muted));
                                }
                                ui.end_row();
                                for rec in history.iter().rev() {
                                    status_badge(
                                        ui,
                                        if rec.success { "成功" } else { "失败" },
                                        if rec.success { pal.online } else { pal.error },
                                    );
                                    ui.label(
                                        RichText::new(format!("#{}", rec.seq))
                                            .size(12.0)
                                            .monospace(),
                                    );
                                    ui.label(
                                        RichText::new(format_ts(rec.timestamp_ms))
                                            .size(12.0)
                                            .monospace(),
                                    );
                                    ui.label(RichText::new(&rec.trigger).size(12.0));
                                    ui.label(
                                        RichText::new(format!("{}ms", rec.latency_ms))
                                            .size(12.0)
                                            .monospace(),
                                    );
                                    let detail_text = if rec.success {
                                        format!("下次 {}s · {}", rec.next_interval_sec, rec.detail)
                                    } else {
                                        rec.detail.clone()
                                    };
                                    ui.add(
                                        egui::Label::new(
                                            RichText::new(detail_text)
                                                .size(12.0)
                                                .color(pal.muted),
                                        )
                                        .wrap(),
                                    );
                                    ui.end_row();
                                }
                            });
                    });
            });

        if modal_resp.should_close() {
            self.show_history_modal = false;
        }
    }

    fn render_floating_toast(&mut self, ctx: &egui::Context, pal: Palette) {
        let Some(ref toast) = self.toast else {
            return;
        };
        if toast.at.elapsed() >= Duration::from_secs(3) {
            self.toast = None;
            return;
        }
        let accent = match toast.kind {
            ToastKind::Info => pal.primary,
            ToastKind::Success => pal.online,
            ToastKind::Error => pal.error,
        };
        let bg = if pal.dark {
            Color32::from_rgb(33, 39, 52)
        } else {
            Color32::from_rgb(24, 29, 38)
        };
        Area::new(Id::new("floating_toast"))
            .order(Order::Foreground)
            .interactable(false)
            .anchor(Align2::CENTER_BOTTOM, Vec2::new(0.0, -24.0))
            .show(ctx, |ui| {
                Frame::NONE
                    .fill(bg)
                    .stroke(Stroke::new(1.0_f32, accent))
                    .corner_radius(CornerRadius::same(99))
                    .inner_margin(Margin::symmetric(18, 9))
                    .shadow(egui::Shadow {
                        offset: [0, 6],
                        blur: 18,
                        spread: 0,
                        color: Color32::from_black_alpha(65),
                    })
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            let (dr, _) = ui.allocate_exact_size(vec2(7.0, 7.0), Sense::hover());
                            ui.painter().circle_filled(dr.center(), 3.5, accent);
                            ui.label(
                                RichText::new(&toast.message)
                                    .size(12.5)
                                    .color(Color32::WHITE),
                            );
                        });
                    });
            });
    }

    fn render_active_page(
        &mut self,
        ui: &mut Ui,
        ctx: &egui::Context,
        pal: Palette,
        snap: &crate::core::engine::status::DialerSnapshot,
    ) {
        match self.active_tab {
            Tab::Home => {
                let has_acc = self
                    .settings
                    .active_account()
                    .map(|a| !a.user.trim().is_empty() && !a.password.is_empty())
                    .unwrap_or(false);
                if let Some(act) = render_home(
                    ui,
                    snap,
                    &self.settings.accounts,
                    &self.settings.active_account_id,
                    pal,
                    has_acc,
                ) {
                    match act {
                        HomeAction::Start => self.engine.start(self.settings.to_dialer_config()),
                        HomeAction::Stop => self.engine.stop(),
                        HomeAction::Reauth => self.engine.trigger_reauth_now(),
                        HomeAction::ChangeIp => self.engine.change_ip_now(),
                        HomeAction::SendKeep => self.engine.send_keep_now(),
                        HomeAction::OpenHistory => self.show_history_modal = true,
                        HomeAction::GoToAccounts => self.active_tab = Tab::Accounts,
                        HomeAction::SwitchAccount(id) => {
                            if id != self.settings.active_account_id {
                                self.switch_account(id, snap.running);
                            }
                        }
                        HomeAction::CopyField(label, val) => {
                            ctx.copy_text(val.clone());
                            self.show_toast(format!("已复制 {label}: {val}"), ToastKind::Success);
                        }
                    }
                }
            }
            Tab::Accounts => {
                if let Some(act) = render_accounts(
                    ui,
                    &mut self.settings,
                    &mut self.confirm_delete_id,
                    pal,
                ) {
                    match act {
                        AccountsAction::SettingsChanged => {
                            self.persist_and_sync();
                            self.show_toast("账号配置已更新", ToastKind::Success);
                        }
                        AccountsAction::SwitchAccount(id) => {
                            self.switch_account(id, snap.running);
                        }
                        AccountsAction::StartEdit(profile) => {
                            let is_new = !self
                                .settings
                                .accounts
                                .iter()
                                .any(|a| a.id == profile.id);
                            self.editor = Some(AccountEditorState::new(profile, is_new));
                        }
                    }
                }
            }
            Tab::Diagnostics => {
                if let Some(act) = render_diagnostics(
                    ui,
                    snap,
                    &self.settings.preferred_adapter,
                    &self.adapters,
                    pal,
                ) {
                    match act {
                        DiagnosticsAction::ProbeNow => self.engine.probe_now(),
                        DiagnosticsAction::ForceTerm => self.engine.force_term_now(),
                        DiagnosticsAction::CopyReport => {
                            let report = self.build_diagnostic_report(snap);
                            ctx.copy_text(report);
                            self.show_toast("脱敏诊断报告已复制到剪贴板", ToastKind::Success);
                        }
                        DiagnosticsAction::RefreshAdapters => {
                            self.adapters = list_active_adapters();
                            self.show_toast(
                                format!("已刷新 {} 个活动网卡", self.adapters.len()),
                                ToastKind::Info,
                            );
                        }
                        DiagnosticsAction::SelectAdapter(name) => {
                            self.settings.preferred_adapter = name.clone();
                            self.persist_and_sync();
                            let msg = if name.is_empty() {
                                "已恢复自动选择网卡".to_string()
                            } else {
                                format!("已绑定网卡：{name}")
                            };
                            self.show_toast(msg, ToastKind::Success);
                        }
                    }
                }
            }
            Tab::Logs => {
                let focus_search = self.focus_log_search;
                self.focus_log_search = false;
                if let Some(act) = render_logs(
                    ui,
                    &self.log_store,
                    &mut self.log_filter,
                    &mut self.log_search,
                    &mut self.log_auto_scroll,
                    focus_search,
                    pal,
                ) {
                    match act {
                        LogsAction::Copy => {
                            ctx.copy_text(self.log_store.export_text());
                            self.show_toast("日志已复制到剪贴板", ToastKind::Success);
                        }
                        LogsAction::Export => {
                            let text = self.log_store.export_text();
                            let ts = chrono::Local::now().format("%Y%m%d-%H%M%S");
                            if let Some(path) = rfd::FileDialog::new()
                                .set_file_name(format!("ESurfingDialer-log-{ts}.txt"))
                                .add_filter("Text", &["txt"])
                                .save_file()
                            {
                                match std::fs::write(&path, text) {
                                    Ok(()) => self.show_toast(
                                        format!("已导出日志至 {}", path.display()),
                                        ToastKind::Success,
                                    ),
                                    Err(e) => self
                                        .show_toast(format!("导出失败: {e}"), ToastKind::Error),
                                }
                            }
                        }
                    }
                }
            }
            Tab::Settings => {
                if let Some(act) = render_settings(
                    ui,
                    &mut self.settings,
                    &mut self.settings_draft,
                    snap.ssid.as_deref(),
                    pal,
                ) {
                    match act {
                        SettingsAction::Changed => {
                            self.persist_and_sync();
                            self.show_toast("设置已保存", ToastKind::Success);
                        }
                        SettingsAction::AutostartChanged(enabled) => {
                            if let Err(e) = set_autostart(enabled) {
                                self.log_store.error(e.clone());
                                self.settings.auto_start_on_boot = !enabled;
                                self.show_toast(e, ToastKind::Error);
                            } else {
                                self.show_toast(
                                    if enabled {
                                        "已开启开机自启动"
                                    } else {
                                        "已关闭开机自启动"
                                    },
                                    ToastKind::Success,
                                );
                            }
                            self.persist_and_sync();
                        }
                        SettingsAction::DebugLogChanged(enabled) => {
                            self.log_store.set_min_level(if enabled {
                                LogLevel::Debug
                            } else {
                                LogLevel::Info
                            });
                            self.log_filter = if enabled {
                                LogFilterLevel::All
                            } else {
                                LogFilterLevel::Info
                            };
                            self.persist_and_sync();
                        }
                        SettingsAction::OpenConfigDir => {
                            let dir = app_data_dir();
                            let _ = std::fs::create_dir_all(&dir);
                            #[cfg(windows)]
                            {
                                let _ = std::process::Command::new("explorer.exe")
                                    .arg(dir)
                                    .spawn();
                            }
                        }
                    }
                }
            }
        }
    }
}

impl eframe::App for ESurfingApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        if self.show_requested.swap(false, Ordering::SeqCst) {
            self.show_from_tray(ctx);
        }
        self.handle_tray_events(ctx);

        if ctx.input(|i| i.viewport().close_requested()) && !self.allow_exit {
            if self.settings.minimize_to_tray_on_close && self.tray.is_some() {
                ctx.send_viewport_cmd(ViewportCommand::CancelClose);
                self.hide_to_tray(ctx);
            } else {
                if let Some(tray) = self.tray.take() {
                    tray.mark_quit_handled();
                    tray.hide();
                    drop(tray);
                }
                self.engine.shutdown_with_timeout(Duration::from_secs(3));
            }
        }

        let snap = self.engine.snapshot();

        if let Some(tray) = self.tray.as_mut() {
            let kind = match snap.phase {
                DialerPhase::Online | DialerPhase::ExternalOnline => 2,
                DialerPhase::Probing | DialerPhase::Authenticating | DialerPhase::WaitingSms => 1,
                DialerPhase::ErrorBackoff => 3,
                _ => 0,
            };
            let tip = format!("ESurfingDialer - {}", snap.phase.display_title());
            tray.update_status(
                kind,
                snap.running,
                snap.phase == DialerPhase::Online,
                &tip,
            );
        }

        let repaint_ms = if self.window_hidden {
            1500
        } else if self.active_tab == Tab::Home
            && matches!(
                snap.phase,
                DialerPhase::Online
                    | DialerPhase::Probing
                    | DialerPhase::Authenticating
                    | DialerPhase::WaitingSms
            )
        {
            33
        } else if snap.diagnostic_probe.running || self.toast.is_some() {
            120
        } else {
            600
        };
        ctx.request_repaint_after(Duration::from_millis(repaint_ms));

        if self.window_hidden {
            return;
        }

        let prev_dark = self.last_applied_dark;
        let pal = apply_theme_if_needed(ctx, self.settings.theme_mode, &mut self.last_applied_dark);
        if prev_dark != self.last_applied_dark {
            self.window_chrome
                .sync_theme(pal.dark, (pal.border.r(), pal.border.g(), pal.border.b()));
        }
        let modal_open =
            self.editor.is_some() || self.show_history_modal || snap.pending_sms_verification;
        self.handle_shortcuts(ctx, modal_open);

        self.render_titlebar(ctx, pal, snap.phase);
        self.render_sidebar(ctx, pal, &snap);

        // Main content area: centered max width (960px) on ultrawide, single-scroll on Logs!
        let is_logs_tab = self.active_tab == Tab::Logs;
        CentralPanel::default()
            .frame(Frame::NONE.fill(pal.bg).inner_margin(Margin::symmetric(22, 14)))
            .show(ctx, |ui| {
                if is_logs_tab {
                    self.render_active_page(ui, ctx, pal, &snap);
                } else {
                    ScrollArea::vertical()
                        .id_salt(("main_page_scroll", self.active_tab))
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            let avail = ui.available_width();
                            let content_w = avail.min(960.0);
                            let side_pad = ((avail - content_w) * 0.5).max(0.0);
                            ui.horizontal_top(|ui| {
                                ui.spacing_mut().item_spacing.x = 0.0;
                                if side_pad > 0.0 {
                                    ui.add_space(side_pad);
                                }
                                ui.allocate_ui_with_layout(
                                    vec2(content_w, 0.0),
                                    Layout::top_down(Align::LEFT),
                                    |ui| {
                                        ui.set_max_width(content_w);
                                        self.render_active_page(ui, ctx, pal, &snap);
                                        ui.add_space(12.0);
                                    },
                                );
                            });
                        });
                }
            });

        // Fallback crisp border only when DWM rounded corners aren't active and window isn't maximized
        let is_maximized = ctx.input(|i| i.viewport().maximized.unwrap_or(false));
        if !self.window_chrome.has_dwm_rounded_border() && !is_maximized {
            let outer = ctx.screen_rect();
            ctx.layer_painter(egui::LayerId::new(Order::Foreground, Id::new("win_border")))
                .rect_stroke(
                    outer,
                    CornerRadius::ZERO,
                    Stroke::new(1.0_f32, pal.border),
                    egui::StrokeKind::Inside,
                );
        }

        self.render_resize_handles(ctx);

        // Modals
        if let Some(mut editor) = self.editor.take() {
            match render_account_editor(ctx, &mut editor, snap.mac.as_deref(), pal) {
                EditorOutcome::Open => self.editor = Some(editor),
                EditorOutcome::Cancel => {}
                EditorOutcome::Save(saved) => {
                    let is_active = self.settings.active_account_id == saved.id
                        || self.settings.active_account_id.is_empty();
                    if let Some(existing) = self
                        .settings
                        .accounts
                        .iter_mut()
                        .find(|a| a.id == saved.id)
                    {
                        *existing = saved;
                    } else {
                        let new_id = saved.id.clone();
                        self.settings.accounts.push(saved);
                        if self.settings.active_account_id.is_empty() {
                            self.settings.active_account_id = new_id;
                        }
                    }
                    self.persist_and_sync();
                    let hint = if is_active && snap.running {
                        "账号已保存，如需切换生效请点击重新认证"
                    } else {
                        "账号已加密保存"
                    };
                    self.show_toast(hint, ToastKind::Success);
                }
            }
        }

        if snap.pending_sms_verification {
            self.render_sms_modal(ctx, pal);
        } else if !self.sms_input.is_empty() || self.sms_error.is_some() {
            self.sms_input.clear();
            self.sms_error = None;
        }

        if self.show_history_modal {
            self.render_history_modal(ctx, &snap.heartbeat_history, pal);
        }

        self.render_floating_toast(ctx, pal);
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.engine.shutdown_with_timeout(Duration::from_secs(3));
    }
}
