use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::sync::Arc;
use std::time::Duration;

use tray_icon::menu::{Menu, MenuEvent, MenuId, MenuItem, PredefinedMenuItem};
use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrayAction {
    ToggleWindow,
    ToggleConnect,
    SendKeep,
    Reauth,
    Quit,
}

enum RawTrayEvent {
    Menu(MenuId),
    Click,
}

pub struct AppTray {
    tray: TrayIcon,
    rx: Receiver<RawTrayEvent>,
    id_show: MenuId,
    id_toggle: MenuId,
    item_toggle: MenuItem,
    id_keep: MenuId,
    item_keep: MenuItem,
    id_reauth: MenuId,
    item_reauth: MenuItem,
    id_quit: MenuId,
    quit_handled: Arc<AtomicBool>,
    last_state_kind: u8,
    last_tooltip: String,
    last_running: Option<bool>,
    last_keep_enabled: Option<bool>,
}

impl AppTray {
    pub fn new(
        ctx: egui::Context,
        on_quit_failsafe: Arc<dyn Fn() + Send + Sync + 'static>,
    ) -> Result<Self, String> {
        let menu = Menu::new();
        let item_show = MenuItem::new("显示 / 隐藏主窗口", true, None);
        let item_toggle = MenuItem::new("连接校园网", true, None);
        let item_keep = MenuItem::new("立即发送 KEEP", false, None);
        let item_reauth = MenuItem::new("重新探测并认证", false, None);
        let item_quit = MenuItem::new("退出程序", true, None);

        let id_show = item_show.id().clone();
        let id_toggle = item_toggle.id().clone();
        let id_keep = item_keep.id().clone();
        let id_reauth = item_reauth.id().clone();
        let id_quit = item_quit.id().clone();

        let _ = menu.append(&item_show);
        let _ = menu.append(&PredefinedMenuItem::separator());
        let _ = menu.append(&item_toggle);
        let _ = menu.append(&item_keep);
        let _ = menu.append(&item_reauth);
        let _ = menu.append(&PredefinedMenuItem::separator());
        let _ = menu.append(&item_quit);

        let quit_handled = Arc::new(AtomicBool::new(false));
        let quit_handled_cb = quit_handled.clone();
        let (tx, rx) = mpsc::channel();
        let tx_menu = tx.clone();
        let ctx_menu = ctx.clone();
        let quit_id_match = id_quit.clone();
        MenuEvent::set_event_handler(Some(move |ev: MenuEvent| {
            let is_quit = ev.id == quit_id_match;
            let _ = tx_menu.send(RawTrayEvent::Menu(ev.id));
            ctx_menu.request_repaint();
            if is_quit {
                // Failsafe: ONLY if the UI thread never picked up Quit within 600ms
                // (e.g. eframe stopped pumping frames while hidden via SW_HIDE),
                // gracefully shut down the engine and exit.
                let failsafe = on_quit_failsafe.clone();
                let handled = quit_handled_cb.clone();
                std::thread::spawn(move || {
                    std::thread::sleep(Duration::from_millis(600));
                    if !handled.load(Ordering::SeqCst) {
                        failsafe();
                        std::process::exit(0);
                    }
                });
            }
        }));

        TrayIconEvent::set_event_handler(Some(move |ev: TrayIconEvent| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = ev
            {
                let _ = tx.send(RawTrayEvent::Click);
                ctx.request_repaint();
            }
        }));

        let initial_tooltip = "ESurfingDialer - 已停止".to_string();
        let icon = build_tray_icon(0)?;
        let tray = TrayIconBuilder::new()
            .with_menu(Box::new(menu))
            .with_tooltip(&initial_tooltip)
            .with_icon(icon)
            .build()
            .map_err(|e| format!("创建系统托盘失败: {e}"))?;

        Ok(Self {
            tray,
            rx,
            id_show,
            id_toggle,
            item_toggle,
            id_keep,
            item_keep,
            id_reauth,
            item_reauth,
            id_quit,
            quit_handled,
            last_state_kind: 0,
            last_tooltip: initial_tooltip,
            last_running: Some(false),
            last_keep_enabled: Some(false),
        })
    }

    pub fn mark_quit_handled(&self) {
        self.quit_handled.store(true, Ordering::SeqCst);
    }

    pub fn hide(&self) {
        let _ = self.tray.set_visible(false);
    }

    pub fn poll_actions(&self) -> Vec<TrayAction> {
        let mut actions = Vec::new();
        while let Ok(ev) = self.rx.try_recv() {
            match ev {
                RawTrayEvent::Menu(id) => {
                    if id == self.id_show {
                        actions.push(TrayAction::ToggleWindow);
                    } else if id == self.id_toggle {
                        actions.push(TrayAction::ToggleConnect);
                    } else if id == self.id_keep {
                        actions.push(TrayAction::SendKeep);
                    } else if id == self.id_reauth {
                        actions.push(TrayAction::Reauth);
                    } else if id == self.id_quit {
                        actions.push(TrayAction::Quit);
                    }
                }
                RawTrayEvent::Click => {
                    actions.push(TrayAction::ToggleWindow);
                }
            }
        }
        actions
    }

    /// Updates tray icon, tooltip, and menu item labels/enabled states ONLY when changed.
    /// `state_kind`: 0 = default (blue), 1 = working (amber), 2 = online (emerald), 3 = error (red)
    pub fn update_status(
        &mut self,
        state_kind: u8,
        running: bool,
        keep_enabled: bool,
        tooltip: &str,
    ) {
        if tooltip != self.last_tooltip {
            let _ = self.tray.set_tooltip(Some(tooltip));
            self.last_tooltip.clear();
            self.last_tooltip.push_str(tooltip);
        }
        if self.last_running != Some(running) {
            self.item_toggle
                .set_text(if running { "断开校园网" } else { "连接校园网" });
            self.item_reauth.set_enabled(running);
            self.last_running = Some(running);
        }
        if self.last_keep_enabled != Some(keep_enabled) {
            self.item_keep.set_enabled(keep_enabled);
            self.last_keep_enabled = Some(keep_enabled);
        }
        if state_kind != self.last_state_kind {
            if let Ok(icon) = build_tray_icon(state_kind) {
                let _ = self.tray.set_icon(Some(icon));
                self.last_state_kind = state_kind;
            }
        }
    }
}

pub fn generate_icon_rgba(state_kind: u8, size: u32) -> Vec<u8> {
    let (bg_r, bg_g, bg_b) = match state_kind {
        2 => (16u8, 185u8, 129u8), // emerald online
        1 => (245u8, 158u8, 11u8), // amber working
        3 => (239u8, 68u8, 68u8),  // red error
        _ => (26u8, 115u8, 232u8), // blue default
    };

    let mut rgba = vec![0u8; (size * size * 4) as usize];
    let s = size as f32;
    let cx = s * 0.5;
    let cy = s * 0.5;
    let radius = s * 0.24;

    for y in 0..size {
        for x in 0..size {
            let fx = x as f32 + 0.5;
            let fy = y as f32 + 0.5;

            let qx = (fx - cx).abs() - (s * 0.46 - radius);
            let qy = (fy - cy).abs() - (s * 0.46 - radius);
            let outside = (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt()
                + qx.max(qy).min(0.0)
                - radius;
            if outside > 0.7 {
                continue;
            }
            let alpha = ((0.7 - outside).clamp(0.0, 1.0) * 255.0) as u8;

            let wx = fx - cx;
            let wy = fy - s * 0.68;
            let dist = (wx * wx + wy * wy).sqrt();
            let in_cone = wy <= -wx.abs() * 0.65;
            let dot = ((fx - cx).powi(2) + (fy - s * 0.67).powi(2)).sqrt() <= s * 0.075;
            let arc1 = in_cone && (dist - s * 0.24).abs() <= s * 0.055;
            let arc2 = in_cone && (dist - s * 0.42).abs() <= s * 0.055;

            let idx = ((y * size + x) * 4) as usize;
            if dot || arc1 || arc2 {
                rgba[idx] = 255;
                rgba[idx + 1] = 255;
                rgba[idx + 2] = 255;
                rgba[idx + 3] = alpha;
            } else {
                rgba[idx] = bg_r;
                rgba[idx + 1] = bg_g;
                rgba[idx + 2] = bg_b;
                rgba[idx + 3] = alpha;
            }
        }
    }
    rgba
}

fn build_tray_icon(state_kind: u8) -> Result<Icon, String> {
    let rgba = generate_icon_rgba(state_kind, 32);
    Icon::from_rgba(rgba, 32, 32).map_err(|e| format!("构造托盘图标失败: {e}"))
}
