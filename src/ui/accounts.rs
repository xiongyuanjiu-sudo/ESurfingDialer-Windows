use egui::{
    vec2, Align, Color32, CornerRadius, Id, Key, Label, Layout, Margin, Modal, RichText,
    ScrollArea, Sense, Stroke, TextEdit, Ui,
};

use crate::data::settings::{AccountProfile, AppSettings, WUYI_PORTAL_URL};
use crate::ui::theme::{
    card, modal_frame, page_header, semibold, split_row, status_badge, Palette,
};
use crate::ui::widgets::{icon_button, paint_icon, pill_button, toggle_switch, IconKind};

pub enum AccountsAction {
    SettingsChanged,
    SwitchAccount(String),
    StartEdit(AccountProfile),
}

pub struct AccountEditorState {
    pub draft: AccountProfile,
    pub show_password: bool,
    pub show_portal_password: bool,
    pub error_msg: Option<String>,
    pub is_new: bool,
}

impl AccountEditorState {
    pub fn new(profile: AccountProfile, is_new: bool) -> Self {
        Self {
            draft: profile,
            show_password: false,
            show_portal_password: false,
            error_msg: None,
            is_new,
        }
    }
}

pub fn render_accounts(
    ui: &mut Ui,
    settings: &mut AppSettings,
    confirm_delete_id: &mut Option<String>,
    pal: Palette,
) -> Option<AccountsAction> {
    let mut action = None;

    page_header(
        ui,
        "账号管理",
        "DPAPI 本地加密保存 · 支持纯天翼与五邑大学 H3C Portal",
        pal,
        246.0,
        |ui| {
            ui.horizontal(|ui| {
                if pill_button(
                    ui,
                    "纯天翼账号",
                    Some(IconKind::Plus),
                    pal.primary,
                    pal.primary_hover,
                    Color32::WHITE,
                    None,
                    vec2(114.0, 34.0),
                )
                .clicked()
                {
                    action = Some(AccountsAction::StartEdit(AccountProfile::generic_preset()));
                }
                if pill_button(
                    ui,
                    "五邑预设",
                    Some(IconKind::Plus),
                    pal.card,
                    pal.card_hover,
                    pal.text,
                    Some(pal.border),
                    vec2(96.0, 34.0),
                )
                .clicked()
                {
                    action = Some(AccountsAction::StartEdit(
                        AccountProfile::wuyi_university_preset(),
                    ));
                }
            });
        },
    );

    if settings.accounts.is_empty() {
        card(pal).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.vertical_centered(|ui| {
                ui.add_space(36.0);
                let (ir, _) = ui.allocate_exact_size(vec2(52.0, 52.0), Sense::hover());
                ui.painter()
                    .rect_filled(ir, CornerRadius::same(16), pal.primary_soft);
                paint_icon(ui.painter(), ir.center(), 24.0, IconKind::Accounts, pal.primary);
                ui.add_space(12.0);
                ui.label(semibold("尚未添加任何账号", 15.5, pal.text));
                ui.add_space(6.0);
                ui.label(
                    RichText::new("点击下方按钮或右上角即可开始配置校园网账号")
                        .size(12.5)
                        .color(pal.muted),
                );
                ui.add_space(16.0);
                ui.horizontal(|ui| {
                    let row_w = 136.0 + 10.0 + 124.0;
                    let pad = ((ui.available_width() - row_w) * 0.5).max(0.0);
                    ui.add_space(pad);
                    if pill_button(
                        ui,
                        "添加纯天翼账号",
                        Some(IconKind::Plus),
                        pal.primary,
                        pal.primary_hover,
                        Color32::WHITE,
                        None,
                        vec2(136.0, 34.0),
                    )
                    .clicked()
                    {
                        action = Some(AccountsAction::StartEdit(AccountProfile::generic_preset()));
                    }
                    ui.add_space(2.0);
                    if pill_button(
                        ui,
                        "使用五邑预设",
                        Some(IconKind::Plus),
                        pal.card_alt,
                        pal.card_hover,
                        pal.text,
                        Some(pal.border),
                        vec2(124.0, 34.0),
                    )
                    .clicked()
                    {
                        action = Some(AccountsAction::StartEdit(
                            AccountProfile::wuyi_university_preset(),
                        ));
                    }
                });
                ui.add_space(32.0);
            });
        });
        return action;
    }

    let mut set_active_id: Option<String> = None;
    let mut delete_id: Option<String> = None;
    let active_id = settings
        .active_account()
        .map(|a| a.id.clone())
        .unwrap_or_default();

    for acc in &settings.accounts {
        let is_active = acc.id == active_id;
        let is_confirming_delete = confirm_delete_id.as_deref() == Some(acc.id.as_str());

        let frame = card(pal).stroke(Stroke::new(
            if is_active { 1.4_f32 } else { 1.0_f32 },
            if is_active { pal.online } else { pal.border },
        ));
        frame.show(ui, |ui| {
            ui.set_width(ui.available_width());
            let actions_w = if is_confirming_delete {
                148.0
            } else if is_active {
                76.0
            } else {
                154.0
            };

            split_row(
                ui,
                14.0,
                actions_w,
                |ui| {
                    let total = ui.available_width();
                    let icon_box = 42.0_f32;
                    let gap = 12.0_f32;
                    let text_w = (total - icon_box - gap).max(80.0);
                    let old_sx = ui.spacing().item_spacing.x;
                    let bg = if is_active {
                        pal.online_soft
                    } else {
                        pal.primary_soft
                    };
                    let fg = if is_active { pal.online } else { pal.primary };

                    let resp = ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 0.0;
                        ui.add_space(icon_box + gap);
                        ui.allocate_ui_with_layout(
                            vec2(text_w, 0.0),
                            Layout::top_down(Align::LEFT),
                            |ui| {
                                ui.set_max_width(text_w);
                                ui.spacing_mut().item_spacing.x = old_sx;
                                ui.horizontal_wrapped(|ui| {
                                    let title = if acc.label.trim().is_empty() {
                                        "未命名账号"
                                    } else {
                                        &acc.label
                                    };
                                    ui.label(semibold(title, 14.5, pal.text));
                                    if is_active {
                                        status_badge(ui, "当前使用", pal.online);
                                    }
                                    status_badge(
                                        ui,
                                        if acc.portal_auto_login {
                                            "含 H3C Portal"
                                        } else {
                                            "纯天翼 CCTP"
                                        },
                                        if acc.portal_auto_login {
                                            pal.primary
                                        } else {
                                            pal.muted
                                        },
                                    );
                                });
                                ui.add_space(2.0);
                                let incomplete =
                                    acc.user.trim().is_empty() || acc.password.is_empty();
                                let user_display = if incomplete {
                                    "账密未填写完整".to_string()
                                } else {
                                    format!("账号：{}", mask_account(&acc.user))
                                };
                                ui.label(
                                    RichText::new(user_display).size(12.5).color(
                                        if incomplete { pal.warn } else { pal.muted },
                                    ),
                                );
                                if acc.portal_auto_login && !acc.portal_url.trim().is_empty() {
                                    ui.add(
                                        Label::new(
                                            RichText::new(format!("Portal: {}", acc.portal_url))
                                                .size(11.5)
                                                .color(pal.muted)
                                                .monospace(),
                                        )
                                        .wrap(),
                                    );
                                }
                            },
                        );
                    });
                    let ar = egui::Rect::from_center_size(
                        egui::pos2(
                            resp.response.rect.left() + icon_box * 0.5,
                            resp.response.rect.center().y,
                        ),
                        vec2(icon_box, icon_box),
                    );
                    ui.painter()
                        .rect_filled(ar, CornerRadius::same(12), bg);
                    paint_icon(
                        ui.painter(),
                        ar.center(),
                        20.0,
                        if acc.portal_auto_login {
                            IconKind::Shield
                        } else {
                            IconKind::Wifi
                        },
                        fg,
                    );
                },
                |ui| {
                    if is_confirming_delete {
                        if pill_button(
                            ui,
                            "确认删除",
                            None,
                            pal.error,
                            Color32::from_rgb(239, 68, 68),
                            Color32::WHITE,
                            None,
                            vec2(74.0, 28.0),
                        )
                        .clicked()
                        {
                            delete_id = Some(acc.id.clone());
                            *confirm_delete_id = None;
                        }
                        if ui.small_button("取消").clicked() {
                            *confirm_delete_id = None;
                        }
                    } else {
                        if !is_active
                            && pill_button(
                                ui,
                                "使用",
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
                                vec2(56.0, 28.0),
                            )
                            .clicked()
                        {
                            *confirm_delete_id = None;
                            set_active_id = Some(acc.id.clone());
                        }
                        if icon_button(
                            ui,
                            IconKind::Edit,
                            30.0,
                            pal.text_secondary,
                            pal.card_hover,
                            "编辑账号",
                        )
                        .clicked()
                        {
                            *confirm_delete_id = None;
                            action = Some(AccountsAction::StartEdit(acc.clone()));
                        }
                        if icon_button(
                            ui,
                            IconKind::Trash,
                            30.0,
                            pal.error,
                            pal.error_soft,
                            "删除账号",
                        )
                        .clicked()
                        {
                            *confirm_delete_id = Some(acc.id.clone());
                        }
                    }
                },
            );
        });
        ui.add_space(10.0);
    }

    if let Some(id) = set_active_id {
        settings.active_account_id = id.clone();
        action = Some(AccountsAction::SwitchAccount(id));
    }
    if let Some(id) = delete_id {
        settings.accounts.retain(|a| a.id != id);
        if settings.active_account_id == id {
            settings.active_account_id = settings
                .accounts
                .first()
                .map(|a| a.id.clone())
                .unwrap_or_default();
        }
        action = Some(AccountsAction::SettingsChanged);
    }

    action
}

pub enum EditorOutcome {
    Open,
    Save(AccountProfile),
    Cancel,
}

pub fn render_account_editor(
    ctx: &egui::Context,
    editor: &mut AccountEditorState,
    detected_mac: Option<&str>,
    pal: Palette,
) -> EditorOutcome {
    let mut outcome = EditorOutcome::Open;
    let max_w = (ctx.screen_rect().width() - 60.0).clamp(360.0, 480.0);
    let max_h = (ctx.screen_rect().height() - 80.0).clamp(280.0, 540.0);
    let input_w = (max_w - 134.0).max(180.0);

    let modal_resp = Modal::new(Id::new("account_editor_modal"))
        .frame(modal_frame(pal))
        .show(ctx, |ui| {
            ui.set_width(max_w);
            ui.set_max_height(max_h);

            ui.label(semibold(
                if editor.is_new { "新增账号" } else { "编辑账号" },
                17.0,
                pal.text,
            ));
            ui.add_space(10.0);
            ui.separator();
            ui.add_space(10.0);

            ScrollArea::vertical()
                .max_height((max_h - 118.0).max(150.0))
                .show(ui, |ui| {
                    egui::Grid::new("acc_editor_grid_v3")
                        .num_columns(2)
                        .spacing([14.0, 10.0])
                        .show(ui, |ui| {
                            ui.label(RichText::new("备注名称").color(pal.text_secondary));
                            ui.add(
                                TextEdit::singleline(&mut editor.draft.label)
                                    .hint_text("例如：天翼校园网")
                                    .margin(Margin::symmetric(8, 5))
                                    .desired_width(input_w),
                            );
                            ui.end_row();

                            ui.label(RichText::new("天翼账号 *").color(pal.text_secondary));
                            let user_resp = ui.add(
                                TextEdit::singleline(&mut editor.draft.user)
                                    .hint_text("必填")
                                    .margin(Margin::symmetric(8, 5))
                                    .desired_width(input_w),
                            );
                            if editor.is_new
                                && editor.draft.user.is_empty()
                                && !ui.ctx().memory(|m| m.focused().is_some())
                            {
                                user_resp.request_focus();
                            }
                            ui.end_row();

                            ui.label(RichText::new("天翼密码 *").color(pal.text_secondary));
                            ui.horizontal(|ui| {
                                ui.add(
                                    TextEdit::singleline(&mut editor.draft.password)
                                        .password(!editor.show_password)
                                        .hint_text("必填")
                                        .margin(Margin::symmetric(8, 5))
                                        .desired_width((input_w - 36.0).max(140.0)),
                                );
                                if icon_button(
                                    ui,
                                    if editor.show_password {
                                        IconKind::EyeOff
                                    } else {
                                        IconKind::Eye
                                    },
                                    28.0,
                                    pal.muted,
                                    pal.card_hover,
                                    "显示 / 隐藏密码",
                                )
                                .clicked()
                                {
                                    editor.show_password = !editor.show_password;
                                }
                            });
                            ui.end_row();

                            ui.label(RichText::new("预置短信码").color(pal.text_secondary));
                            ui.add(
                                TextEdit::singleline(&mut editor.draft.sms_code)
                                    .hint_text("可选，留空按需弹窗输入")
                                    .margin(Margin::symmetric(8, 5))
                                    .desired_width(input_w),
                            );
                            ui.end_row();

                            ui.label(RichText::new("认证 MAC").color(pal.text_secondary));
                            let mac_opt = detected_mac.map(str::trim).filter(|m| !m.is_empty());
                            if let Some(mac) = mac_opt {
                                ui.horizontal(|ui| {
                                    ui.add(
                                        TextEdit::singleline(&mut editor.draft.portal_mac)
                                            .hint_text("留空自动读取网卡")
                                            .margin(Margin::symmetric(8, 5))
                                            .desired_width((input_w - 76.0).max(120.0)),
                                    );
                                    if ui.small_button("填入本机").clicked() {
                                        editor.draft.portal_mac = mac.to_string();
                                    }
                                });
                            } else {
                                ui.add(
                                    TextEdit::singleline(&mut editor.draft.portal_mac)
                                        .hint_text("可选，留空自动读取网卡")
                                        .margin(Margin::symmetric(8, 5))
                                        .desired_width(input_w),
                                );
                            }
                            ui.end_row();
                        });

                    ui.add_space(12.0);
                    ui.separator();
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        toggle_switch(ui, &mut editor.draft.portal_auto_login, pal);
                        ui.add(
                            Label::new(
                                RichText::new(
                                    "启用 H3C 网页 Portal 自动登录（目前仅适配五邑大学）",
                                )
                                .size(12.5)
                                .color(pal.text),
                            )
                            .wrap(),
                        );
                    });

                    if editor.draft.portal_auto_login {
                        ui.add_space(10.0);
                        egui::Grid::new("acc_portal_grid_v3")
                            .num_columns(2)
                            .spacing([14.0, 10.0])
                            .show(ui, |ui| {
                                ui.label(RichText::new("Portal 地址 *").color(pal.text_secondary));
                                ui.horizontal(|ui| {
                                    ui.add(
                                        TextEdit::singleline(&mut editor.draft.portal_url)
                                            .hint_text(WUYI_PORTAL_URL)
                                            .desired_width((input_w - 76.0).max(110.0)),
                                    );
                                    if ui.small_button("填入五邑").clicked() {
                                        editor.draft.portal_url = WUYI_PORTAL_URL.to_string();
                                    }
                                });
                                ui.end_row();

                                ui.label(RichText::new("Portal 账号").color(pal.text_secondary));
                                ui.add(
                                    TextEdit::singleline(&mut editor.draft.portal_user)
                                        .hint_text("留空则复用天翼账号")
                                        .desired_width(input_w),
                                );
                                ui.end_row();

                                ui.label(RichText::new("Portal 密码").color(pal.text_secondary));
                                ui.horizontal(|ui| {
                                    ui.add(
                                        TextEdit::singleline(&mut editor.draft.portal_password)
                                            .password(!editor.show_portal_password)
                                            .hint_text("留空则复用天翼密码")
                                            .desired_width((input_w - 36.0).max(140.0)),
                                    );
                                    if icon_button(
                                        ui,
                                        if editor.show_portal_password {
                                            IconKind::EyeOff
                                        } else {
                                            IconKind::Eye
                                        },
                                        28.0,
                                        pal.muted,
                                        pal.card_hover,
                                        "显示 / 隐藏密码",
                                    )
                                    .clicked()
                                    {
                                        editor.show_portal_password = !editor.show_portal_password;
                                    }
                                });
                                ui.end_row();
                            });
                    }
                });

            if let Some(ref err) = editor.error_msg {
                ui.add_space(6.0);
                ui.label(RichText::new(err).color(pal.error).size(12.5));
            }

            ui.add_space(14.0);
            ui.horizontal(|ui| {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let enter_pressed = ui.input(|i| i.key_pressed(Key::Enter));
                    if pill_button(
                        ui,
                        "保存",
                        None,
                        pal.primary,
                        pal.primary_hover,
                        Color32::WHITE,
                        None,
                        vec2(82.0, 34.0),
                    )
                    .clicked()
                        || enter_pressed
                    {
                        if let Some(msg) = validate_account(&editor.draft) {
                            editor.error_msg = Some(msg);
                        } else {
                            let mut saved = editor.draft.clone();
                            saved.label = saved.label.trim().to_string();
                            saved.user = saved.user.trim().to_string();
                            saved.portal_url = saved.portal_url.trim().to_string();
                            saved.portal_user = saved.portal_user.trim().to_string();
                            saved.portal_mac = saved.portal_mac.trim().to_string();
                            outcome = EditorOutcome::Save(saved);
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
                        vec2(74.0, 34.0),
                    )
                    .clicked()
                    {
                        outcome = EditorOutcome::Cancel;
                    }
                });
            });
        });

    if modal_resp.should_close() && matches!(outcome, EditorOutcome::Open) {
        outcome = EditorOutcome::Cancel;
    }

    outcome
}

fn validate_account(draft: &AccountProfile) -> Option<String> {
    if draft.user.trim().is_empty() {
        return Some("请输入天翼账号".into());
    }
    if draft.password.is_empty() {
        return Some("请输入天翼密码".into());
    }
    if draft.portal_auto_login {
        let u = draft.portal_url.trim();
        if u.is_empty() {
            return Some("启用网页 Portal 登录时必须填写 Portal 地址".into());
        }
        if !u.starts_with("http://") && !u.starts_with("https://") {
            return Some("Portal 地址必须以 http:// 或 https:// 开头".into());
        }
    }
    None
}

fn mask_account(u: &str) -> String {
    let chars: Vec<char> = u.chars().collect();
    if chars.len() <= 4 {
        u.to_string()
    } else {
        let head: String = chars[..3].iter().collect();
        let tail: String = chars[chars.len() - 2..].iter().collect();
        format!("{head}****{tail}")
    }
}
