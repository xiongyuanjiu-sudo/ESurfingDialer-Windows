//! One-shot "change public IP" on Windows: release + renew the DHCP lease of
//! the active adapter through the IP Helper API (`IpReleaseAddress` /
//! `IpRenewAddress`), which is the same path `ipconfig /release` + `/renew`
//! takes. Unlike a plain renew, releasing first lets the campus DHCP server
//! hand out a different address.

#[derive(Debug, Clone)]
pub struct AdapterRenewInfo {
    pub if_index: u32,
    pub friendly_name: String,
    #[allow(dead_code)]
    pub description: String,
}

#[cfg(windows)]
pub fn find_adapter_for_renew(preferred_name: &str) -> Result<AdapterRenewInfo, String> {
    win_impl::find_adapter(preferred_name)
}

#[cfg(not(windows))]
pub fn find_adapter_for_renew(_preferred_name: &str) -> Result<AdapterRenewInfo, String> {
    Err("仅支持 Windows".to_string())
}

/// Release + renew the DHCP lease. Blocks until the call returns.
/// Returns Ok(()) when both calls succeeded (or renew succeeded after release).
#[cfg(windows)]
pub fn release_and_renew_dhcp(if_index: u32) -> Result<(), String> {
    win_impl::release_and_renew(if_index)
}

#[cfg(not(windows))]
pub fn release_and_renew_dhcp(_if_index: u32) -> Result<(), String> {
    Err("仅支持 Windows".to_string())
}

/// Query the current IPv4 of the adapter with `if_index` (None if disconnected / no IPv4).
#[cfg(windows)]
pub fn current_ipv4_for_index(if_index: u32) -> Option<String> {
    win_impl::ipv4_for_index(if_index)
}

#[cfg(not(windows))]
pub fn current_ipv4_for_index(_if_index: u32) -> Option<String> {
    None
}

/// Re-launch this executable elevated with `--renew-dhcp` (optional preferred
/// adapter), waiting for it to exit and returning its exit code. Used when the
/// non-elevated process gets ERROR_ACCESS_DENIED from IpReleaseAddress /
/// IpRenewAddress.
#[cfg(windows)]
pub fn run_elevated_renew_helper(preferred_adapter: &str) -> Result<u32, String> {
    let mut params = "--renew-dhcp".to_string();
    let preferred = preferred_adapter.trim();
    if !preferred.is_empty() {
        params.push_str(" --preferred-adapter \"");
        params.push_str(&preferred.replace('"', ""));
        params.push('"');
    }
    win_impl::run_elevated(&params)
}

#[cfg(not(windows))]
pub fn run_elevated_renew_helper(_preferred_adapter: &str) -> Result<u32, String> {
    Err("仅支持 Windows".to_string())
}

/// Entry point for the elevated helper mode (`ESurfingDialer.exe --renew-dhcp`):
/// resolve the active adapter, release + renew DHCP, print a single result
/// line on stdout, and exit 0/1.
#[cfg(windows)]
pub fn run_helper_main() -> ! {
    let preferred = std::env::args()
        .skip_while(|a| a != "--preferred-adapter")
        .nth(1)
        .unwrap_or_default();
    let result = (|| -> Result<(), String> {
        let info = find_adapter_for_renew(&preferred)?;
        release_and_renew_dhcp(info.if_index)
    })();
    match result {
        Ok(()) => {
            println!("ok");
            std::process::exit(0);
        }
        Err(e) => {
            eprintln!("{e}");
            std::process::exit(1);
        }
    }
}

#[cfg(not(windows))]
pub fn run_helper_main() -> ! {
    std::process::exit(1);
}

#[cfg(windows)]
mod win_impl {
    use std::ffi::c_void;
    use std::os::windows::ffi::OsStrExt;
    use std::ptr;

    use windows_sys::Win32::Foundation::{
        CloseHandle, GetLastError, ERROR_ACCESS_DENIED, ERROR_BUFFER_OVERFLOW, ERROR_SUCCESS, HANDLE,
        HWND, WAIT_OBJECT_0,
    };
    use windows_sys::Win32::NetworkManagement::IpHelper::{
        GetAdaptersAddresses, IpReleaseAddress, IpRenewAddress, GAA_FLAG_INCLUDE_GATEWAYS,
        GAA_FLAG_INCLUDE_PREFIX, IF_TYPE_ETHERNET_CSMACD, IF_TYPE_IEEE80211,
        IP_ADAPTER_ADDRESSES_LH, IP_ADAPTER_INDEX_MAP,
    };
    use windows_sys::Win32::NetworkManagement::Ndis::IfOperStatusUp;
    use windows_sys::Win32::Networking::WinSock::{AF_INET, SOCKADDR_IN};
    use windows_sys::Win32::System::LibraryLoader::GetModuleFileNameW;
    use windows_sys::Win32::System::Threading::{
        GetExitCodeProcess, WaitForSingleObject, INFINITE,
    };
    use windows_sys::Win32::UI::Shell::{
        ShellExecuteExW, SEE_MASK_FLAG_NO_UI, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{SW_HIDE, SW_SHOWNORMAL};

    use super::AdapterRenewInfo;

    fn pwstr_to_string(p: *const u16) -> String {
        if p.is_null() {
            return String::new();
        }
        let mut len = 0usize;
        while unsafe { *p.add(len) } != 0 {
            len += 1;
        }
        String::from_utf16_lossy(unsafe { std::slice::from_raw_parts(p, len) })
    }

    fn wide(s: &str) -> Vec<u16> {
        std::ffi::OsStr::new(s).encode_wide().chain(Some(0)).collect()
    }

    fn enumerate_adapters() -> Vec<IP_ADAPTER_ADDRESSES_LH> {
        let mut buf_len: u32 = 16 * 1024;
        let mut buffer = vec![0u8; buf_len as usize];
        let flags = GAA_FLAG_INCLUDE_PREFIX | GAA_FLAG_INCLUDE_GATEWAYS;
        let mut ret = unsafe {
            GetAdaptersAddresses(
                AF_INET as u32,
                flags,
                ptr::null_mut(),
                buffer.as_mut_ptr() as *mut IP_ADAPTER_ADDRESSES_LH,
                &mut buf_len,
            )
        };
        if ret == ERROR_BUFFER_OVERFLOW {
            buffer.resize(buf_len as usize, 0);
            ret = unsafe {
                GetAdaptersAddresses(
                    AF_INET as u32,
                    flags,
                    ptr::null_mut(),
                    buffer.as_mut_ptr() as *mut IP_ADAPTER_ADDRESSES_LH,
                    &mut buf_len,
                )
            };
        }
        if ret != ERROR_SUCCESS {
            return Vec::new();
        }
        let mut out = Vec::new();
        let mut cur = buffer.as_ptr() as *const IP_ADAPTER_ADDRESSES_LH;
        while !cur.is_null() {
            let a = unsafe { &*cur };
            cur = a.Next;
            if a.OperStatus != IfOperStatusUp {
                continue;
            }
            if a.IfType != IF_TYPE_IEEE80211 && a.IfType != IF_TYPE_ETHERNET_CSMACD {
                continue;
            }
            out.push(*a);
        }
        out
    }

    pub fn find_adapter(preferred_name: &str) -> Result<AdapterRenewInfo, String> {
        let adapters = enumerate_adapters();
        if adapters.is_empty() {
            return Err("未找到已连接的网络适配器".to_string());
        }
        let preferred = preferred_name.trim();
        let chosen = if !preferred.is_empty() {
            adapters
                .iter()
                .find(|a| pwstr_to_string(a.FriendlyName).eq_ignore_ascii_case(preferred))
        } else {
            // Prefer an adapter that actually has a gateway (campus network).
            adapters
                .iter()
                .find(|a| !a.FirstGatewayAddress.is_null())
                .or_else(|| adapters.first())
        };
        let a = chosen.ok_or_else(|| format!("未找到已锁定网卡：{preferred}"))?;
        let if_index = unsafe { a.Anonymous1.Anonymous.IfIndex };
        Ok(AdapterRenewInfo {
            if_index,
            friendly_name: pwstr_to_string(a.FriendlyName),
            description: pwstr_to_string(a.Description),
        })
    }

    fn build_index_map(if_index: u32) -> Result<IP_ADAPTER_INDEX_MAP, String> {
        let adapters = enumerate_adapters();
        let adapter = adapters
            .iter()
            .find(|a| unsafe { a.Anonymous1.Anonymous.IfIndex } == if_index)
            .ok_or_else(|| "未找到指定网卡索引".to_string())?;
        let mut map = IP_ADAPTER_INDEX_MAP {
            Index: if_index,
            Name: [0u16; 128],
        };
        let name = adapter.AdapterName;
        if !name.is_null() {
            let mut i = 0usize;
            while i < 127 {
                let c = unsafe { *name.add(i) } as u8;
                if c == 0 {
                    break;
                }
                map.Name[i] = c as u16;
                i += 1;
            }
        }
        Ok(map)
    }

    pub fn format_wsa_error(code: u32) -> String {
        // IP Helper returns Win32 error codes; 0 means success.
        match code {
            0 => "成功".into(),
            ERROR_ACCESS_DENIED => "权限不足（需要管理员权限）".into(),
            87 => "参数无效".into(),
            1722 => "RPC 服务器不可用".into(),
            50 => "不支持该操作".into(),
            1003 => "网络适配器未启用 DHCP".into(),
            _ => format!("Win32 错误码 {code}"),
        }
    }

    pub fn release_and_renew(if_index: u32) -> Result<(), String> {
        let map = build_index_map(if_index)?;
        let rel = unsafe { IpReleaseAddress(&map) };
        // ERROR_NOT_SUPPORTED (50) / ERROR_GEN_FAILURE (31) on release usually
        // mean no lease to release; still attempt renew.
        if rel != 0 && rel != 50 && rel != 31 {
            return Err(format!(
                "释放 DHCP 租约失败：{}",
                format_wsa_error(rel)
            ));
        }
        let ren = unsafe { IpRenewAddress(&map) };
        if ren != 0 {
            return Err(format!("重新获取 DHCP 租约失败：{}", format_wsa_error(ren)));
        }
        Ok(())
    }

    pub fn ipv4_for_index(if_index: u32) -> Option<String> {
        let adapters = enumerate_adapters();
        let a = adapters
            .iter()
            .find(|a| unsafe { a.Anonymous1.Anonymous.IfIndex } == if_index)?;
        let mut uc = a.FirstUnicastAddress;
        while !uc.is_null() {
            let u = unsafe { &*uc };
            uc = u.Next;
            let addr = u.Address.lpSockaddr;
            if addr.is_null() {
                continue;
            }
            if unsafe { (*addr).sa_family } != AF_INET {
                continue;
            }
            let sin = unsafe { &*(addr as *const SOCKADDR_IN) };
            let b = unsafe { sin.sin_addr.S_un.S_addr.to_ne_bytes() };
            let ip = std::net::Ipv4Addr::new(b[0], b[1], b[2], b[3]);
            if !ip.is_loopback() && !ip.is_link_local() && !ip.is_unspecified() {
                return Some(ip.to_string());
            }
        }
        None
    }

    pub fn run_elevated(params: &str) -> Result<u32, String> {
        let mut path_buf = vec![0u16; 1024];
        let n = unsafe { GetModuleFileNameW(ptr::null_mut(), path_buf.as_mut_ptr(), path_buf.len() as u32) };
        if n == 0 {
            return Err("获取当前程序路径失败".to_string());
        }
        path_buf.truncate(n as usize);
        path_buf.push(0);
        let params = wide(params);
        let verb = wide("runas");
        let mut info: SHELLEXECUTEINFOW = unsafe { std::mem::zeroed() };
        info.cbSize = std::mem::size_of::<SHELLEXECUTEINFOW>() as u32;
        info.fMask = SEE_MASK_NOCLOSEPROCESS | SEE_MASK_FLAG_NO_UI;
        info.hwnd = ptr::null_mut::<c_void>() as HWND;
        info.lpVerb = verb.as_ptr();
        info.lpFile = path_buf.as_ptr();
        info.lpParameters = params.as_ptr();
        info.nShow = SW_HIDE as i32;
        let ok = unsafe { ShellExecuteExW(&mut info) };
        if ok == 0 {
            let err = unsafe { GetLastError() };
            if err == 1223 {
                return Err("用户取消了管理员授权".to_string());
            }
            return Err(format!("请求管理员权限失败（错误码 {err}）"));
        }
        let h = info.hProcess as HANDLE;
        if h.is_null() {
            return Err("提权进程未返回句柄".to_string());
        }
        let wait = unsafe { WaitForSingleObject(h, 30_000) };
        if wait != WAIT_OBJECT_0 {
            unsafe { CloseHandle(h) };
            return Err("等待提权进程超时".to_string());
        }
        let mut code: u32 = 1;
        unsafe {
            GetExitCodeProcess(h, &mut code);
            CloseHandle(h);
        }
        Ok(code)
    }

    #[allow(dead_code)]
    fn _keep_imports(_: i32) {
        let _ = SW_SHOWNORMAL as i32;
        let _ = INFINITE;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn adapter_renew_info_is_constructible() {
        let info = AdapterRenewInfo {
            if_index: 1,
            friendly_name: "WLAN".into(),
            description: "Test Adapter".into(),
        };
        assert_eq!(info.if_index, 1);
        assert_eq!(info.friendly_name, "WLAN");
    }
}
