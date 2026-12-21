pub mod autostart;
pub mod system_events;
pub mod tray;
pub mod window_chrome;

#[cfg(windows)]
const SHOW_EVENT_NAME: &str = "Local\\ESurfingDialer_ShowWindow_Event";

#[cfg(windows)]
pub fn acquire_single_instance() -> Option<SingleInstanceGuard> {
    use std::os::windows::ffi::OsStrExt;
    use std::ptr;

    use windows_sys::Win32::Foundation::{CloseHandle, GetLastError, ERROR_ALREADY_EXISTS};
    use windows_sys::Win32::System::Threading::CreateMutexW;

    let name: Vec<u16> = std::ffi::OsStr::new("Local\\ESurfingDialer_Windows_SingleInstance")
        .encode_wide()
        .chain(Some(0))
        .collect();
    let handle = unsafe { CreateMutexW(ptr::null(), 1, name.as_ptr()) };
    if handle.is_null() {
        return None;
    }
    if unsafe { GetLastError() } == ERROR_ALREADY_EXISTS {
        signal_show_existing_instance();
        unsafe { CloseHandle(handle) };
        return None;
    }
    Some(SingleInstanceGuard { handle })
}

#[cfg(windows)]
fn signal_show_existing_instance() {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::Threading::{OpenEventW, SetEvent, EVENT_MODIFY_STATE};

    let name: Vec<u16> = std::ffi::OsStr::new(SHOW_EVENT_NAME)
        .encode_wide()
        .chain(Some(0))
        .collect();
    let evt = unsafe { OpenEventW(EVENT_MODIFY_STATE, 0, name.as_ptr()) };
    if !evt.is_null() {
        unsafe {
            SetEvent(evt);
            CloseHandle(evt);
        }
    }
}

#[cfg(windows)]
pub fn spawn_show_window_listener(on_show: impl Fn() + Send + 'static) {
    use std::os::windows::ffi::OsStrExt;
    use std::ptr;
    use windows_sys::Win32::Foundation::WAIT_OBJECT_0;
    use windows_sys::Win32::System::Threading::{CreateEventW, WaitForSingleObject, INFINITE};

    let name: Vec<u16> = std::ffi::OsStr::new(SHOW_EVENT_NAME)
        .encode_wide()
        .chain(Some(0))
        .collect();
    let evt = unsafe { CreateEventW(ptr::null(), 0, 0, name.as_ptr()) };
    if evt.is_null() {
        return;
    }
    let evt_addr = evt as usize;
    let _ = std::thread::Builder::new()
        .name("esurfing-show-listener".into())
        .spawn(move || {
            let handle = evt_addr as windows_sys::Win32::Foundation::HANDLE;
            loop {
                let res = unsafe { WaitForSingleObject(handle, INFINITE) };
                if res == WAIT_OBJECT_0 {
                    on_show();
                } else {
                    break;
                }
            }
        });
}

#[cfg(windows)]
pub struct SingleInstanceGuard {
    handle: windows_sys::Win32::Foundation::HANDLE,
}

#[cfg(windows)]
impl Drop for SingleInstanceGuard {
    fn drop(&mut self) {
        if !self.handle.is_null() {
            unsafe { windows_sys::Win32::Foundation::CloseHandle(self.handle) };
        }
    }
}

#[cfg(not(windows))]
pub fn acquire_single_instance() -> Option<()> {
    Some(())
}

#[cfg(not(windows))]
pub fn spawn_show_window_listener(_on_show: impl Fn() + Send + 'static) {}
