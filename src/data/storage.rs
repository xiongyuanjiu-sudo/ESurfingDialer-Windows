use std::fs;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::core::engine::status::HeartbeatRecord;

use super::settings::AppSettings;

pub const MAX_HISTORY: usize = 120;
pub const MAX_SESSION_AGE_MS: i64 = 12 * 60 * 60 * 1000; // 12 hours

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct PersistedSession {
    pub active: bool,
    #[serde(default)]
    pub account_hash: String,
    pub client_id: String,
    pub algo_id: String,
    pub is_dynamic: bool,
    pub mac: String,
    pub host_name: String,
    pub user_agent: String,
    pub ticket: String,
    pub user_ip: String,
    pub ac_ip: String,
    pub school_id: String,
    pub domain: String,
    pub area: String,
    pub keep_url: String,
    pub term_url: String,
    pub keep_retry_sec: u32,
    pub last_keep_at_ms: i64,
    pub connected_since_ms: i64,
    pub keep_success_count: u32,
    pub wifi_ssid: String,
    pub adapter_name: String,
    pub saved_at_ms: i64,
    pub heartbeat_history: Vec<HeartbeatRecord>,
}

pub fn app_data_dir() -> PathBuf {
    if let Ok(appdata) = std::env::var("APPDATA") {
        PathBuf::from(appdata).join("ESurfingDialer")
    } else if let Ok(profile) = std::env::var("USERPROFILE") {
        PathBuf::from(profile).join(".esurfing-dialer")
    } else {
        PathBuf::from(".")
    }
}

fn settings_path() -> PathBuf {
    app_data_dir().join("settings.dat")
}

fn session_path() -> PathBuf {
    app_data_dir().join("session.dat")
}

pub fn load_settings() -> AppSettings {
    let path = settings_path();
    let Ok(bytes) = fs::read(&path) else {
        return AppSettings::default();
    };
    let Ok(plain) = dpapi_unprotect(&bytes) else {
        return AppSettings::default();
    };
    serde_json::from_slice(&plain).unwrap_or_default()
}

pub fn save_settings(settings: &AppSettings) -> Result<(), String> {
    let dir = app_data_dir();
    fs::create_dir_all(&dir).map_err(|e| format!("无法创建配置目录: {e}"))?;
    let plain = serde_json::to_vec_pretty(settings)
        .map_err(|e| format!("序列化配置失败: {e}"))?;
    let protected = dpapi_protect(&plain)?;
    let path = settings_path();
    let tmp = path.with_extension("tmp");
    fs::write(&tmp, protected).map_err(|e| format!("写入配置临时文件失败: {e}"))?;
    fs::rename(&tmp, &path).map_err(|e| format!("保存配置文件失败: {e}"))?;
    Ok(())
}

pub fn load_session() -> Option<PersistedSession> {
    let bytes = fs::read(session_path()).ok()?;
    let plain = dpapi_unprotect(&bytes).ok()?;
    serde_json::from_slice(&plain).ok()
}

pub fn save_session(session: &PersistedSession) {
    let dir = app_data_dir();
    if fs::create_dir_all(&dir).is_err() {
        return;
    }
    let Ok(plain) = serde_json::to_vec(session) else {
        return;
    };
    let Ok(protected) = dpapi_protect(&plain) else {
        return;
    };
    let path = session_path();
    let tmp = path.with_extension("tmp");
    if fs::write(&tmp, protected).is_ok() {
        let _ = fs::rename(&tmp, &path);
    }
}

pub fn clear_active_session(keep_history: bool) {
    if !keep_history {
        let _ = fs::remove_file(session_path());
        return;
    }
    let mut s = load_session().unwrap_or_default();
    s.active = false;
    s.keep_url.clear();
    s.term_url.clear();
    s.ticket.clear();
    save_session(&s);
}

pub fn clear_history() {
    if let Some(mut s) = load_session() {
        s.heartbeat_history.clear();
        save_session(&s);
    }
}

#[cfg(windows)]
fn dpapi_protect(data: &[u8]) -> Result<Vec<u8>, String> {
    use std::ptr;
    use windows_sys::Win32::Foundation::LocalFree;
    use windows_sys::Win32::Security::Cryptography::{
        CryptProtectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB,
    };

    let in_blob = CRYPT_INTEGER_BLOB {
        cbData: data.len() as u32,
        pbData: data.as_ptr() as *mut u8,
    };
    let mut out_blob = CRYPT_INTEGER_BLOB {
        cbData: 0,
        pbData: ptr::null_mut(),
    };
    let ok = unsafe {
        CryptProtectData(
            &in_blob,
            ptr::null(),
            ptr::null(),
            ptr::null_mut(),
            ptr::null(),
            CRYPTPROTECT_UI_FORBIDDEN,
            &mut out_blob,
        )
    };
    if ok == 0 {
        return Err("Windows DPAPI 加密失败".into());
    }
    let slice = unsafe { std::slice::from_raw_parts(out_blob.pbData, out_blob.cbData as usize) };
    let result = slice.to_vec();
    unsafe { LocalFree(out_blob.pbData as _) };
    Ok(result)
}

#[cfg(windows)]
fn dpapi_unprotect(data: &[u8]) -> Result<Vec<u8>, String> {
    use std::ptr;
    use windows_sys::Win32::Foundation::LocalFree;
    use windows_sys::Win32::Security::Cryptography::{
        CryptUnprotectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB,
    };

    let in_blob = CRYPT_INTEGER_BLOB {
        cbData: data.len() as u32,
        pbData: data.as_ptr() as *mut u8,
    };
    let mut out_blob = CRYPT_INTEGER_BLOB {
        cbData: 0,
        pbData: ptr::null_mut(),
    };
    let ok = unsafe {
        CryptUnprotectData(
            &in_blob,
            ptr::null_mut(),
            ptr::null(),
            ptr::null_mut(),
            ptr::null(),
            CRYPTPROTECT_UI_FORBIDDEN,
            &mut out_blob,
        )
    };
    if ok == 0 {
        return Err("Windows DPAPI 解密失败".into());
    }
    let slice = unsafe { std::slice::from_raw_parts(out_blob.pbData, out_blob.cbData as usize) };
    let result = slice.to_vec();
    unsafe { LocalFree(out_blob.pbData as _) };
    Ok(result)
}

#[cfg(not(windows))]
fn dpapi_protect(data: &[u8]) -> Result<Vec<u8>, String> {
    Ok(data.to_vec())
}

#[cfg(not(windows))]
fn dpapi_unprotect(data: &[u8]) -> Result<Vec<u8>, String> {
    Ok(data.to_vec())
}
