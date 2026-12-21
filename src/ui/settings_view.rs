use egui::{vec2, Align, Color32, Layout, Margin, RichText, TextEdit, Ui};

use crate::core::protocol::constants;
use crate::data::settings::{AppSettings, ThemeMode};
use crate::data::storage::app_data_dir;
use crate::ui::theme::{
    card, hairline, page_header, semibold, split_row, status_badge, Palette,
};
use crate::ui::widgets::{
    pill_button, preference_row, segmented_control, toggle_switch, IconKind,
};

pub struct SettingsDraft {
    pub user_agent: String,
    pub legacy_user_agent: String,
    pub captive_url: String,
    pub allowed_ssids_csv: String,
    pub error_msg: Option<String>,
}

impl SettingsDraft {
    pub fn from_settings(s: &AppSettings) -> Self {
        Self {
            user_agent: s.user_agent.clone(),
            legacy_user_agent: s.legacy_user_agent.clone(),
            captive_url: s.captive_url.clone(),
            allowed_ssids_csv: s.allowed_ssids_csv.clone(),
            error_msg: None,
        }
    }

    pub fn is_dirty(&self, s: &AppSettings) -> bool {
        self.user_agent != s.user_agent
            || self.legacy_user_agent != s.legacy_user_agent
            || self.captive_url != s.captive_url
            || self.allowed_ssids_csv != s.allowed_ssids_csv
    }

    pub fn apply_to(&mut self, s: &mut AppSettings) -> bool {
        let captive = self.captive_url.trim();
        if !captive.is_empty() && !captive.starts_with("http://") && !captive.starts_with("https://")
        {
            self.error_msg = Some("204 探测地址必须以 http:// 或 https:// 开头".into());
            return false;
        }
        self.error_msg = None;
        s.user_agent = self.user_agent.trim().to_string();
        s.legacy_user_agent = self.legacy_user_agent.trim().to_string();
        s.captive_url = captive.to_string();
        s.allowed_ssids_csv = self.allowed_ssids_csv.trim().to_string();
        true
    }

    pub fn reset_protocol_defaults(&mut self) {
        self.user_agent = constants::DEFAULT_USER_AGENT.to_string();
        self.legacy_user_agent = constants::DEFAULT_LEGACY_USER_AGENT.to_string();
        self.captive_url = constants::DEFAULT_CAPTIVE_URL.to_string();
        self.error_msg = None;
    }
}

pub enum SettingsAction {
    Changed,
    AutostartChanged(bool),
    DebugLogChanged(bool),
    OpenConfigDir,
}

pub fn render_settings(
    ui: &mut Ui,
    settings: &mut AppSettings,
    draft: &mut SettingsDraft,
    current_ssid: Option<&str>,
    pal: Palette,
) -> Option<SettingsAction> {
    let mut action = None;
    let mut immediate_changed = false;

    page_header(
        ui,
        "设置",
        "外观偏好、系统启动集成与 CCTP 协议参数",
        pal,
        80.0,
        |_ui| {},
    );

    // Group 1: Appearance & System Integration
    card(pal).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.label(semibold("外观与系统集成", 14.5, pal.text));
        ui.add_space(12.0);

        preference_row(
            ui,
            if pal.dark { IconKind::Moon } else { IconKind::Sun },
            pal.primary,
            "外观主题",
            "选择浅色、深色或跟随系统",
            pal,
            160.0,
            |ui| {
                if segmented_control(
                    ui,
                    &mut settings.theme_mode,
                    &[
                        (ThemeMode::System, "系统"),
                        (ThemeMode::Light, "浅色"),
                        (ThemeMode::Dark, "深色"),
                    ],
                    pal,
                ) {
                    immediate_changed = true;
                }
            },
        );
        ui.add_space(10.0);
        hairline(ui, pal);
        ui.add_space(10.0);

        preference_row(
            ui,
            IconKind::Minimize,
            pal.online,
            "关闭窗口时最小化到托盘",
            "点击右上角关闭按钮后保持后台心跳保活",
            pal,
            52.0,
            |ui| {
                if toggle_switch(ui, &mut settings.minimize_to_tray_on_close, pal).changed() {
                    immediate_changed = true;
                }
            },
        );
        ui.add_space(10.0);
        hairline(ui, pal);
        ui.add_space(10.0);

        preference_row(
            ui,
            IconKind::Bolt,
            pal.warn,
            "启动时自动连接",
            "程序打开且已配置账号时自动开始认证",
            pal,
            52.0,
            |ui| {
                if toggle_switch(ui, &mut settings.auto_connect_on_launch, pal).changed() {
                    immediate_changed = true;
                }
            },
        );
        ui.add_space(10.0);
        hairline(ui, pal);
        ui.add_space(10.0);

        preference_row(
            ui,
            IconKind::Shield,
            pal.primary,
            "开机自启动",
            "登录 Windows 后静默启动并驻留系统托盘",
            pal,
            52.0,
            |ui| {
                if toggle_switch(ui, &mut settings.auto_start_on_boot, pal).changed() {
                    action = Some(SettingsAction::AutostartChanged(settings.auto_start_on_boot));
                }
            },
        );
        ui.add_space(10.0);
        hairline(ui, pal);
        ui.add_space(10.0);

        preference_row(
            ui,
            IconKind::Pulse,
            pal.online,
            "系统通知提醒",
            "被踢下线、自动重连恢复或需要短信验证码时发送系统通知",
            pal,
            52.0,
            |ui| {
                if toggle_switch(ui, &mut settings.notifications_enabled, pal).changed() {
                    immediate_changed = true;
                }
            },
        );
    });

    ui.add_space(14.0);

    // Group 2: Protocol & Network
    let dirty = draft.is_dirty(settings);
    card(pal).show(ui, |ui| {
        ui.set_width(ui.available_width());
        split_row(
            ui,
            12.0,
            116.0,
            |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.label(semibold("网络与协议参数", 14.5, pal.text));
                    if dirty {
                        status_badge(ui, "有未保存修改", pal.warn);
                    }
                });
            },
            |ui| {
                if pill_button(
                    ui,
                    "恢复默认参数",
                    None,
                    pal.card_alt,
                    pal.card_hover,
                    pal.text_secondary,
                    Some(pal.border),
                    vec2(104.0, 26.0),
                )
                .clicked()
                {
                    draft.reset_protocol_defaults();
                }
            },
        );
        ui.add_space(12.0);

        preference_row(
            ui,
            IconKind::Refresh,
            pal.online,
            "IP 变更自动重连",
            "检测到本地 IPv4 变化时自动重新发起 CCTP 认证",
            pal,
            52.0,
            |ui| {
                if toggle_switch(ui, &mut settings.reauth_on_ip_change, pal).changed() {
                    immediate_changed = true;
                }
            },
        );
        ui.add_space(10.0);
        hairline(ui, pal);
        ui.add_space(10.0);

        preference_row(
            ui,
            IconKind::Wifi,
            pal.primary,
            "Wi-Fi SSID 白名单",
            "仅在指定的校园网 Wi-Fi 下自动触发认证",
            pal,
            52.0,
            |ui| {
                if toggle_switch(ui, &mut settings.ssid_filter_enabled, pal).changed() {
                    immediate_changed = true;
                }
            },
        );
        if settings.ssid_filter_enabled {
            ui.add_space(8.0);
            let ssid_to_add = current_ssid.map(str::trim).filter(|s| !s.is_empty());
            if let Some(ssid) = ssid_to_add {
                let already_in = draft
                    .allowed_ssids_csv
                    .split([',', '，', ';', '\n'])
                    .any(|s| s.trim().eq_ignore_ascii_case(ssid));
                let mut add_current_ssid = false;
                split_row(
                    ui,
                    8.0,
                    136.0,
                    |ui| {
                        ui.add(
                            TextEdit::singleline(&mut draft.allowed_ssids_csv)
                                .hint_text("多个 SSID 用逗号分隔，如：WYU-Student, ChinaNet-Campus")
                                .margin(Margin::symmetric(8, 5))
                                .desired_width(ui.available_width()),
                        );
                    },
                    |ui| {
                        ui.add_enabled_ui(!already_in, |ui| {
                            if pill_button(
                                ui,
                                if already_in {
                                    "已含当前 Wi-Fi"
                                } else {
                                    "+ 添加当前 Wi-Fi"
                                },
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
                                vec2(128.0, 28.0),
                            )
                            .clicked()
                            {
                                add_current_ssid = true;
                            }
                        });
                    },
                );
                if add_current_ssid {
                    let trimmed = draft.allowed_ssids_csv.trim();
                    if trimmed.is_empty() {
                        draft.allowed_ssids_csv = ssid.to_string();
                    } else {
                        let sep = if trimmed.ends_with(',') || trimmed.ends_with('，') {
                            " "
                        } else {
                            ", "
                        };
                        draft.allowed_ssids_csv = format!("{trimmed}{sep}{ssid}");
                    }
                }
            } else {
                ui.add(
                    TextEdit::singleline(&mut draft.allowed_ssids_csv)
                        .hint_text("多个 SSID 用逗号分隔，如：WYU-Student, ChinaNet-Campus")
                        .margin(Margin::symmetric(8, 5))
                        .desired_width(ui.available_width()),
                );
            }
        }

        ui.add_space(12.0);
        hairline(ui, pal);
        ui.add_space(12.0);

        let field_w = (ui.available_width() * 0.62).clamp(180.0, 380.0);
        split_row(
            ui,
            12.0,
            field_w,
            |ui| {
                ui.allocate_ui_with_layout(
                    vec2(ui.available_width(), 28.0),
                    Layout::left_to_right(Align::Center),
                    |ui| {
                        ui.label(RichText::new("User-Agent").size(13.0).color(pal.text_secondary));
                    },
                );
            },
            |ui| {
                ui.add(
                    TextEdit::singleline(&mut draft.user_agent)
                        .margin(Margin::symmetric(8, 5))
                        .desired_width(ui.available_width()),
                );
            },
        );
        ui.add_space(8.0);
        split_row(
            ui,
            12.0,
            field_w,
            |ui| {
                ui.allocate_ui_with_layout(
                    vec2(ui.available_width(), 28.0),
                    Layout::left_to_right(Align::Center),
                    |ui| {
                        ui.label(RichText::new("回退 UA").size(13.0).color(pal.text_secondary));
                    },
                );
            },
            |ui| {
                ui.add(
                    TextEdit::singleline(&mut draft.legacy_user_agent)
                        .margin(Margin::symmetric(8, 5))
                        .desired_width(ui.available_width()),
                );
            },
        );
        ui.add_space(8.0);
        split_row(
            ui,
            12.0,
            field_w,
            |ui| {
                ui.allocate_ui_with_layout(
                    vec2(ui.available_width(), 28.0),
                    Layout::left_to_right(Align::Center),
                    |ui| {
                        ui.label(RichText::new("204 探测地址").size(13.0).color(pal.text_secondary));
                    },
                );
            },
            |ui| {
                ui.add(
                    TextEdit::singleline(&mut draft.captive_url)
                        .margin(Margin::symmetric(8, 5))
                        .desired_width(ui.available_width()),
                );
            },
        );

        if let Some(ref err) = draft.error_msg {
            ui.add_space(6.0);
            ui.label(RichText::new(err).color(pal.error).size(12.0));
        }

        if dirty {
            ui.add_space(12.0);
            ui.horizontal(|ui| {
                if pill_button(
                    ui,
                    "保存修改",
                    None,
                    pal.primary,
                    pal.primary_hover,
                    Color32::WHITE,
                    None,
                    vec2(92.0, 32.0),
                )
                .clicked()
                    && draft.apply_to(settings)
                {
                    action = Some(SettingsAction::Changed);
                }
                if pill_button(
                    ui,
                    "还原",
                    None,
                    pal.card_alt,
                    pal.card_hover,
                    pal.text,
                    Some(pal.border),
                    vec2(68.0, 32.0),
                )
                .clicked()
                {
                    *draft = SettingsDraft::from_settings(settings);
                }
            });
        }
    });

    ui.add_space(14.0);

    // Group 3: Advanced & About
    card(pal).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.label(semibold("高级与关于", 14.5, pal.text));
        ui.add_space(12.0);

        preference_row(
            ui,
            IconKind::Logs,
            pal.warn,
            "调试日志",
            "记录 HTTP 请求摘要与详细诊断事件（自动脱敏）",
            pal,
            52.0,
            |ui| {
                if toggle_switch(ui, &mut settings.debug_logging, pal).changed() {
                    action = Some(SettingsAction::DebugLogChanged(settings.debug_logging));
                }
            },
        );
        ui.add_space(10.0);
        hairline(ui, pal);
        ui.add_space(10.0);

        let dir_str = app_data_dir().display().to_string();
        preference_row(
            ui,
            IconKind::Folder,
            pal.primary,
            "本地数据目录",
            &dir_str,
            pal,
            96.0,
            |ui| {
                if pill_button(
                    ui,
                    "打开目录",
                    None,
                    pal.card_alt,
                    pal.card_hover,
                    pal.text,
                    Some(pal.border),
                    vec2(84.0, 28.0),
                )
                .clicked()
                {
                    action = Some(SettingsAction::OpenConfigDir);
                }
            },
        );
        ui.add_space(10.0);
        hairline(ui, pal);
        ui.add_space(10.0);

        preference_row(
            ui,
            IconKind::Key,
            pal.muted,
            "ESurfingDialer Windows",
            "纯 Rust (eframe / egui)  ·  零 WebView2 依赖  ·  MIT License",
            pal,
            68.0,
            |ui| {
                status_badge(ui, "v1.0.0", pal.muted);
            },
        );
    });

    if immediate_changed && action.is_none() {
        action = Some(SettingsAction::Changed);
    }

    action
}
