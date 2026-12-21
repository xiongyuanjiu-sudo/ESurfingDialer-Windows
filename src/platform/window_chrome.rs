//! Windows 11 DWM rounded corners, immersive dark mode, and themed outer border.

pub struct WindowChrome {
    #[cfg(windows)]
    hwnd: isize,
    dwm_rounded: bool,
}

impl WindowChrome {
    pub fn from_creation_context(cc: &eframe::CreationContext<'_>) -> Self {
        #[cfg(windows)]
        {
            use raw_window_handle::{HasWindowHandle, RawWindowHandle};

            let hwnd = cc
                .window_handle()
                .ok()
                .and_then(|wh| match wh.as_raw() {
                    RawWindowHandle::Win32(h) => Some(h.hwnd.get()),
                    _ => None,
                })
                .unwrap_or(0);

            let mut dwm_rounded = false;
            if hwnd != 0 {
                dwm_rounded = win_impl::apply_rounded_corners(hwnd);
            }
            Self { hwnd, dwm_rounded }
        }
        #[cfg(not(windows))]
        {
            let _ = cc;
            Self { dwm_rounded: false }
        }
    }

    pub fn has_dwm_rounded_border(&self) -> bool {
        self.dwm_rounded
    }

    pub fn sync_theme(&self, dark: bool, border_rgb: (u8, u8, u8)) {
        #[cfg(windows)]
        {
            if self.hwnd != 0 {
                win_impl::sync_theme(self.hwnd, dark, border_rgb);
            }
        }
        #[cfg(not(windows))]
        {
            let _ = (dark, border_rgb);
        }
    }
}

#[cfg(windows)]
mod win_impl {
    use std::ffi::c_void;
    use std::mem::size_of;

    use windows_sys::Win32::Graphics::Dwm::{
        DwmSetWindowAttribute, DWMWCP_ROUND, DWMWA_BORDER_COLOR, DWMWA_USE_IMMERSIVE_DARK_MODE,
        DWMWA_WINDOW_CORNER_PREFERENCE,
    };

    pub fn apply_rounded_corners(hwnd: isize) -> bool {
        let pref: i32 = DWMWCP_ROUND;
        let hr = unsafe {
            DwmSetWindowAttribute(
                hwnd as *mut c_void,
                DWMWA_WINDOW_CORNER_PREFERENCE as u32,
                &pref as *const i32 as *const c_void,
                size_of::<i32>() as u32,
            )
        };
        hr == 0
    }

    pub fn sync_theme(hwnd: isize, dark: bool, (r, g, b): (u8, u8, u8)) {
        let use_dark: i32 = if dark { 1 } else { 0 };
        unsafe {
            let _ = DwmSetWindowAttribute(
                hwnd as *mut c_void,
                DWMWA_USE_IMMERSIVE_DARK_MODE as u32,
                &use_dark as *const i32 as *const c_void,
                size_of::<i32>() as u32,
            );
            // COLORREF is 0x00BBGGRR
            let color_ref: u32 = ((b as u32) << 16) | ((g as u32) << 8) | (r as u32);
            let _ = DwmSetWindowAttribute(
                hwnd as *mut c_void,
                DWMWA_BORDER_COLOR as u32,
                &color_ref as *const u32 as *const c_void,
                size_of::<u32>() as u32,
            );
        }
    }
}
