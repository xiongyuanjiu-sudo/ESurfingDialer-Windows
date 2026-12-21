//! System-level instant network/power event monitoring and native Windows notifications.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NotifyKind {
    Info,
    Warning,
    Error,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SystemEvent {
    NetworkChanged,
    SystemResume,
    SystemSuspend,
}

#[cfg(windows)]
pub struct SystemEventMonitor {
    inner: win_impl::MonitorInner,
}

#[cfg(not(windows))]
pub struct SystemEventMonitor;

impl SystemEventMonitor {
    pub fn start(on_event: impl Fn(SystemEvent) + Send + Sync + 'static) -> Self {
        #[cfg(windows)]
        {
            Self {
                inner: win_impl::MonitorInner::start(std::sync::Arc::new(on_event)),
            }
        }
        #[cfg(not(windows))]
        {
            let _ = on_event;
            Self
        }
    }

    pub fn notify(&self, title: &str, body: &str, kind: NotifyKind) {
        #[cfg(windows)]
        {
            self.inner.notify(title, body, kind);
        }
        #[cfg(not(windows))]
        {
            let _ = (title, body, kind);
        }
    }
}

#[cfg(windows)]
mod win_impl {
    use std::cell::RefCell;
    use std::collections::VecDeque;
    use std::ffi::c_void;
    use std::mem::{size_of, zeroed};
    use std::os::windows::ffi::OsStrExt;
    use std::ptr;
    use std::sync::atomic::{AtomicI64, AtomicIsize, Ordering};
    use std::sync::{mpsc, Arc, Mutex};
    use std::thread::{self, JoinHandle};
    use std::time::Duration;

    use chrono::Utc;
    use windows_sys::Win32::Foundation::{ERROR_SUCCESS, HANDLE, HWND, LPARAM, LRESULT, WPARAM};
    use windows_sys::Win32::NetworkManagement::IpHelper::{
        CancelMibChangeNotify2, NotifyIpInterfaceChange, MIB_IPINTERFACE_ROW, MIB_NOTIFICATION_TYPE,
    };
    use windows_sys::Win32::Networking::WinSock::AF_INET;
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::UI::Shell::{
        Shell_NotifyIconW, NIF_INFO, NIF_STATE, NIF_TIP, NIIF_ERROR, NIIF_INFO, NIIF_WARNING,
        NIM_ADD, NIM_DELETE, NIM_MODIFY, NIS_HIDDEN, NOTIFYICONDATAW,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetMessageW,
        PostMessageW, PostQuitMessage, RegisterClassW, TranslateMessage, MSG,
        PBT_APMRESUMEAUTOMATIC, PBT_APMRESUMECRITICAL, PBT_APMRESUMESUSPEND, PBT_APMSUSPEND,
        WM_APP, WM_CLOSE, WM_DESTROY, WM_POWERBROADCAST, WNDCLASSW,
    };

    use super::{NotifyKind, SystemEvent};

    const WM_APP_NOTIFY: u32 = WM_APP + 1;
    const NOTIFY_UID: u32 = 0x4553_4E46;
    const NETWORK_DEBOUNCE_MS: i64 = 500;
    const RESUME_DEBOUNCE_MS: i64 = 3_000;

    type EventCallback = Arc<dyn Fn(SystemEvent) + Send + Sync + 'static>;

    struct IpChangeCtx {
        on_event: EventCallback,
        last_ms: AtomicI64,
    }

    struct PendingNotification {
        title: String,
        body: String,
        kind: NotifyKind,
    }

    struct SharedWindowState {
        on_event: EventCallback,
        last_resume_ms: AtomicI64,
        queue: Mutex<VecDeque<PendingNotification>>,
        icon_added: Mutex<bool>,
    }

    thread_local! {
        static THREAD_STATE: RefCell<Option<Arc<SharedWindowState>>> = const { RefCell::new(None) };
    }

    pub struct MonitorInner {
        ip_handle: isize,
        ip_ctx: *mut IpChangeCtx,
        hwnd: AtomicIsize,
        shared: Arc<SharedWindowState>,
        thread: Mutex<Option<JoinHandle<()>>>,
    }

    // `ip_handle` and `ip_ctx` are only touched during construction and `Drop`.
    // `ip_ctx` is only read atomically from the OS IP-change callback and freed strictly
    // after `CancelMibChangeNotify2` returns in `Drop`.
    unsafe impl Send for MonitorInner {}
    unsafe impl Sync for MonitorInner {}

    impl MonitorInner {
        pub fn start(on_event: EventCallback) -> Self {
            // 1. Register instant IPv4 interface change callback
            let ip_ctx_box = Box::new(IpChangeCtx {
                on_event: on_event.clone(),
                last_ms: AtomicI64::new(0),
            });
            let ip_ctx = Box::into_raw(ip_ctx_box);
            let mut raw_handle: HANDLE = ptr::null_mut();
            let ret = unsafe {
                NotifyIpInterfaceChange(
                    AF_INET,
                    Some(ip_change_callback),
                    ip_ctx as *const c_void,
                    0,
                    &mut raw_handle,
                )
            };
            let ip_handle = if ret == ERROR_SUCCESS {
                raw_handle as isize
            } else {
                unsafe {
                    drop(Box::from_raw(ip_ctx));
                }
                return Self::without_ip_hook(on_event);
            };

            Self::spawn_window_thread(ip_handle, ip_ctx, on_event)
        }

        fn without_ip_hook(on_event: EventCallback) -> Self {
            Self::spawn_window_thread(0, ptr::null_mut(), on_event)
        }

        fn spawn_window_thread(
            ip_handle: isize,
            ip_ctx: *mut IpChangeCtx,
            on_event: EventCallback,
        ) -> Self {
            let shared = Arc::new(SharedWindowState {
                on_event,
                last_resume_ms: AtomicI64::new(0),
                queue: Mutex::new(VecDeque::new()),
                icon_added: Mutex::new(false),
            });
            let shared_thread = shared.clone();
            let (ready_tx, ready_rx) = mpsc::channel::<isize>();

            let handle = thread::Builder::new()
                .name("esurfing-sys-events".into())
                .spawn(move || {
                    let hwnd = unsafe { create_hidden_window() };
                    if hwnd.is_null() {
                        let _ = ready_tx.send(0);
                        return;
                    }
                    THREAD_STATE.with(|cell| {
                        *cell.borrow_mut() = Some(shared_thread);
                    });
                    let _ = ready_tx.send(hwnd as isize);

                    let mut msg: MSG = unsafe { zeroed() };
                    unsafe {
                        while GetMessageW(&mut msg, ptr::null_mut(), 0, 0) > 0 {
                            TranslateMessage(&msg);
                            DispatchMessageW(&msg);
                        }
                    }

                    THREAD_STATE.with(|cell| {
                        *cell.borrow_mut() = None;
                    });
                })
                .ok();

            let hwnd_val = ready_rx
                .recv_timeout(Duration::from_secs(2))
                .unwrap_or(0);

            Self {
                ip_handle,
                ip_ctx,
                hwnd: AtomicIsize::new(hwnd_val),
                shared,
                thread: Mutex::new(handle),
            }
        }

        pub fn notify(&self, title: &str, body: &str, kind: NotifyKind) {
            let hwnd_val = self.hwnd.load(Ordering::SeqCst);
            if hwnd_val == 0 {
                return;
            }
            if let Ok(mut q) = self.shared.queue.lock() {
                if q.len() >= 16 {
                    q.pop_front();
                }
                q.push_back(PendingNotification {
                    title: title.to_string(),
                    body: body.to_string(),
                    kind,
                });
            }
            unsafe {
                let _ = PostMessageW(hwnd_val as HWND, WM_APP_NOTIFY, 0, 0);
            }
        }
    }

    impl Drop for MonitorInner {
        fn drop(&mut self) {
            // Cancel IP notification BEFORE freeing `ip_ctx` to guarantee zero UAF.
            if self.ip_handle != 0 {
                unsafe {
                    let _ = CancelMibChangeNotify2(self.ip_handle as HANDLE);
                }
                self.ip_handle = 0;
            }
            if !self.ip_ctx.is_null() {
                unsafe {
                    drop(Box::from_raw(self.ip_ctx));
                }
                self.ip_ctx = ptr::null_mut();
            }
            let hwnd_val = self.hwnd.swap(0, Ordering::SeqCst);
            if hwnd_val != 0 {
                unsafe {
                    let _ = PostMessageW(hwnd_val as HWND, WM_CLOSE, 0, 0);
                }
            }
            if let Ok(mut guard) = self.thread.lock() {
                if let Some(handle) = guard.take() {
                    let _ = handle.join();
                }
            }
        }
    }

    unsafe extern "system" fn ip_change_callback(
        callercontext: *const c_void,
        _row: *const MIB_IPINTERFACE_ROW,
        _notificationtype: MIB_NOTIFICATION_TYPE,
    ) {
        if callercontext.is_null() {
            return;
        }
        let ctx = &*(callercontext as *const IpChangeCtx);
        let now_ms = Utc::now().timestamp_millis();
        let prev = ctx.last_ms.load(Ordering::Relaxed);
        if (now_ms - prev).abs() < NETWORK_DEBOUNCE_MS {
            return;
        }
        if ctx
            .last_ms
            .compare_exchange(prev, now_ms, Ordering::SeqCst, Ordering::Relaxed)
            .is_ok()
        {
            (ctx.on_event)(SystemEvent::NetworkChanged);
        }
    }

    unsafe fn create_hidden_window() -> HWND {
        let class_name: Vec<u16> = std::ffi::OsStr::new("ESurfingDialer_SysEvents_Class")
            .encode_wide()
            .chain(Some(0))
            .collect();
        let hinst = GetModuleHandleW(ptr::null());
        let wc = WNDCLASSW {
            style: 0,
            lpfnWndProc: Some(sys_wnd_proc),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: hinst,
            hIcon: ptr::null_mut(),
            hCursor: ptr::null_mut(),
            hbrBackground: ptr::null_mut(),
            lpszMenuName: ptr::null(),
            lpszClassName: class_name.as_ptr(),
        };
        RegisterClassW(&wc);

        // Must be a hidden top-level window (NOT HWND_MESSAGE) to receive WM_POWERBROADCAST.
        CreateWindowExW(
            0,
            class_name.as_ptr(),
            class_name.as_ptr(),
            0,
            0,
            0,
            0,
            0,
            ptr::null_mut(),
            ptr::null_mut(),
            hinst,
            ptr::null(),
        )
    }

    unsafe extern "system" fn sys_wnd_proc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        match msg {
            WM_POWERBROADCAST => {
                let code = wparam as u32;
                THREAD_STATE.with(|cell| {
                    if let Some(ref st) = *cell.borrow() {
                        match code {
                            PBT_APMRESUMEAUTOMATIC
                            | PBT_APMRESUMESUSPEND
                            | PBT_APMRESUMECRITICAL => {
                                let now_ms = Utc::now().timestamp_millis();
                                let prev = st.last_resume_ms.load(Ordering::Relaxed);
                                if (now_ms - prev).abs() >= RESUME_DEBOUNCE_MS
                                    && st
                                        .last_resume_ms
                                        .compare_exchange(
                                            prev,
                                            now_ms,
                                            Ordering::SeqCst,
                                            Ordering::Relaxed,
                                        )
                                        .is_ok()
                                {
                                    (st.on_event)(SystemEvent::SystemResume);
                                }
                            }
                            PBT_APMSUSPEND => {
                                (st.on_event)(SystemEvent::SystemSuspend);
                            }
                            _ => {}
                        }
                    }
                });
                1
            }
            WM_APP_NOTIFY => {
                drain_notifications(hwnd);
                0
            }
            WM_CLOSE => {
                DestroyWindow(hwnd);
                0
            }
            WM_DESTROY => {
                remove_hidden_icon(hwnd);
                PostQuitMessage(0);
                0
            }
            _ => DefWindowProcW(hwnd, msg, wparam, lparam),
        }
    }

    unsafe fn drain_notifications(hwnd: HWND) {
        let items: Vec<PendingNotification> = THREAD_STATE.with(|cell| {
            let borrow = cell.borrow();
            let Some(ref st) = *borrow else {
                return Vec::new();
            };
            let mut out = Vec::new();
            if let Ok(mut q) = st.queue.lock() {
                while let Some(item) = q.pop_front() {
                    out.push(item);
                }
            }
            out
        });

        for item in items {
            let mut nid: NOTIFYICONDATAW = zeroed();
            nid.cbSize = size_of::<NOTIFYICONDATAW>() as u32;
            nid.hWnd = hwnd;
            nid.uID = NOTIFY_UID;
            nid.uFlags = NIF_INFO | NIF_STATE | NIF_TIP;
            nid.dwState = NIS_HIDDEN;
            nid.dwStateMask = NIS_HIDDEN;
            copy_utf16_into(&mut nid.szTip, "ESurfingDialer");
            copy_utf16_into(&mut nid.szInfoTitle, &item.title);
            copy_utf16_into(&mut nid.szInfo, &item.body);
            nid.dwInfoFlags = match item.kind {
                NotifyKind::Info => NIIF_INFO,
                NotifyKind::Warning => NIIF_WARNING,
                NotifyKind::Error => NIIF_ERROR,
            };

            let need_add = THREAD_STATE.with(|cell| {
                if let Some(ref st) = *cell.borrow() {
                    if let Ok(added) = st.icon_added.lock() {
                        return !*added;
                    }
                }
                true
            });
            let op = if need_add { NIM_ADD } else { NIM_MODIFY };
            let ok = Shell_NotifyIconW(op, &nid);
            if need_add && ok != 0 {
                THREAD_STATE.with(|cell| {
                    if let Some(ref st) = *cell.borrow() {
                        if let Ok(mut added) = st.icon_added.lock() {
                            *added = true;
                        }
                    }
                });
            }
        }
    }

    unsafe fn remove_hidden_icon(hwnd: HWND) {
        let was_added = THREAD_STATE.with(|cell| {
            if let Some(ref st) = *cell.borrow() {
                if let Ok(mut added) = st.icon_added.lock() {
                    let prev = *added;
                    *added = false;
                    return prev;
                }
            }
            false
        });
        if !was_added {
            return;
        }
        let mut nid: NOTIFYICONDATAW = zeroed();
        nid.cbSize = size_of::<NOTIFYICONDATAW>() as u32;
        nid.hWnd = hwnd;
        nid.uID = NOTIFY_UID;
        let _ = Shell_NotifyIconW(NIM_DELETE, &nid);
    }

    fn copy_utf16_into(buf: &mut [u16], text: &str) {
        if buf.is_empty() {
            return;
        }
        let max_units = buf.len() - 1;
        let mut idx = 0;
        for unit in text.encode_utf16() {
            if idx >= max_units {
                break;
            }
            buf[idx] = unit;
            idx += 1;
        }
        buf[idx] = 0;
    }
}
