use std::net::{IpAddr, Ipv4Addr};

use url::Url;

const INVALID_MACS: [&str; 3] = [
    "00:00:00:00:00:00",
    "02:00:00:00:00:00",
    "ff:ff:ff:ff:ff:ff",
];

const MAC_QUERY_KEYS: [&str; 6] = [
    "usermac",
    "wlanusermac",
    "mac",
    "userMac",
    "wlanUserMac",
    "clientmac",
];

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AdapterSnapshot {
    pub connected: bool,
    pub is_wifi: bool,
    pub adapter_name: String,
    pub adapter_description: String,
    pub ssid: Option<String>,
    pub ipv4: Option<String>,
    pub mac: Option<String>,
    pub gateway_ip: String,
    pub dns_servers: Vec<String>,
    pub link_speed_mbps: u64,
    pub signal_quality: Option<u32>,
    pub rssi_dbm: Option<i32>,
    pub secondary_connected: bool,
}

#[derive(Debug, Clone, Default)]
pub struct AdapterChoice {
    pub name: String,
    pub description: String,
    pub is_wifi: bool,
    pub ipv4: String,
    pub mac: Option<String>,
    pub gateway_ip: String,
    pub dns_servers: Vec<String>,
    pub link_speed_mbps: u64,
}

pub fn normalize_mac(raw: Option<&str>) -> Option<String> {
    let raw = raw?;
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let hex: String = trimmed
        .chars()
        .filter(|c| !matches!(c, ':' | '-' | '.'))
        .map(|c| c.to_ascii_lowercase())
        .collect();
    if hex.len() != 12 || !hex.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    let formatted = format!(
        "{}:{}:{}:{}:{}:{}",
        &hex[0..2],
        &hex[2..4],
        &hex[4..6],
        &hex[6..8],
        &hex[8..10],
        &hex[10..12]
    );
    if INVALID_MACS.contains(&formatted.as_str()) {
        None
    } else {
        Some(formatted)
    }
}

pub fn extract_mac_from_url(url: &Url) -> Option<String> {
    for key in MAC_QUERY_KEYS {
        for (k, v) in url.query_pairs() {
            if k == key {
                if let Some(mac) = normalize_mac(Some(&v)) {
                    return Some(mac);
                }
            }
        }
    }
    None
}

pub fn list_active_adapters() -> Vec<AdapterChoice> {
    #[cfg(windows)]
    {
        win_impl::list_active_adapters()
    }
    #[cfg(not(windows))]
    {
        Vec::new()
    }
}

pub fn query_active_snapshot(preferred_adapter: &str) -> AdapterSnapshot {
    let adapters = list_active_adapters();
    if adapters.is_empty() {
        return AdapterSnapshot::default();
    }

    let preferred = preferred_adapter.trim();
    let chosen = if !preferred.is_empty() {
        // Strict binding: when user locks an adapter, do NOT silently fall back to another one.
        match adapters
            .iter()
            .find(|a| a.name.eq_ignore_ascii_case(preferred))
            .cloned()
        {
            Some(a) => a,
            None => {
                return AdapterSnapshot {
                    adapter_name: preferred.to_string(),
                    ..Default::default()
                };
            }
        }
    } else {
        // Auto-select: prefer Wi-Fi with gateway, then Ethernet with gateway, then any Wi-Fi, then first.
        match adapters
            .iter()
            .find(|a| a.is_wifi && !a.gateway_ip.is_empty())
            .or_else(|| adapters.iter().find(|a| !a.is_wifi && !a.gateway_ip.is_empty()))
            .or_else(|| adapters.iter().find(|a| a.is_wifi))
            .or_else(|| adapters.first())
            .cloned()
        {
            Some(a) => a,
            None => return AdapterSnapshot::default(),
        }
    };
    let adapter = chosen;

    let secondary_connected = adapters.len() > 1;
    let wifi_meta = if adapter.is_wifi {
        query_wifi_info()
    } else {
        WifiMeta::default()
    };

    AdapterSnapshot {
        connected: true,
        is_wifi: adapter.is_wifi,
        adapter_name: adapter.name,
        adapter_description: adapter.description,
        ssid: wifi_meta.ssid,
        ipv4: Some(adapter.ipv4),
        mac: adapter.mac,
        gateway_ip: adapter.gateway_ip,
        dns_servers: adapter.dns_servers,
        link_speed_mbps: adapter.link_speed_mbps,
        signal_quality: wifi_meta.signal_quality,
        rssi_dbm: wifi_meta.rssi_dbm,
        secondary_connected,
    }
}

#[derive(Default)]
struct WifiMeta {
    ssid: Option<String>,
    signal_quality: Option<u32>,
    rssi_dbm: Option<i32>,
}

fn query_wifi_info() -> WifiMeta {
    #[cfg(windows)]
    {
        win_impl::query_wifi_meta()
    }
    #[cfg(not(windows))]
    {
        WifiMeta::default()
    }
}

pub fn parse_ipv4(s: &str) -> Option<IpAddr> {
    s.parse::<Ipv4Addr>().ok().map(IpAddr::V4)
}

#[cfg(windows)]
mod win_impl {
    use std::ffi::c_void;
    use std::net::Ipv4Addr;
    use std::ptr;

    use windows_sys::Win32::Foundation::{ERROR_BUFFER_OVERFLOW, ERROR_SUCCESS};
    use windows_sys::Win32::NetworkManagement::IpHelper::{
        GetAdaptersAddresses, GAA_FLAG_INCLUDE_GATEWAYS, GAA_FLAG_INCLUDE_PREFIX,
        IF_TYPE_ETHERNET_CSMACD, IF_TYPE_IEEE80211, IP_ADAPTER_ADDRESSES_LH,
    };
    use windows_sys::Win32::NetworkManagement::Ndis::IfOperStatusUp;
    use windows_sys::Win32::NetworkManagement::WiFi::{
        wlan_interface_state_connected, wlan_intf_opcode_current_connection,
        WlanCloseHandle, WlanEnumInterfaces, WlanFreeMemory, WlanOpenHandle, WlanQueryInterface,
        WLAN_CONNECTION_ATTRIBUTES, WLAN_INTERFACE_INFO_LIST,
    };
    use windows_sys::Win32::Networking::WinSock::{AF_INET, SOCKADDR_IN};

    use super::{normalize_mac, AdapterChoice, WifiMeta};

    pub fn list_active_adapters() -> Vec<AdapterChoice> {
        let mut buf_len: u32 = 16 * 1024;
        let mut buffer = vec![0u8; buf_len as usize];
        let flags = GAA_FLAG_INCLUDE_PREFIX | GAA_FLAG_INCLUDE_GATEWAYS;

        let ret = unsafe {
            GetAdaptersAddresses(
                AF_INET as u32,
                flags,
                ptr::null_mut(),
                buffer.as_mut_ptr() as *mut IP_ADAPTER_ADDRESSES_LH,
                &mut buf_len,
            )
        };
        let ret = if ret == ERROR_BUFFER_OVERFLOW {
            buffer.resize(buf_len as usize, 0);
            unsafe {
                GetAdaptersAddresses(
                    AF_INET as u32,
                    flags,
                    ptr::null_mut(),
                    buffer.as_mut_ptr() as *mut IP_ADAPTER_ADDRESSES_LH,
                    &mut buf_len,
                )
            }
        } else {
            ret
        };

        if ret != ERROR_SUCCESS {
            return Vec::new();
        }

        let mut results = Vec::new();
        let mut current = buffer.as_ptr() as *const IP_ADAPTER_ADDRESSES_LH;
        while !current.is_null() {
            let adapter = unsafe { &*current };
            current = adapter.Next;

            let if_type = adapter.IfType;
            let is_wifi = if_type == IF_TYPE_IEEE80211;
            let is_ethernet = if_type == IF_TYPE_ETHERNET_CSMACD;
            if !is_wifi && !is_ethernet {
                continue;
            }
            if adapter.OperStatus != IfOperStatusUp {
                continue;
            }

            let name = unsafe { pwstr_to_string(adapter.FriendlyName) };
            let description = unsafe { pwstr_to_string(adapter.Description) };
            let name_lower = name.to_ascii_lowercase();
            let desc_lower = description.to_ascii_lowercase();
            // Skip common virtual / VPN / loopback / proxy TUN / Hyper-V / VMware / WSL / Docker adapters
            const SKIP_KEYWORDS: [&str; 22] = [
                "virtual",
                "vmware",
                "hyper-v",
                "vethernet",
                "wsl",
                "docker",
                "loopback",
                "tap-windows",
                "wintun",
                "wireguard",
                "vpn",
                "npcap",
                "bluetooth",
                "clash",
                "mihomo",
                "sing-box",
                "tailscale",
                "zerotier",
                "radmin",
                "hamachi",
                "utun",
                "meta",
            ];
            if SKIP_KEYWORDS
                .iter()
                .any(|kw| name_lower.contains(kw) || desc_lower.contains(kw))
            {
                continue;
            }

            // First valid non-APIPA IPv4 unicast address
            let mut ipv4: Option<String> = None;
            let mut uc = adapter.FirstUnicastAddress;
            while !uc.is_null() {
                let u = unsafe { &*uc };
                uc = u.Next;
                if let Some(ip) = unsafe { sockaddr_to_ipv4(u.Address.lpSockaddr) } {
                    if !ip.is_loopback() && !ip.is_link_local() && !ip.is_unspecified() {
                        ipv4 = Some(ip.to_string());
                        break;
                    }
                }
            }
            let Some(ipv4) = ipv4 else {
                continue;
            };

            let mac = if adapter.PhysicalAddressLength == 6 {
                let b = &adapter.PhysicalAddress[..6];
                normalize_mac(Some(&format!(
                    "{:02x}:{:02x}:{:02x}:{:02x}:{:02x}:{:02x}",
                    b[0], b[1], b[2], b[3], b[4], b[5]
                )))
            } else {
                None
            };

            let mut gateway_ip = String::new();
            let mut gw = adapter.FirstGatewayAddress;
            while !gw.is_null() {
                let g = unsafe { &*gw };
                gw = g.Next;
                if let Some(ip) = unsafe { sockaddr_to_ipv4(g.Address.lpSockaddr) } {
                    if !ip.is_unspecified() {
                        gateway_ip = ip.to_string();
                        break;
                    }
                }
            }

            let mut dns_servers = Vec::new();
            let mut dns = adapter.FirstDnsServerAddress;
            while !dns.is_null() {
                let d = unsafe { &*dns };
                dns = d.Next;
                if let Some(ip) = unsafe { sockaddr_to_ipv4(d.Address.lpSockaddr) } {
                    if !ip.is_unspecified() {
                        dns_servers.push(ip.to_string());
                    }
                }
            }

            let speed_bps = adapter.TransmitLinkSpeed;
            let link_speed_mbps = if speed_bps == u64::MAX {
                0
            } else {
                speed_bps / 1_000_000
            };

            results.push(AdapterChoice {
                name,
                description,
                is_wifi,
                ipv4,
                mac,
                gateway_ip,
                dns_servers,
                link_speed_mbps,
            });
        }

        results
    }

    pub fn query_wifi_meta() -> WifiMeta {
        let mut meta = WifiMeta::default();
        let mut negotiated_version: u32 = 0;
        let mut client_handle: *mut c_void = ptr::null_mut();
        let open_res = unsafe { WlanOpenHandle(2, ptr::null(), &mut negotiated_version, &mut client_handle) };
        if open_res != ERROR_SUCCESS || client_handle.is_null() {
            return meta;
        }

        let mut iface_list_ptr: *mut WLAN_INTERFACE_INFO_LIST = ptr::null_mut();
        let enum_res = unsafe { WlanEnumInterfaces(client_handle, ptr::null(), &mut iface_list_ptr) };
        if enum_res == ERROR_SUCCESS && !iface_list_ptr.is_null() {
            let count = unsafe { (*iface_list_ptr).dwNumberOfItems } as usize;
            let base = unsafe { (*iface_list_ptr).InterfaceInfo.as_ptr() };
            for i in 0..count {
                let info = unsafe { &*base.add(i) };
                if info.isState != wlan_interface_state_connected {
                    continue;
                }
                let mut data_size: u32 = 0;
                let mut data_ptr: *mut c_void = ptr::null_mut();
                let mut opcode_value_type = 0;
                let q_res = unsafe {
                    WlanQueryInterface(
                        client_handle,
                        &info.InterfaceGuid,
                        wlan_intf_opcode_current_connection,
                        ptr::null(),
                        &mut data_size,
                        &mut data_ptr,
                        &mut opcode_value_type,
                    )
                };
                if q_res == ERROR_SUCCESS && !data_ptr.is_null() {
                    let conn = unsafe { &*(data_ptr as *const WLAN_CONNECTION_ATTRIBUTES) };
                    let ssid_len = conn.wlanAssociationAttributes.dot11Ssid.uSSIDLength as usize;
                    if ssid_len > 0 && ssid_len <= 32 {
                        let bytes = &conn.wlanAssociationAttributes.dot11Ssid.ucSSID[..ssid_len];
                        let s = String::from_utf8_lossy(bytes).trim().to_string();
                        if !s.is_empty() {
                            meta.ssid = Some(s);
                        }
                    }
                    let quality = conn.wlanAssociationAttributes.wlanSignalQuality;
                    meta.signal_quality = Some(quality);
                    // Windows standard linear approximation: quality [0..100] -> dBm [-100..-50]
                    meta.rssi_dbm = Some((quality as i32 / 2) - 100);
                    unsafe { WlanFreeMemory(data_ptr) };
                    break;
                }
            }
            unsafe { WlanFreeMemory(iface_list_ptr as *mut c_void) };
        }

        unsafe { WlanCloseHandle(client_handle, ptr::null()) };
        meta
    }

    unsafe fn pwstr_to_string(ptr: *const u16) -> String {
        if ptr.is_null() {
            return String::new();
        }
        let mut len = 0usize;
        while *ptr.add(len) != 0 {
            len += 1;
        }
        let slice = std::slice::from_raw_parts(ptr, len);
        String::from_utf16_lossy(slice)
    }

    unsafe fn sockaddr_to_ipv4(
        addr: *const windows_sys::Win32::Networking::WinSock::SOCKADDR,
    ) -> Option<Ipv4Addr> {
        if addr.is_null() {
            return None;
        }
        let family = (*addr).sa_family;
        if family != AF_INET {
            return None;
        }
        let sin = &*(addr as *const SOCKADDR_IN);
        let bytes = sin.sin_addr.S_un.S_addr.to_ne_bytes();
        Some(Ipv4Addr::new(bytes[0], bytes[1], bytes[2], bytes[3]))
    }
}
