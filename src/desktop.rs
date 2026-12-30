use std::ffi::c_void;
use std::mem::size_of;
use windows::core::{s, w};
use windows::Win32::Foundation::{BOOL, HWND, LPARAM, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTOPRIMARY,
};
use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, FindWindowExW, FindWindowW, GetClassNameW, GetForegroundWindow, GetParent,
    GetSystemMetrics, GetWindowLongPtrW, GetWindowRect, IsIconic, IsWindowVisible,
    SendMessageTimeoutW, SetParent, SetWindowLongPtrW, SetWindowPos, ShowWindow,
    SystemParametersInfoW, GWL_EXSTYLE, GWL_STYLE, HWND_BOTTOM, HWND_TOP, SMTO_NORMAL,
    SM_CXSCREEN, SM_CYSCREEN, SPI_GETDESKWALLPAPER, SWP_FRAMECHANGED, SWP_NOACTIVATE,
    SWP_SHOWWINDOW, SW_SHOWNOACTIVATE, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, WS_CHILD,
    WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TRANSPARENT, WS_POPUP,
};

#[repr(C)]
struct AccentPolicy {
    accent_state: u32,
    accent_flags: u32,
    gradient_color: u32,
    animation_id: u32,
}

#[repr(C)]
struct WindowCompositionAttribData {
    attrib: u32,
    pv_data: *mut c_void,
    cb_data: usize,
}

const WCA_ACCENT_POLICY: u32 = 19;
const ACCENT_DISABLED: u32 = 0;
const ACCENT_ENABLE_ACRYLICBLURBEHIND: u32 = 4;

type SetWindowCompositionAttributeFn =
    unsafe extern "system" fn(HWND, *mut WindowCompositionAttribData) -> BOOL;

/// Gets the exact monitor rect for `hwnd` (DPI/multi-monitor safe)
fn monitor_rect_for(hwnd: HWND) -> RECT {
    unsafe {
        let hmon = MonitorFromWindow(hwnd, MONITOR_DEFAULTTOPRIMARY);
        let mut mi = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if GetMonitorInfoW(hmon, &mut mi).as_bool() {
            return mi.rcMonitor;
        }
        RECT {
            left: 0,
            top: 0,
            right: GetSystemMetrics(SM_CXSCREEN),
            bottom: GetSystemMetrics(SM_CYSCREEN),
        }
    }
}

/// Returns normalized work-area insets [left, top, right, bottom] (0.0..0.3)
/// automatically adapting to any Windows Taskbar or Dock on Top, Bottom, Left, or Right.
pub fn work_area_insets(hwnd: Option<HWND>) -> [f32; 4] {
    unsafe {
        let h = hwnd.unwrap_or_default();
        let hmon = MonitorFromWindow(h, MONITOR_DEFAULTTOPRIMARY);
        let mut mi = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if GetMonitorInfoW(hmon, &mut mi).as_bool() {
            let mw = (mi.rcMonitor.right - mi.rcMonitor.left).max(1) as f32;
            let mh = (mi.rcMonitor.bottom - mi.rcMonitor.top).max(1) as f32;
            let l = ((mi.rcWork.left - mi.rcMonitor.left).max(0) as f32 / mw).clamp(0.0, 0.3);
            let t = ((mi.rcWork.top - mi.rcMonitor.top).max(0) as f32 / mh).clamp(0.0, 0.3);
            let r = ((mi.rcMonitor.right - mi.rcWork.right).max(0) as f32 / mw).clamp(0.0, 0.3);
            let b = ((mi.rcMonitor.bottom - mi.rcWork.bottom).max(0) as f32 / mh).clamp(0.0, 0.3);
            return [l, t, r, b];
        }
    }
    [0.0, 0.0, 0.0, 0.0]
}

/// Detects if a foreground fullscreen game or video player is covering the monitor
pub fn is_fullscreen_app_running(own_hwnd: Option<HWND>) -> bool {
    unsafe {
        let fg = GetForegroundWindow();
        if fg.0.is_null() {
            return false;
        }
        if let Some(me) = own_hwnd {
            if fg == me {
                return false;
            }
        }
        let mut class_buf = [0u16; 64];
        let len = GetClassNameW(fg, &mut class_buf);
        if len > 0 {
            let cls = String::from_utf16_lossy(&class_buf[..len as usize]);
            if matches!(
                cls.as_str(),
                "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd"
            ) {
                return false;
            }
        }
        let mut wr = RECT::default();
        if GetWindowRect(fg, &mut wr).is_err() {
            return false;
        }
        let mr = monitor_rect_for(fg);
        wr.left <= mr.left + 2
            && wr.top <= mr.top + 2
            && wr.right >= mr.right - 2
            && wr.bottom >= mr.bottom - 2
    }
}

pub fn set_dwm_acrylic(hwnd: HWND, enable: bool, _tint_alpha: f32) {
    unsafe {
        if let Ok(user32) = GetModuleHandleW(w!("user32.dll")) {
            if let Some(proc) = GetProcAddress(user32, s!("SetWindowCompositionAttribute")) {
                let func: SetWindowCompositionAttributeFn = std::mem::transmute(proc);
                // Keep DWM gradient alpha minimal (0x01) so Direct2D controls exact 0..95% tint cleanly
                let gradient = 0x010E_0A08u32;
                let mut policy = AccentPolicy {
                    accent_state: if enable {
                        ACCENT_ENABLE_ACRYLICBLURBEHIND
                    } else {
                        ACCENT_DISABLED
                    },
                    accent_flags: 2,
                    gradient_color: if enable { gradient } else { 0 },
                    animation_id: 0,
                };
                let mut data = WindowCompositionAttribData {
                    attrib: WCA_ACCENT_POLICY,
                    pv_data: &mut policy as *mut AccentPolicy as *mut c_void,
                    cb_data: size_of::<AccentPolicy>(),
                };
                let _ = func(hwnd, &mut data);
            }
        }
    }
}

unsafe extern "system" fn find_workerw_cb(hwnd: HWND, lparam: LPARAM) -> BOOL {
    let shell_view = FindWindowExW(hwnd, HWND::default(), w!("SHELLDLL_DefView"), None);
    if let Ok(sv) = shell_view {
        if !sv.0.is_null() {
            if let Ok(workerw) = FindWindowExW(HWND::default(), hwnd, w!("WorkerW"), None) {
                if !workerw.0.is_null() {
                    let target = &mut *(lparam.0 as *mut HWND);
                    *target = workerw;
                    return BOOL(0);
                }
            }
        }
    }
    BOOL(1)
}

pub fn find_desktop_workerw() -> Option<HWND> {
    unsafe {
        let progman = FindWindowW(w!("Progman"), None).ok()?;
        if progman.0.is_null() {
            return None;
        }
        let mut result: usize = 0;
        let _ = SendMessageTimeoutW(
            progman,
            0x052C,
            WPARAM(0xD),
            LPARAM(1),
            SMTO_NORMAL,
            1000,
            Some(&mut result),
        );

        let mut workerw = HWND::default();
        let _ = EnumWindows(
            Some(find_workerw_cb),
            LPARAM(&mut workerw as *mut HWND as isize),
        );

        if workerw.0.is_null() {
            if let Ok(child_w) = FindWindowExW(progman, HWND::default(), w!("WorkerW"), None) {
                if !child_w.0.is_null() {
                    workerw = child_w;
                }
            }
        }

        if workerw.0.is_null() {
            None
        } else {
            Some(workerw)
        }
    }
}

#[allow(dead_code)]
pub fn find_own_hwnd(title: &str) -> Option<HWND> {
    let wide: Vec<u16> = title.encode_utf16().chain(std::iter::once(0)).collect();
    unsafe {
        let hwnd = FindWindowW(None, windows::core::PCWSTR(wide.as_ptr())).ok()?;
        if hwnd.0.is_null() {
            None
        } else {
            Some(hwnd)
        }
    }
}

/// Reads the current Windows desktop wallpaper file path via SPI_GETDESKWALLPAPER
pub fn get_system_wallpaper_path() -> Option<String> {
    let mut buf = [0u16; 512];
    unsafe {
        if SystemParametersInfoW(
            SPI_GETDESKWALLPAPER,
            buf.len() as u32,
            Some(buf.as_mut_ptr() as *mut c_void),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
        .is_ok()
        {
            let len = buf.iter().position(|&c| c == 0).unwrap_or(0);
            if len > 0 {
                let s = String::from_utf16_lossy(&buf[..len]);
                if std::path::Path::new(&s).exists() {
                    return Some(s);
                }
            }
        }
    }
    None
}

/// Finds (Progman, SHELLDLL_DefView) on Windows 11 24H2+/25H2 where both
/// SHELLDLL_DefView (desktop icons) and WorkerW (Wallpaper Engine) are children of Progman.
pub fn find_progman_and_shell_view() -> Option<(HWND, HWND)> {
    unsafe {
        let progman = FindWindowW(w!("Progman"), None).ok()?;
        if progman.0.is_null() {
            return None;
        }
        if let Ok(sv) = FindWindowExW(progman, HWND::default(), w!("SHELLDLL_DefView"), None) {
            if !sv.0.is_null() {
                return Some((progman, sv));
            }
        }
        None
    }
}

pub fn attach_behind_icons(hwnd: HWND) -> bool {
    set_dwm_acrylic(hwnd, false, 0.0);
    if let Some((progman, shell_view)) = find_progman_and_shell_view() {
        let mr = monitor_rect_for(hwnd);
        unsafe {
            let style = GetWindowLongPtrW(hwnd, GWL_STYLE);
            let new_style = (style & !(WS_POPUP.0 as isize)) | (WS_CHILD.0 as isize);
            if new_style != style {
                SetWindowLongPtrW(hwnd, GWL_STYLE, new_style);
            }
            let _ = SetParent(hwnd, progman);
            let _ = SetWindowPos(
                hwnd,
                shell_view,
                0,
                0,
                mr.right - mr.left,
                mr.bottom - mr.top,
                SWP_NOACTIVATE | SWP_SHOWWINDOW | SWP_FRAMECHANGED,
            );
            return true;
        }
    }
    if let Some(workerw) = find_desktop_workerw() {
        let mr = monitor_rect_for(hwnd);
        unsafe {
            let style = GetWindowLongPtrW(hwnd, GWL_STYLE);
            let new_style = (style & !(WS_POPUP.0 as isize)) | (WS_CHILD.0 as isize);
            if new_style != style {
                SetWindowLongPtrW(hwnd, GWL_STYLE, new_style);
            }
            let _ = SetParent(hwnd, workerw);
            let _ = SetWindowPos(
                hwnd,
                HWND_TOP,
                0,
                0,
                mr.right - mr.left,
                mr.bottom - mr.top,
                SWP_NOACTIVATE | SWP_SHOWWINDOW | SWP_FRAMECHANGED,
            );
            return true;
        }
    }
    false
}

/// Sandwiches our DirectComposition transparent window BETWEEN Desktop Icons (SHELLDLL_DefView)
/// and Wallpaper Engine (WorkerW -> WPEDesktopDX11Window) so icons stay 100% crisp & clickable on top!
pub fn apply_wallpaper_engine_overlay(hwnd: HWND, dwm_fullscreen_acrylic: bool, tint_alpha: f32) {
    let mr = monitor_rect_for(hwnd);
    unsafe {
        let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
        let desired_ex = ex
            | (WS_EX_TOOLWINDOW.0 as isize)
            | (WS_EX_NOACTIVATE.0 as isize)
            | (WS_EX_TRANSPARENT.0 as isize);
        if desired_ex != ex {
            SetWindowLongPtrW(hwnd, GWL_EXSTYLE, desired_ex);
        }

        if let Some((progman, shell_view)) = find_progman_and_shell_view() {
            // Windows 11 24H2+: Progman -> [Z0: SHELLDLL_DefView (Icons), Z1: sf-btop, Z2: WorkerW (Wallpaper Engine)]
            let style = GetWindowLongPtrW(hwnd, GWL_STYLE);
            let new_style = (style & !(WS_POPUP.0 as isize)) | (WS_CHILD.0 as isize);
            if new_style != style {
                SetWindowLongPtrW(hwnd, GWL_STYLE, new_style);
            }
            let _ = SetParent(hwnd, progman);
            let _ = SetWindowPos(
                hwnd,
                shell_view,
                0,
                0,
                mr.right - mr.left,
                mr.bottom - mr.top,
                SWP_NOACTIVATE | SWP_SHOWWINDOW | SWP_FRAMECHANGED,
            );
        } else if let Some(workerw) = find_desktop_workerw() {
            // Windows 10 / older Win11: place at top of WorkerW (behind icons, in front of Wallpaper Engine)
            let style = GetWindowLongPtrW(hwnd, GWL_STYLE);
            let new_style = (style & !(WS_POPUP.0 as isize)) | (WS_CHILD.0 as isize);
            if new_style != style {
                SetWindowLongPtrW(hwnd, GWL_STYLE, new_style);
            }
            let _ = SetParent(hwnd, workerw);
            let _ = SetWindowPos(
                hwnd,
                HWND_TOP,
                0,
                0,
                mr.right - mr.left,
                mr.bottom - mr.top,
                SWP_NOACTIVATE | SWP_SHOWWINDOW | SWP_FRAMECHANGED,
            );
        } else {
            let _ = SetParent(hwnd, HWND::default());
            let _ = SetWindowPos(
                hwnd,
                HWND_BOTTOM,
                mr.left,
                mr.top,
                mr.right - mr.left,
                mr.bottom - mr.top,
                SWP_NOACTIVATE | SWP_SHOWWINDOW,
            );
        }
    }
    set_dwm_acrylic(hwnd, dwm_fullscreen_acrylic, tint_alpha);
}

/// Self-healing watchdog: keeps our window attached, visible, sized to the monitor,
/// and sandwiched right behind SHELLDLL_DefView (icons) and in front of WorkerW (Wallpaper Engine).
/// Automatically recovers after Explorer restart, Wallpaper Engine reload, Win+D, or monitor sleep/wake!
pub fn keep_at_bottom(hwnd: HWND, dwm_fullscreen_acrylic: bool, tint_alpha: f32) -> bool {
    let mr = monitor_rect_for(hwnd);
    let mw = (mr.right - mr.left).max(320);
    let mh = (mr.bottom - mr.top).max(200);
    let mut reattached = false;

    unsafe {
        if IsIconic(hwnd).as_bool() || !IsWindowVisible(hwnd).as_bool() {
            let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
            reattached = true;
        }
        let cur_parent = GetParent(hwnd).unwrap_or_default();

        if let Some((progman, shell_view)) = find_progman_and_shell_view() {
            if cur_parent != progman {
                let style = GetWindowLongPtrW(hwnd, GWL_STYLE);
                let new_style = (style & !(WS_POPUP.0 as isize)) | (WS_CHILD.0 as isize);
                if new_style != style {
                    SetWindowLongPtrW(hwnd, GWL_STYLE, new_style);
                }
                let _ = SetParent(hwnd, progman);
                reattached = true;
            }
            let _ = SetWindowPos(
                hwnd,
                shell_view,
                0,
                0,
                mw,
                mh,
                SWP_NOACTIVATE | SWP_SHOWWINDOW,
            );
        } else if let Some(workerw) = find_desktop_workerw() {
            if cur_parent != workerw {
                let style = GetWindowLongPtrW(hwnd, GWL_STYLE);
                let new_style = (style & !(WS_POPUP.0 as isize)) | (WS_CHILD.0 as isize);
                if new_style != style {
                    SetWindowLongPtrW(hwnd, GWL_STYLE, new_style);
                }
                let _ = SetParent(hwnd, workerw);
                reattached = true;
            }
            let _ = SetWindowPos(
                hwnd,
                HWND_TOP,
                0,
                0,
                mw,
                mh,
                SWP_NOACTIVATE | SWP_SHOWWINDOW,
            );
        }
    }
    if reattached {
        set_dwm_acrylic(hwnd, dwm_fullscreen_acrylic, tint_alpha);
    }
    reattached
}
