#[cfg(windows)]
pub fn set_autostart(enabled: bool) -> Result<(), String> {
    use std::os::windows::ffi::OsStrExt;
    use std::ptr;

    use windows_sys::Win32::Foundation::ERROR_SUCCESS;
    use windows_sys::Win32::System::Registry::{
        RegCloseKey, RegDeleteValueW, RegOpenKeyExW, RegSetValueExW, HKEY, HKEY_CURRENT_USER,
        KEY_SET_VALUE, REG_SZ,
    };

    const SUBKEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";
    const VALUE_NAME: &str = "ESurfingDialer";

    let subkey_w: Vec<u16> = std::ffi::OsStr::new(SUBKEY)
        .encode_wide()
        .chain(Some(0))
        .collect();
    let name_w: Vec<u16> = std::ffi::OsStr::new(VALUE_NAME)
        .encode_wide()
        .chain(Some(0))
        .collect();

    let mut hkey: HKEY = ptr::null_mut();
    let open_res = unsafe {
        RegOpenKeyExW(
            HKEY_CURRENT_USER,
            subkey_w.as_ptr(),
            0,
            KEY_SET_VALUE,
            &mut hkey,
        )
    };
    if open_res != ERROR_SUCCESS {
        return Err(format!("打开注册表失败 (code={open_res})"));
    }

    let result = if enabled {
        let exe = std::env::current_exe().map_err(|e| format!("无法获取程序路径: {e}"))?;
        let cmd = format!("\"{}\" --minimized", exe.display());
        let cmd_w: Vec<u16> = std::ffi::OsStr::new(&cmd)
            .encode_wide()
            .chain(Some(0))
            .collect();
        let bytes = (cmd_w.len() * 2) as u32;
        let set_res = unsafe {
            RegSetValueExW(
                hkey,
                name_w.as_ptr(),
                0,
                REG_SZ,
                cmd_w.as_ptr() as *const u8,
                bytes,
            )
        };
        if set_res == ERROR_SUCCESS {
            Ok(())
        } else {
            Err(format!("写入开机自启注册表失败 (code={set_res})"))
        }
    } else {
        let del_res = unsafe { RegDeleteValueW(hkey, name_w.as_ptr()) };
        if del_res == ERROR_SUCCESS || del_res == 2 {
            // ERROR_FILE_NOT_FOUND = 2
            Ok(())
        } else {
            Err(format!("移除开机自启注册表失败 (code={del_res})"))
        }
    };

    unsafe { RegCloseKey(hkey) };
    result
}

#[cfg(not(windows))]
pub fn set_autostart(_enabled: bool) -> Result<(), String> {
    Ok(())
}

#[cfg(windows)]
pub fn is_autostart_enabled() -> bool {
    use std::os::windows::ffi::OsStrExt;
    use std::ptr;

    use windows_sys::Win32::Foundation::ERROR_SUCCESS;
    use windows_sys::Win32::System::Registry::{
        RegCloseKey, RegOpenKeyExW, RegQueryValueExW, HKEY, HKEY_CURRENT_USER, KEY_READ,
    };

    const SUBKEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";
    const VALUE_NAME: &str = "ESurfingDialer";

    let subkey_w: Vec<u16> = std::ffi::OsStr::new(SUBKEY)
        .encode_wide()
        .chain(Some(0))
        .collect();
    let name_w: Vec<u16> = std::ffi::OsStr::new(VALUE_NAME)
        .encode_wide()
        .chain(Some(0))
        .collect();

    let mut hkey: HKEY = ptr::null_mut();
    let open_res =
        unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, subkey_w.as_ptr(), 0, KEY_READ, &mut hkey) };
    if open_res != ERROR_SUCCESS {
        return false;
    }
    let mut data_len: u32 = 0;
    let res = unsafe {
        RegQueryValueExW(
            hkey,
            name_w.as_ptr(),
            ptr::null_mut(),
            ptr::null_mut(),
            ptr::null_mut(),
            &mut data_len,
        )
    };
    unsafe { RegCloseKey(hkey) };
    res == ERROR_SUCCESS && data_len > 0
}

#[cfg(not(windows))]
pub fn is_autostart_enabled() -> bool {
    false
}
