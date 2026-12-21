use serde::{Deserialize, Serialize};

use crate::core::engine::config::DialerConfig;
use crate::core::protocol::constants;

pub use esurfing_core::models::account::{AccountProfile, WUYI_PORTAL_URL};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ThemeMode {
    System,
    Light,
    Dark,
}

impl ThemeMode {
    #[allow(dead_code)]
    pub fn label(self) -> &'static str {
        match self {
            ThemeMode::System => "跟随系统",
            ThemeMode::Light => "浅色模式",
            ThemeMode::Dark => "深色模式",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AppSettings {
    pub accounts: Vec<AccountProfile>,
    pub active_account_id: String,
    pub user_agent: String,
    pub legacy_user_agent: String,
    pub captive_url: String,
    pub preferred_adapter: String,
    pub ssid_filter_enabled: bool,
    pub allowed_ssids_csv: String,
    pub reauth_on_ip_change: bool,
    pub auto_connect_on_launch: bool,
    pub auto_start_on_boot: bool,
    pub minimize_to_tray_on_close: bool,
    pub start_minimized: bool,
    pub notifications_enabled: bool,
    pub debug_logging: bool,
    pub theme_mode: ThemeMode,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            accounts: Vec::new(),
            active_account_id: String::new(),
            user_agent: constants::DEFAULT_USER_AGENT.to_string(),
            legacy_user_agent: constants::DEFAULT_LEGACY_USER_AGENT.to_string(),
            captive_url: constants::DEFAULT_CAPTIVE_URL.to_string(),
            preferred_adapter: String::new(),
            ssid_filter_enabled: false,
            allowed_ssids_csv: String::new(),
            reauth_on_ip_change: true,
            auto_connect_on_launch: false,
            auto_start_on_boot: false,
            minimize_to_tray_on_close: true,
            start_minimized: false,
            notifications_enabled: true,
            debug_logging: false,
            theme_mode: ThemeMode::System,
        }
    }
}

impl AppSettings {
    pub fn active_account(&self) -> Option<&AccountProfile> {
        self.accounts
            .iter()
            .find(|a| a.id == self.active_account_id)
            .or_else(|| self.accounts.first())
    }

    pub fn to_dialer_config(&self) -> DialerConfig {
        let acc = self.active_account();
        let allowed_ssids = self
            .allowed_ssids_csv
            .split([',', '，', ';', '；', '\n'])
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect();

        DialerConfig {
            account_label: acc.map(|a| a.label.clone()).unwrap_or_default(),
            user: acc.map(|a| a.user.clone()).unwrap_or_default(),
            password: acc.map(|a| a.password.clone()).unwrap_or_default(),
            sms_code: acc.map(|a| a.sms_code.clone()).unwrap_or_default(),
            portal_url: acc.map(|a| a.portal_url.clone()).unwrap_or_default(),
            portal_auto_login: acc.map(|a| a.portal_auto_login).unwrap_or(false),
            portal_user: acc.map(|a| a.portal_user.clone()).unwrap_or_default(),
            portal_password: acc.map(|a| a.portal_password.clone()).unwrap_or_default(),
            portal_mac: acc.map(|a| a.portal_mac.clone()).unwrap_or_default(),
            user_agent: if self.user_agent.trim().is_empty() {
                constants::DEFAULT_USER_AGENT.to_string()
            } else {
                self.user_agent.clone()
            },
            legacy_user_agent: if self.legacy_user_agent.trim().is_empty() {
                constants::DEFAULT_LEGACY_USER_AGENT.to_string()
            } else {
                self.legacy_user_agent.clone()
            },
            captive_url: if self.captive_url.trim().is_empty() {
                constants::DEFAULT_CAPTIVE_URL.to_string()
            } else {
                self.captive_url.clone()
            },
            preferred_adapter: self.preferred_adapter.clone(),
            ssid_filter_enabled: self.ssid_filter_enabled,
            allowed_ssids,
            reauth_on_ip_change: self.reauth_on_ip_change,
            notifications_enabled: self.notifications_enabled,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ssid_whitelist_handles_mixed_delimiters_and_notifications_default_true() {
        let mut s = AppSettings::default();
        assert!(s.notifications_enabled);
        s.allowed_ssids_csv = "WYU-Student，ChinaNet-Campus；Dorm_5G, Lab".to_string();
        let cfg = s.to_dialer_config();
        assert_eq!(cfg.allowed_ssids.len(), 4);
        assert!(cfg.allowed_ssids.contains("WYU-Student"));
        assert!(cfg.allowed_ssids.contains("ChinaNet-Campus"));
        assert!(cfg.allowed_ssids.contains("Dorm_5G"));
        assert!(cfg.allowed_ssids.contains("Lab"));
        assert!(cfg.notifications_enabled);
    }
}
