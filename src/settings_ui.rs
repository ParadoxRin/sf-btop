use crate::config::{
    config_path, load_or_create_config, save_config, AppConfig, ClockItem, ThemeConfig, TimerItem,
};
use crate::tray;
use chrono::Local;
use std::ffi::c_void;
use std::mem::size_of;
use std::process::Command;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Mutex, OnceLock};
use windows::core::{s, w, HSTRING, PCSTR, PCWSTR};
use windows::Win32::Foundation::{BOOL, COLORREF, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{
    DwmSetWindowAttribute, DWMWA_USE_IMMERSIVE_DARK_MODE, DWMWA_WINDOW_CORNER_PREFERENCE,
    DWMWCP_ROUND,
};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, CreateFontW, CreatePen, CreateSolidBrush, DeleteObject, DrawTextW, EndPaint,
    FillRect, FrameRect, InvalidateRect, LineTo, MoveToEx, RoundRect, SelectObject, SetBkColor,
    SetBkMode, SetTextColor, CLEARTYPE_QUALITY, CLIP_DEFAULT_PRECIS, DEFAULT_CHARSET,
    DEFAULT_PITCH, DT_CENTER, DT_LEFT, DT_SINGLELINE, DT_VCENTER, FF_DONTCARE, HBRUSH, HDC, HFONT,
    OUT_DEFAULT_PRECIS, PAINTSTRUCT, PS_SOLID, TRANSPARENT,
};
use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress, LoadLibraryW};
use windows::Win32::System::Registry::{
    RegCloseKey, RegDeleteValueW, RegOpenKeyExW, RegQueryValueExW, RegSetValueExW, HKEY,
    HKEY_CURRENT_USER, KEY_READ, KEY_SET_VALUE, REG_SZ,
};
use windows::Win32::UI::Controls::{
    InitCommonControlsEx, DRAWITEMSTRUCT, ICC_BAR_CLASSES, INITCOMMONCONTROLSEX, TBM_SETPOS,
    TBM_SETRANGE, TBS_HORZ, TBS_NOTICKS, TRACKBAR_CLASSW,
};
const TBM_GETPOS: u32 = 0x0400;
const EM_REPLACESEL: u32 = 0x00C2;
use windows::Win32::UI::Controls::Dialogs::{ChooseColorW, CC_FULLOPEN, CC_RGBINIT, CHOOSECOLORW};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetDlgItem, GetMessageW,
    GetWindowTextW, KillTimer, PostQuitMessage, RegisterClassW, SendMessageW, SetTimer,
    SetWindowTextW, ShowWindow, TranslateMessage, BM_GETCHECK, BM_SETCHECK, BN_CLICKED,
    BS_AUTOCHECKBOX, BS_OWNERDRAW, CBN_SELCHANGE, CB_ADDSTRING, CB_GETCURSEL, CB_SETCURSEL,
    CBS_DROPDOWNLIST, EN_CHANGE, ES_AUTOHSCROLL, ES_AUTOVSCROLL, ES_MULTILINE,
    HMENU, MSG, SW_HIDE, SW_SHOW, WINDOW_STYLE, WM_COMMAND, WM_CTLCOLORBTN, WM_CTLCOLOREDIT,
    WM_CTLCOLORLISTBOX, WM_CTLCOLORSTATIC, WM_DESTROY, WM_DRAWITEM, WM_HSCROLL, WM_PAINT,
    WM_SETFONT, WM_TIMER, WNDCLASSW, WS_BORDER, WS_CAPTION, WS_CHILD, WS_MINIMIZEBOX, WS_SYSMENU,
    WS_TABSTOP, WS_VISIBLE, WS_VSCROLL,
};

// Dark Modern Palette (COLORREF = 0x00BBGGRR)
const fn rgb(r: u8, g: u8, b: u8) -> COLORREF {
    COLORREF((r as u32) | ((g as u32) << 8) | ((b as u32) << 16))
}

const C_BG_MAIN: COLORREF = rgb(18, 22, 30);
const C_BG_SIDEBAR: COLORREF = rgb(13, 17, 24);
const C_BG_INPUT: COLORREF = rgb(26, 33, 46);
const C_BG_BTN: COLORREF = rgb(34, 43, 58);
const C_BG_NAV_ACT: COLORREF = rgb(32, 44, 64);
const C_BORDER: COLORREF = rgb(48, 60, 80);
const C_ACCENT: COLORREF = rgb(92, 168, 255);
const C_SUCCESS: COLORREF = rgb(125, 224, 152);
const C_TEXT: COLORREF = rgb(232, 238, 248);
const C_DIM: COLORREF = rgb(148, 163, 184);

// Navigation buttons (6 tabs: 100..=105)
const ID_NAV_BASE: i32 = 100;
const NAV_COUNT: usize = 6;

// Tab 0: Appearance & Background
const ID_BG_COMBO: i32 = 201;
const ID_IMG_EDIT: i32 = 202;
const ID_IMG_BROWSE: i32 = 203;
const ID_IMG_CLEAR: i32 = 204;
const ID_ACRYLIC_CHK: i32 = 205;
const ID_SCOPE_COMBO: i32 = 206;
const ID_TINT_SLIDER: i32 = 207;
const ID_TINT_VAL: i32 = 208;
const ID_BLUR_SLIDER: i32 = 209;
const ID_BLUR_VAL: i32 = 210;
const ID_FG_SLIDER: i32 = 211;
const ID_FG_VAL: i32 = 212;
const ID_FONT_COMBO: i32 = 213;
const ID_VHS_CHK: i32 = 214;

// Tab 1: ScreenFetch
const ID_LOGO_COMBO: i32 = 301;
const ID_SF_OS_CHK: i32 = 302;
const ID_SF_HOST_CHK: i32 = 303;
const ID_SF_KERN_CHK: i32 = 304;
const ID_SF_CPU_CHK: i32 = 305;
const ID_SF_GPU_CHK: i32 = 306;
const ID_SF_MEM_CHK: i32 = 307;
const ID_SF_DISK_CHK: i32 = 308;
const ID_SF_SHELL_CHK: i32 = 309;
const ID_DISK_EDIT: i32 = 310;
const ID_USERHOST_EDIT: i32 = 311;
const ID_OS_OVR_EDIT: i32 = 312;
const ID_HOST_OVR_EDIT: i32 = 313;
const ID_CPU_OVR_EDIT: i32 = 314;
const ID_GPU_OVR_EDIT: i32 = 315;

// Tab 2: Custom ASCII Icon Editor
const ID_ICON_PRESET_COMBO: i32 = 350;
const ID_ICON_EDIT: i32 = 351;
const ID_ICON_EX_GRAD: i32 = 352;
const ID_ICON_EX_MULTI: i32 = 353;
const ID_ICON_EX_RAINBOW: i32 = 354;
const ID_ICON_EX_CANVAS: i32 = 355;
const ID_ICON_CLEAR: i32 = 356;
const ID_SYM_BASE: i32 = 800; // 800..824 (24 ASCII art symbol buttons)
const ID_VAR_BASE: i32 = 840; // 840..850 (10 dynamic component token buttons)

const ASCII_SYMBOLS: [&str; 24] = [
    "█", "▓", "▒", "░", "▀", "▄", "▌", "▐", "■", "◆", "●", "★",
    "◢", "◣", "◤", "◥", "┌", "┐", "└", "┘", "─", "│", "╱", "╲",
];

const CANVAS_VARS: [&str; 10] = [
    "{OS}", "{HOST}", "{KERNEL}", "{CPU}", "{GPU}",
    "{MEM}", "{DISK}", "{SHELL}", "{UPTIME}", "{IP}",
];

// Tab 3: Clocks & Audio
const ID_CLOCK_CHK: i32 = 401;
const ID_CLOCK_12H_CHK: i32 = 402;
const ID_CLK0_CHK: i32 = 403;
const ID_CLK0_LBL: i32 = 404;
const ID_CLK0_OFF: i32 = 405;
const ID_CLK1_CHK: i32 = 406;
const ID_CLK1_LBL: i32 = 407;
const ID_CLK1_OFF: i32 = 408;
const ID_CLK2_CHK: i32 = 409;
const ID_CLK2_LBL: i32 = 410;
const ID_CLK2_OFF: i32 = 411;
const ID_TMR0_CHK: i32 = 412;
const ID_TMR0_LBL: i32 = 413;
const ID_TMR0_DATE: i32 = 414;
const ID_TMR1_CHK: i32 = 415;
const ID_TMR1_LBL: i32 = 416;
const ID_TMR1_DATE: i32 = 417;
const ID_AUDIO_CHK: i32 = 418;
const ID_AUDIO_SENS_SLIDER: i32 = 419;
const ID_AUDIO_SENS_VAL: i32 = 420;

// Tab 4: Modules & Notes
const ID_TOPBAR_CENTER_COMBO: i32 = 495;
const ID_TOPBAR_CHK: i32 = 496;
const ID_SF_MOD_CHK: i32 = 497;
const ID_MOD_CLOCK_CHK: i32 = 498;
const ID_MOD_AUDIO_CHK: i32 = 499;
const ID_CPU_CHK: i32 = 500;
const ID_GPU_CHK: i32 = 501;
const ID_APPS_CHK: i32 = 502;
const ID_MEM_CHK: i32 = 503;
const ID_NET_CHK: i32 = 504;
const ID_NL_CHK: i32 = 505;
const ID_NR_CHK: i32 = 506;
const ID_MAX_APPS_EDIT: i32 = 507;
const ID_NET_FLT_EDIT: i32 = 508;
const ID_NL_TITLE_EDIT: i32 = 509;
const ID_NOTE_L_EDIT: i32 = 510;
const ID_NR_TITLE_EDIT: i32 = 511;
const ID_NOTE_R_EDIT: i32 = 512;

// Tab 4: Theme & System
const ID_THEME_COMBO: i32 = 601;
const ID_COL_BASE: i32 = 610; // 610..=619 (10 color swatches)
const ID_REFRESH_SLIDER: i32 = 620;
const ID_REFRESH_VAL: i32 = 621;
const ID_STARTUP_CHK: i32 = 622;
const ID_RESET_BTN: i32 = 623;
const ID_JSON_BTN: i32 = 624;

// Bottom persistent bar
const ID_LIVE_CHK: i32 = 701;
const ID_STATUS_LBL: i32 = 702;
const ID_SAVE_BTN: i32 = 703;

const TIMER_DEBOUNCE_SAVE: usize = 1;

const NAV_TITLES: [&str; NAV_COUNT] = [
    "外观与背景",
    "ScreenFetch",
    "自定义图标",
    "时钟与音频",
    "模块与便签",
    "配色与系统",
];

const COLOR_LABELS: [&str; 10] = [
    "正文", "高亮", "暗字", "强调", "青色", "主色", "警告", "高载", "网络", "音频",
];

struct Brushes {
    bg_main: HBRUSH,
    bg_sidebar: HBRUSH,
    bg_input: HBRUSH,
    font_ui: HFONT,
    font_bold: HFONT,
    font_small: HFONT,
    font_mono: HFONT,
}
unsafe impl Send for Brushes {}
unsafe impl Sync for Brushes {}

static CFG_STATE: OnceLock<Mutex<AppConfig>> = OnceLock::new();
static TAB_CTRLS: OnceLock<Mutex<Vec<(usize, isize)>>> = OnceLock::new();
static BRUSHES: OnceLock<Brushes> = OnceLock::new();
static ACTIVE_TAB: AtomicUsize = AtomicUsize::new(0);
static UI_READY: AtomicBool = AtomicBool::new(false);
static CUSTOM_COLORS: OnceLock<Mutex<[COLORREF; 16]>> = OnceLock::new();

fn is_startup_enabled() -> bool {
    unsafe {
        let mut hkey = HKEY::default();
        if RegOpenKeyExW(
            HKEY_CURRENT_USER,
            w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run"),
            0,
            KEY_READ,
            &mut hkey,
        )
        .is_ok()
        {
            let exists = RegQueryValueExW(hkey, w!("sf-btop"), None, None, None, None).is_ok();
            let _ = RegCloseKey(hkey);
            return exists;
        }
    }
    false
}

fn set_startup_enabled(enable: bool) -> bool {
    unsafe {
        let mut hkey = HKEY::default();
        if RegOpenKeyExW(
            HKEY_CURRENT_USER,
            w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run"),
            0,
            KEY_SET_VALUE,
            &mut hkey,
        )
        .is_ok()
        {
            let ok = if enable {
                if let Ok(exe) = std::env::current_exe() {
                    let val = format!("\"{}\"", exe.display());
                    let wide: Vec<u16> = val.encode_utf16().chain(std::iter::once(0)).collect();
                    let bytes =
                        std::slice::from_raw_parts(wide.as_ptr() as *const u8, wide.len() * 2);
                    RegSetValueExW(hkey, w!("sf-btop"), 0, REG_SZ, Some(bytes)).is_ok()
                } else {
                    false
                }
            } else {
                RegDeleteValueW(hkey, w!("sf-btop")).is_ok()
            };
            let _ = RegCloseKey(hkey);
            return ok;
        }
    }
    false
}

/// Enables Windows 10/11 undocumented native Dark Mode in uxtheme.dll (used by Notepad++, Everything, etc.)
unsafe fn enable_app_dark_mode() {
    if let Ok(ux) = LoadLibraryW(w!("uxtheme.dll")) {
        // Ordinal 135: SetPreferredAppMode(2 = ForceDark)
        if let Some(p) = GetProcAddress(ux, PCSTR(135usize as *const u8)) {
            let func: unsafe extern "system" fn(i32) -> i32 = std::mem::transmute(p);
            let _ = func(2);
        }
        // Ordinal 136: FlushMenuThemes()
        if let Some(p) = GetProcAddress(ux, PCSTR(136usize as *const u8)) {
            let func: unsafe extern "system" fn() = std::mem::transmute(p);
            func();
        }
    }
}

unsafe fn allow_dark_mode_for_window(hwnd: HWND) {
    if let Ok(ux) = LoadLibraryW(w!("uxtheme.dll")) {
        // Ordinal 133: AllowDarkModeForWindow(hwnd, true)
        if let Some(p) = GetProcAddress(ux, PCSTR(133usize as *const u8)) {
            let func: unsafe extern "system" fn(HWND, BOOL) -> BOOL = std::mem::transmute(p);
            let _ = func(hwnd, BOOL(1));
        }
    }
}

unsafe fn set_window_theme(hwnd: HWND, subapp: PCWSTR) {
    if let Ok(ux) = LoadLibraryW(w!("uxtheme.dll")) {
        if let Some(p) = GetProcAddress(ux, s!("SetWindowTheme")) {
            let func: unsafe extern "system" fn(HWND, PCWSTR, PCWSTR) -> i32 =
                std::mem::transmute(p);
            let _ = func(hwnd, subapp, PCWSTR::null());
        }
    }
}

#[allow(clippy::too_many_arguments)]
unsafe fn mk_ctrl(
    parent: HWND,
    tab: Option<usize>,
    cls: PCWSTR,
    text: &str,
    style: u32,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    id: i32,
    font: HFONT,
) -> HWND {
    let txt = HSTRING::from(text);
    let vis = if tab.is_none() || tab == Some(0) {
        WS_VISIBLE.0
    } else {
        0
    };
    let hwnd = CreateWindowExW(
        Default::default(),
        cls,
        PCWSTR(txt.as_ptr()),
        WINDOW_STYLE(WS_CHILD.0 | vis | style),
        x,
        y,
        w,
        h,
        parent,
        HMENU(id as isize as *mut _),
        GetModuleHandleW(None).unwrap_or_default(),
        None,
    )
    .unwrap_or_default();
    let _ = SendMessageW(hwnd, WM_SETFONT, WPARAM(font.0 as usize), LPARAM(1));
    // Apply native Windows 11 Dark Mode UxTheme to standard ComCtl32 v6 controls (zero owner-draw!)
    if let Ok(cls_str) = cls.to_string() {
        let up = cls_str.to_ascii_uppercase();
        if up == "COMBOBOX" {
            set_window_theme(hwnd, w!("DarkMode_CFD"));
        } else if up == "EDIT"
            || up == "MSCTLS_TRACKBAR32"
            || (up == "BUTTON" && (style & BS_AUTOCHECKBOX as u32) != 0)
        {
            set_window_theme(hwnd, w!("DarkMode_Explorer"));
        }
    }
    if let Some(t) = tab {
        if let Some(m) = TAB_CTRLS.get() {
            if let Ok(mut list) = m.lock() {
                list.push((t, hwnd.0 as isize));
            }
        }
    }
    hwnd
}

#[allow(clippy::too_many_arguments)]
unsafe fn mk_slider(
    parent: HWND,
    tab: usize,
    x: i32,
    y: i32,
    w: i32,
    id: i32,
    min: i32,
    max: i32,
    val: i32,
    font: HFONT,
) -> HWND {
    let h = mk_ctrl(
        parent,
        Some(tab),
        TRACKBAR_CLASSW,
        "",
        TBS_HORZ | TBS_NOTICKS | WS_TABSTOP.0,
        x,
        y,
        w,
        26,
        id,
        font,
    );
    let range = ((max as u32) << 16) | (min as u32 & 0xFFFF);
    let _ = SendMessageW(h, TBM_SETRANGE, WPARAM(1), LPARAM(range as isize));
    let _ = SendMessageW(h, TBM_SETPOS, WPARAM(1), LPARAM(val as isize));
    h
}

unsafe fn combo_add(cb: HWND, items: &[&str], sel: usize) {
    for item in items {
        let h = HSTRING::from(*item);
        let _ = SendMessageW(cb, CB_ADDSTRING, WPARAM(0), LPARAM(h.as_ptr() as isize));
    }
    let _ = SendMessageW(cb, CB_SETCURSEL, WPARAM(sel), LPARAM(0));
}

unsafe fn get_text(parent: HWND, id: i32) -> String {
    if let Ok(h) = GetDlgItem(parent, id) {
        let mut buf = [0u16; 2048];
        let len = GetWindowTextW(h, &mut buf);
        return String::from_utf16_lossy(&buf[..len as usize]);
    }
    String::new()
}

unsafe fn set_text(parent: HWND, id: i32, s: &str) {
    if let Ok(h) = GetDlgItem(parent, id) {
        let hs = HSTRING::from(s);
        let _ = SetWindowTextW(h, PCWSTR(hs.as_ptr()));
    }
}

unsafe fn is_checked(parent: HWND, id: i32) -> bool {
    if let Ok(h) = GetDlgItem(parent, id) {
        return SendMessageW(h, BM_GETCHECK, WPARAM(0), LPARAM(0)).0 == 1;
    }
    false
}

unsafe fn set_checked(parent: HWND, id: i32, v: bool) {
    if let Ok(h) = GetDlgItem(parent, id) {
        let _ = SendMessageW(h, BM_SETCHECK, WPARAM(if v { 1 } else { 0 }), LPARAM(0));
    }
}

unsafe fn combo_idx(parent: HWND, id: i32) -> usize {
    if let Ok(h) = GetDlgItem(parent, id) {
        let r = SendMessageW(h, CB_GETCURSEL, WPARAM(0), LPARAM(0)).0;
        if r >= 0 {
            return r as usize;
        }
    }
    0
}

unsafe fn set_combo(parent: HWND, id: i32, idx: usize) {
    if let Ok(h) = GetDlgItem(parent, id) {
        let _ = SendMessageW(h, CB_SETCURSEL, WPARAM(idx), LPARAM(0));
    }
}

unsafe fn slider_pos(parent: HWND, id: i32) -> i32 {
    if let Ok(h) = GetDlgItem(parent, id) {
        return SendMessageW(h, TBM_GETPOS, WPARAM(0), LPARAM(0)).0 as i32;
    }
    0
}

unsafe fn set_slider(parent: HWND, id: i32, val: i32) {
    if let Ok(h) = GetDlgItem(parent, id) {
        let _ = SendMessageW(h, TBM_SETPOS, WPARAM(1), LPARAM(val as isize));
    }
}

unsafe fn set_status(hwnd: HWND, text: &str) {
    set_text(hwnd, ID_STATUS_LBL, text);
}

unsafe fn switch_tab(hwnd: HWND, tab: usize) {
    ACTIVE_TAB.store(tab, Ordering::SeqCst);
    if let Some(m) = TAB_CTRLS.get() {
        if let Ok(list) = m.lock() {
            for &(t, raw) in list.iter() {
                let h = HWND(raw as *mut c_void);
                let _ = ShowWindow(h, if t == tab { SW_SHOW } else { SW_HIDE });
            }
        }
    }
    for i in 0..NAV_COUNT as i32 {
        if let Ok(btn) = GetDlgItem(hwnd, ID_NAV_BASE + i) {
            let _ = InvalidateRect(btn, None, true);
        }
    }
    let _ = InvalidateRect(hwnd, None, true);
}

fn theme_color_get(t: &ThemeConfig, idx: usize) -> [u8; 3] {
    match idx {
        0 => t.text,
        1 => t.highlight,
        2 => t.dim,
        3 => t.accent,
        4 => t.cyan,
        5 => t.primary,
        6 => t.warn,
        7 => t.hot,
        8 => t.net,
        _ => t.audio,
    }
}

fn theme_color_set(t: &mut ThemeConfig, idx: usize, c: [u8; 3]) {
    t.preset = "custom".into();
    match idx {
        0 => t.text = c,
        1 => t.highlight = c,
        2 => t.dim = c,
        3 => t.accent = c,
        4 => t.cyan = c,
        5 => t.primary = c,
        6 => t.warn = c,
        7 => t.hot = c,
        8 => t.net = c,
        _ => t.audio = c,
    }
}

unsafe fn populate_ui_from_cfg(hwnd: HWND, cfg: &AppConfig) {
    UI_READY.store(false, Ordering::SeqCst);

    // Tab 0
    set_combo(
        hwnd,
        ID_BG_COMBO,
        match cfg.appearance.bg_source.as_str() {
            "image" => 1,
            "black" => 2,
            _ => 0,
        },
    );
    set_text(hwnd, ID_IMG_EDIT, &cfg.appearance.wallpaper_path);
    set_checked(hwnd, ID_ACRYLIC_CHK, cfg.appearance.acrylic_enabled);
    set_combo(
        hwnd,
        ID_SCOPE_COMBO,
        if cfg.appearance.acrylic_scope == "modules" {
            1
        } else {
            0
        },
    );
    let tint_pct = (cfg.appearance.acrylic_tint_alpha * 100.0).round() as i32;
    set_slider(hwnd, ID_TINT_SLIDER, tint_pct.clamp(0, 95));
    set_text(hwnd, ID_TINT_VAL, &format!("{}%", tint_pct));
    let blur_px = cfg.appearance.acrylic_blur.round() as i32;
    set_slider(hwnd, ID_BLUR_SLIDER, blur_px.clamp(0, 24));
    set_text(hwnd, ID_BLUR_VAL, &format!("{} px", blur_px));
    let fg_pct = (cfg.appearance.fg_opacity * 100.0).round() as i32;
    set_slider(hwnd, ID_FG_SLIDER, fg_pct.clamp(20, 100));
    set_text(hwnd, ID_FG_VAL, &format!("{}%", fg_pct));
    set_combo(
        hwnd,
        ID_FONT_COMBO,
        match cfg.appearance.font_preset.as_str() {
            "CascadiaCode" => 1,
            "Consolas" => 2,
            "CourierNew" => 3,
            _ => 0,
        },
    );
    set_checked(hwnd, ID_VHS_CHK, cfg.vhs_scanlines);

    // Tab 1 & Tab 2 (Logo preset synced in both combos)
    let logo_idx = match cfg.screenfetch.logo_preset.as_str() {
        "arch" => 1,
        "minimal" => 2,
        "custom" => 3,
        "none" => 4,
        "canvas" => 5,
        _ => 0,
    };
    set_combo(hwnd, ID_LOGO_COMBO, logo_idx);
    set_combo(hwnd, ID_ICON_PRESET_COMBO, logo_idx);
    set_text(
        hwnd,
        ID_ICON_EDIT,
        &cfg.screenfetch.custom_logo.replace('\n', "\r\n"),
    );
    set_checked(hwnd, ID_SF_OS_CHK, cfg.screenfetch.show_os);
    set_checked(hwnd, ID_SF_HOST_CHK, cfg.screenfetch.show_host);
    set_checked(hwnd, ID_SF_KERN_CHK, cfg.screenfetch.show_kernel);
    set_checked(hwnd, ID_SF_CPU_CHK, cfg.screenfetch.show_cpu);
    set_checked(hwnd, ID_SF_GPU_CHK, cfg.screenfetch.show_gpu);
    set_checked(hwnd, ID_SF_MEM_CHK, cfg.screenfetch.show_memory);
    set_checked(hwnd, ID_SF_DISK_CHK, cfg.screenfetch.show_disk);
    set_checked(hwnd, ID_SF_SHELL_CHK, cfg.screenfetch.show_shell);
    set_text(hwnd, ID_DISK_EDIT, &cfg.screenfetch.disk_letter);
    set_text(hwnd, ID_USERHOST_EDIT, &cfg.user_host_override);
    set_text(hwnd, ID_OS_OVR_EDIT, &cfg.screenfetch.os_override);
    set_text(hwnd, ID_HOST_OVR_EDIT, &cfg.screenfetch.host_override);
    set_text(hwnd, ID_CPU_OVR_EDIT, &cfg.screenfetch.cpu_override);
    set_text(hwnd, ID_GPU_OVR_EDIT, &cfg.screenfetch.gpu_override);

    // Tab 2
    set_checked(hwnd, ID_CLOCK_CHK, cfg.clocks.show);
    set_checked(hwnd, ID_CLOCK_12H_CHK, cfg.clocks.use_12h);
    let clk_ids = [
        (ID_CLK0_CHK, ID_CLK0_LBL, ID_CLK0_OFF),
        (ID_CLK1_CHK, ID_CLK1_LBL, ID_CLK1_OFF),
        (ID_CLK2_CHK, ID_CLK2_LBL, ID_CLK2_OFF),
    ];
    for (i, &(c_id, l_id, o_id)) in clk_ids.iter().enumerate() {
        if let Some(it) = cfg.clocks.items.get(i) {
            set_checked(hwnd, c_id, it.enabled);
            set_text(hwnd, l_id, &it.label);
            set_text(hwnd, o_id, &format!("{}", it.utc_offset_hours));
        } else {
            set_checked(hwnd, c_id, false);
            set_text(hwnd, l_id, "");
            set_text(hwnd, o_id, "0");
        }
    }
    let tmr_ids = [
        (ID_TMR0_CHK, ID_TMR0_LBL, ID_TMR0_DATE),
        (ID_TMR1_CHK, ID_TMR1_LBL, ID_TMR1_DATE),
    ];
    for (i, &(c_id, l_id, d_id)) in tmr_ids.iter().enumerate() {
        if let Some(it) = cfg.timers.get(i) {
            set_checked(hwnd, c_id, it.enabled);
            set_text(hwnd, l_id, &it.label);
            set_text(hwnd, d_id, &it.date);
        } else {
            set_checked(hwnd, c_id, false);
            set_text(hwnd, l_id, "");
            set_text(hwnd, d_id, "");
        }
    }
    set_checked(hwnd, ID_AUDIO_CHK, cfg.audio.show);
    let sens = (cfg.audio.sensitivity * 100.0).round() as i32;
    set_slider(hwnd, ID_AUDIO_SENS_SLIDER, sens.clamp(30, 300));
    set_text(hwnd, ID_AUDIO_SENS_VAL, &format!("{:.2}x", sens as f32 / 100.0));

    // Tab 4 (All 11 individual module switches + Top bar center mode)
    set_combo(
        hwnd,
        ID_TOPBAR_CENTER_COMBO,
        match cfg.modules.top_bar_center_mode.as_str() {
            "music" => 1,
            "calendar" => 2,
            "alerts" => 3,
            "tips" => 4,
            "off" => 5,
            _ => 0,
        },
    );
    set_checked(hwnd, ID_TOPBAR_CHK, cfg.modules.show_top_bar);
    set_checked(hwnd, ID_SF_MOD_CHK, cfg.modules.show_screenfetch);
    set_checked(hwnd, ID_MOD_CLOCK_CHK, cfg.clocks.show);
    set_checked(hwnd, ID_MOD_AUDIO_CHK, cfg.audio.show);
    set_checked(hwnd, ID_CPU_CHK, cfg.modules.show_cpu);
    set_checked(hwnd, ID_GPU_CHK, cfg.modules.show_gpu);
    set_checked(hwnd, ID_APPS_CHK, cfg.modules.show_apps);
    set_checked(hwnd, ID_MEM_CHK, cfg.modules.show_mem);
    set_checked(hwnd, ID_NET_CHK, cfg.modules.show_net);
    set_checked(hwnd, ID_NL_CHK, cfg.note_left.show);
    set_checked(hwnd, ID_NR_CHK, cfg.note_right.show);
    set_text(hwnd, ID_MAX_APPS_EDIT, &cfg.modules.max_apps.to_string());
    set_text(hwnd, ID_NET_FLT_EDIT, &cfg.modules.net_interface_filter);
    set_text(hwnd, ID_NL_TITLE_EDIT, &cfg.note_left.title);
    set_text(hwnd, ID_NOTE_L_EDIT, &cfg.note_left.content.replace('\n', "\r\n"));
    set_text(hwnd, ID_NR_TITLE_EDIT, &cfg.note_right.title);
    set_text(hwnd, ID_NOTE_R_EDIT, &cfg.note_right.content.replace('\n', "\r\n"));

    // Tab 4
    set_combo(
        hwnd,
        ID_THEME_COMBO,
        match cfg.theme.preset.as_str() {
            "tokyo" => 1,
            "cyberpunk" => 2,
            "gruvbox" => 3,
            "aperture" => 4,
            "custom" => 5,
            _ => 0,
        },
    );
    let ref_ms = (cfg.refresh_ms as i32).clamp(500, 3000);
    set_slider(hwnd, ID_REFRESH_SLIDER, ref_ms);
    set_text(hwnd, ID_REFRESH_VAL, &format!("{} ms", ref_ms));
    set_checked(hwnd, ID_STARTUP_CHK, is_startup_enabled());
    for i in 0..10 {
        if let Ok(btn) = GetDlgItem(hwnd, ID_COL_BASE + i) {
            let _ = InvalidateRect(btn, None, true);
        }
    }

    UI_READY.store(true, Ordering::SeqCst);
}

unsafe fn apply_and_save(hwnd: HWND, reason: &str) {
    if let Some(lock) = CFG_STATE.get() {
        if let Ok(mut cfg) = lock.lock() {
            // Tab 0
            cfg.appearance.bg_source = match combo_idx(hwnd, ID_BG_COMBO) {
                0 => "wallpaper_engine",
                1 => "image",
                _ => "black",
            }
            .into();
            cfg.appearance.wallpaper_path = get_text(hwnd, ID_IMG_EDIT).trim().into();
            cfg.appearance.acrylic_enabled = is_checked(hwnd, ID_ACRYLIC_CHK);
            cfg.appearance.acrylic_scope = match combo_idx(hwnd, ID_SCOPE_COMBO) {
                0 => "fullscreen",
                _ => "modules",
            }
            .into();
            cfg.appearance.acrylic_tint_alpha =
                (slider_pos(hwnd, ID_TINT_SLIDER) as f32 / 100.0).clamp(0.0, 0.95);
            cfg.appearance.acrylic_blur =
                (slider_pos(hwnd, ID_BLUR_SLIDER) as f32).clamp(0.0, 24.0);
            cfg.appearance.fg_opacity =
                (slider_pos(hwnd, ID_FG_SLIDER) as f32 / 100.0).clamp(0.2, 1.0);
            cfg.appearance.font_preset = match combo_idx(hwnd, ID_FONT_COMBO) {
                1 => "CascadiaCode",
                2 => "Consolas",
                3 => "CourierNew",
                _ => "CascadiaMono",
            }
            .into();
            cfg.vhs_scanlines = is_checked(hwnd, ID_VHS_CHK);

            // Tab 1 & Tab 2
            cfg.screenfetch.logo_preset = match combo_idx(hwnd, ID_LOGO_COMBO) {
                1 => "arch",
                2 => "minimal",
                3 => "custom",
                4 => "none",
                5 => "canvas",
                _ => "win11",
            }
            .into();
            cfg.screenfetch.custom_logo = get_text(hwnd, ID_ICON_EDIT).replace("\r\n", "\n");
            cfg.screenfetch.show_os = is_checked(hwnd, ID_SF_OS_CHK);
            cfg.screenfetch.show_host = is_checked(hwnd, ID_SF_HOST_CHK);
            cfg.screenfetch.show_kernel = is_checked(hwnd, ID_SF_KERN_CHK);
            cfg.screenfetch.show_cpu = is_checked(hwnd, ID_SF_CPU_CHK);
            cfg.screenfetch.show_gpu = is_checked(hwnd, ID_SF_GPU_CHK);
            cfg.screenfetch.show_memory = is_checked(hwnd, ID_SF_MEM_CHK);
            cfg.screenfetch.show_disk = is_checked(hwnd, ID_SF_DISK_CHK);
            cfg.screenfetch.show_shell = is_checked(hwnd, ID_SF_SHELL_CHK);
            let dl = get_text(hwnd, ID_DISK_EDIT).trim().to_string();
            if !dl.is_empty() {
                cfg.screenfetch.disk_letter = dl;
            }
            cfg.user_host_override = get_text(hwnd, ID_USERHOST_EDIT).trim().into();
            cfg.screenfetch.os_override = get_text(hwnd, ID_OS_OVR_EDIT).trim().into();
            cfg.screenfetch.host_override = get_text(hwnd, ID_HOST_OVR_EDIT).trim().into();
            cfg.screenfetch.cpu_override = get_text(hwnd, ID_CPU_OVR_EDIT).trim().into();
            cfg.screenfetch.gpu_override = get_text(hwnd, ID_GPU_OVR_EDIT).trim().into();

            // Tab 2
            cfg.clocks.show = is_checked(hwnd, ID_CLOCK_CHK);
            cfg.clocks.use_12h = is_checked(hwnd, ID_CLOCK_12H_CHK);
            let clk_ids = [
                (ID_CLK0_CHK, ID_CLK0_LBL, ID_CLK0_OFF),
                (ID_CLK1_CHK, ID_CLK1_LBL, ID_CLK1_OFF),
                (ID_CLK2_CHK, ID_CLK2_LBL, ID_CLK2_OFF),
            ];
            let mut new_clks = Vec::new();
            for &(c_id, l_id, o_id) in &clk_ids {
                let lbl = get_text(hwnd, l_id).trim().to_string();
                let off = get_text(hwnd, o_id).trim().parse::<f32>().unwrap_or(0.0);
                if !lbl.is_empty() {
                    new_clks.push(ClockItem {
                        label: lbl,
                        utc_offset_hours: off.clamp(-12.0, 14.0),
                        enabled: is_checked(hwnd, c_id),
                    });
                }
            }
            if !new_clks.is_empty() {
                cfg.clocks.items = new_clks;
            }
            let tmr_ids = [
                (ID_TMR0_CHK, ID_TMR0_LBL, ID_TMR0_DATE),
                (ID_TMR1_CHK, ID_TMR1_LBL, ID_TMR1_DATE),
            ];
            let mut new_tmrs = Vec::new();
            for &(c_id, l_id, d_id) in &tmr_ids {
                let lbl = get_text(hwnd, l_id).trim().to_string();
                let dt = get_text(hwnd, d_id).trim().to_string();
                if !lbl.is_empty() && !dt.is_empty() {
                    new_tmrs.push(TimerItem {
                        label: lbl,
                        date: dt,
                        enabled: is_checked(hwnd, c_id),
                    });
                }
            }
            cfg.timers = new_tmrs;
            cfg.audio.show = is_checked(hwnd, ID_AUDIO_CHK);
            cfg.audio.sensitivity =
                (slider_pos(hwnd, ID_AUDIO_SENS_SLIDER) as f32 / 100.0).clamp(0.3, 3.0);

            // Tab 4 (All 11 individual module switches + Top bar center mode)
            cfg.modules.top_bar_center_mode = match combo_idx(hwnd, ID_TOPBAR_CENTER_COMBO) {
                1 => "music",
                2 => "calendar",
                3 => "alerts",
                4 => "tips",
                5 => "off",
                _ => "auto",
            }
            .into();
            cfg.modules.show_top_bar = is_checked(hwnd, ID_TOPBAR_CHK);
            cfg.modules.show_screenfetch = is_checked(hwnd, ID_SF_MOD_CHK);
            cfg.modules.show_cpu = is_checked(hwnd, ID_CPU_CHK);
            cfg.modules.show_gpu = is_checked(hwnd, ID_GPU_CHK);
            cfg.modules.show_apps = is_checked(hwnd, ID_APPS_CHK);
            cfg.modules.show_mem = is_checked(hwnd, ID_MEM_CHK);
            cfg.modules.show_net = is_checked(hwnd, ID_NET_CHK);
            if let Ok(v) = get_text(hwnd, ID_MAX_APPS_EDIT).trim().parse::<usize>() {
                cfg.modules.max_apps = v.clamp(1, 10);
            }
            cfg.modules.net_interface_filter = get_text(hwnd, ID_NET_FLT_EDIT).trim().into();
            cfg.note_left.show = is_checked(hwnd, ID_NL_CHK);
            let nlt = get_text(hwnd, ID_NL_TITLE_EDIT).trim().to_string();
            if !nlt.is_empty() {
                cfg.note_left.title = nlt;
            }
            cfg.note_left.content = get_text(hwnd, ID_NOTE_L_EDIT).replace("\r\n", "\n");
            cfg.note_right.show = is_checked(hwnd, ID_NR_CHK);
            let nrt = get_text(hwnd, ID_NR_TITLE_EDIT).trim().to_string();
            if !nrt.is_empty() {
                cfg.note_right.title = nrt;
            }
            cfg.note_right.content = get_text(hwnd, ID_NOTE_R_EDIT).replace("\r\n", "\n");

            // Tab 4
            let ref_ms = (slider_pos(hwnd, ID_REFRESH_SLIDER) as u64).clamp(500, 3000);
            cfg.refresh_ms = (ref_ms / 50) * 50;

            let now = Local::now().format("%H:%M:%S");
            match save_config(&cfg) {
                Ok(()) => set_status(hwnd, &format!("✓ {} ({})", reason, now)),
                Err(e) => set_status(hwnd, &format!("× 保存失败: {}", e)),
            }
        }
    }
}

unsafe fn draw_owner_button(dis: &DRAWITEMSTRUCT) {
    let hdc: HDC = dis.hDC;
    let rc = dis.rcItem;
    let id = dis.CtlID as i32;
    let Some(br) = BRUSHES.get() else { return };

    let _ = SetBkMode(hdc, TRANSPARENT);

    // 1. Sidebar Nav Buttons
    if (ID_NAV_BASE..ID_NAV_BASE + NAV_COUNT as i32).contains(&id) {
        let idx = (id - ID_NAV_BASE) as usize;
        let active = ACTIVE_TAB.load(Ordering::SeqCst) == idx;
        let bg = CreateSolidBrush(if active { C_BG_NAV_ACT } else { C_BG_SIDEBAR });
        let _ = FillRect(hdc, &rc, bg);
        let _ = DeleteObject(bg);

        if active {
            let bar = RECT {
                left: rc.left,
                top: rc.top + 6,
                right: rc.left + 3,
                bottom: rc.bottom - 6,
            };
            let ab = CreateSolidBrush(C_ACCENT);
            let _ = FillRect(hdc, &bar, ab);
            let _ = DeleteObject(ab);
        }

        SelectObject(hdc, if active { br.font_bold } else { br.font_ui });
        SetTextColor(hdc, if active { C_TEXT } else { C_DIM });
        let mut tr = RECT {
            left: rc.left + 16,
            top: rc.top,
            right: rc.right - 8,
            bottom: rc.bottom,
        };
        let mut wide: Vec<u16> = NAV_TITLES[idx].encode_utf16().collect();
        let _ = DrawTextW(hdc, &mut wide, &mut tr, DT_LEFT | DT_VCENTER | DT_SINGLELINE);
        return;
    }

    // 2. Color Swatch Buttons
    if (ID_COL_BASE..ID_COL_BASE + 10).contains(&id) {
        let idx = (id - ID_COL_BASE) as usize;
        let col = CFG_STATE
            .get()
            .and_then(|m| m.lock().ok())
            .map(|c| theme_color_get(&c.theme, idx))
            .unwrap_or([128, 128, 128]);
        let bg = CreateSolidBrush(C_BG_INPUT);
        let _ = FillRect(hdc, &rc, bg);
        let _ = DeleteObject(bg);

        let bdr = CreateSolidBrush(C_BORDER);
        let _ = FrameRect(hdc, &rc, bdr);
        let _ = DeleteObject(bdr);

        let sw = RECT {
            left: rc.left + 6,
            top: rc.top + 6,
            right: rc.left + 26,
            bottom: rc.bottom - 6,
        };
        let sw_br = CreateSolidBrush(rgb(col[0], col[1], col[2]));
        let _ = FillRect(hdc, &sw, sw_br);
        let _ = DeleteObject(sw_br);

        SelectObject(hdc, br.font_small);
        SetTextColor(hdc, C_TEXT);
        let mut tr = RECT {
            left: rc.left + 32,
            top: rc.top,
            right: rc.right - 4,
            bottom: rc.bottom,
        };
        let mut wide: Vec<u16> = COLOR_LABELS[idx].encode_utf16().collect();
        let _ = DrawTextW(hdc, &mut wide, &mut tr, DT_LEFT | DT_VCENTER | DT_SINGLELINE);
        return;
    }

    // 2b. ASCII Symbol Quick-Insert Buttons
    if (ID_SYM_BASE..ID_SYM_BASE + ASCII_SYMBOLS.len() as i32).contains(&id) {
        let idx = (id - ID_SYM_BASE) as usize;
        let pen = CreatePen(PS_SOLID, 1, C_BORDER);
        let fill = CreateSolidBrush(C_BG_INPUT);
        let old_pen = SelectObject(hdc, pen);
        let old_br = SelectObject(hdc, fill);
        let _ = RoundRect(hdc, rc.left, rc.top, rc.right, rc.bottom, 4, 4);
        SelectObject(hdc, old_pen);
        SelectObject(hdc, old_br);
        let _ = DeleteObject(pen);
        let _ = DeleteObject(fill);
        SelectObject(hdc, br.font_mono);
        SetTextColor(hdc, C_ACCENT);
        let mut tr = rc;
        let mut wide: Vec<u16> = ASCII_SYMBOLS[idx].encode_utf16().collect();
        let _ = DrawTextW(hdc, &mut wide, &mut tr, DT_CENTER | DT_VCENTER | DT_SINGLELINE);
        return;
    }

    // 2c. Dynamic Component Variable Insert Buttons
    if (ID_VAR_BASE..ID_VAR_BASE + CANVAS_VARS.len() as i32).contains(&id) {
        let idx = (id - ID_VAR_BASE) as usize;
        let pen = CreatePen(PS_SOLID, 1, C_BORDER);
        let fill = CreateSolidBrush(C_BG_NAV_ACT);
        let old_pen = SelectObject(hdc, pen);
        let old_br = SelectObject(hdc, fill);
        let _ = RoundRect(hdc, rc.left, rc.top, rc.right, rc.bottom, 4, 4);
        SelectObject(hdc, old_pen);
        SelectObject(hdc, old_br);
        let _ = DeleteObject(pen);
        let _ = DeleteObject(fill);
        SelectObject(hdc, br.font_small);
        SetTextColor(hdc, C_SUCCESS);
        let mut tr = rc;
        let mut wide: Vec<u16> = CANVAS_VARS[idx].encode_utf16().collect();
        let _ = DrawTextW(hdc, &mut wide, &mut tr, DT_CENTER | DT_VCENTER | DT_SINGLELINE);
        return;
    }

    // 3. Modern Action Buttons
    let is_primary = id == ID_SAVE_BTN;
    let fill_col = if is_primary { C_ACCENT } else { C_BG_BTN };
    let txt_col = if is_primary { rgb(14, 18, 26) } else { C_TEXT };
    let pen = CreatePen(PS_SOLID, 1, if is_primary { C_ACCENT } else { C_BORDER });
    let fill = CreateSolidBrush(fill_col);
    let old_pen = SelectObject(hdc, pen);
    let old_br = SelectObject(hdc, fill);
    let _ = RoundRect(hdc, rc.left, rc.top, rc.right, rc.bottom, 6, 6);
    SelectObject(hdc, old_pen);
    SelectObject(hdc, old_br);
    let _ = DeleteObject(pen);
    let _ = DeleteObject(fill);

    let mut buf = [0u16; 128];
    let len = GetWindowTextW(dis.hwndItem, &mut buf);
    SelectObject(hdc, if is_primary { br.font_bold } else { br.font_ui });
    SetTextColor(hdc, txt_col);
    let mut tr = rc;
    let _ = DrawTextW(
        hdc,
        &mut buf[..len as usize],
        &mut tr,
        DT_CENTER | DT_VCENTER | DT_SINGLELINE,
    );
}

unsafe extern "system" fn settings_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let hdc = BeginPaint(hwnd, &mut ps);
            if let Some(br) = BRUSHES.get() {
                // Sidebar background
                let sb_rc = RECT {
                    left: 0,
                    top: 0,
                    right: 146,
                    bottom: 600,
                };
                let _ = FillRect(hdc, &sb_rc, br.bg_sidebar);

                // Bottom bar background
                let bot_rc = RECT {
                    left: 0,
                    top: 472,
                    right: 720,
                    bottom: 600,
                };
                let _ = FillRect(hdc, &bot_rc, br.bg_sidebar);

                // Subtle divider lines
                let pen = CreatePen(PS_SOLID, 1, C_BORDER);
                let old = SelectObject(hdc, pen);
                let _ = MoveToEx(hdc, 146, 0, None);
                let _ = LineTo(hdc, 146, 472);
                let _ = MoveToEx(hdc, 0, 472, None);
                let _ = LineTo(hdc, 720, 472);
                SelectObject(hdc, old);
                let _ = DeleteObject(pen);
            }
            let _ = EndPaint(hwnd, &ps);
            LRESULT(0)
        }
        WM_CTLCOLORSTATIC | WM_CTLCOLORBTN => {
            let hdc = HDC(wparam.0 as *mut c_void);
            let ctrl = HWND(lparam.0 as *mut c_void);
            if let Some(br) = BRUSHES.get() {
                let is_status = GetDlgItem(hwnd, ID_STATUS_LBL).ok() == Some(ctrl);
                let is_live = GetDlgItem(hwnd, ID_LIVE_CHK).ok() == Some(ctrl);
                SetTextColor(hdc, if is_status { C_SUCCESS } else { C_TEXT });
                if is_status || is_live {
                    SetBkColor(hdc, C_BG_SIDEBAR);
                    return LRESULT(br.bg_sidebar.0 as isize);
                }
                SetBkColor(hdc, C_BG_MAIN);
                return LRESULT(br.bg_main.0 as isize);
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_CTLCOLOREDIT | WM_CTLCOLORLISTBOX => {
            let hdc = HDC(wparam.0 as *mut c_void);
            if let Some(br) = BRUSHES.get() {
                SetTextColor(hdc, C_TEXT);
                SetBkColor(hdc, C_BG_INPUT);
                return LRESULT(br.bg_input.0 as isize);
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_DRAWITEM => {
            let dis = &*(lparam.0 as *const DRAWITEMSTRUCT);
            draw_owner_button(dis);
            LRESULT(1)
        }
        WM_HSCROLL => {
            if UI_READY.load(Ordering::SeqCst) {
                let ctrl = HWND(lparam.0 as *mut c_void);
                if GetDlgItem(hwnd, ID_TINT_SLIDER).ok() == Some(ctrl) {
                    set_text(hwnd, ID_TINT_VAL, &format!("{}%", slider_pos(hwnd, ID_TINT_SLIDER)));
                } else if GetDlgItem(hwnd, ID_BLUR_SLIDER).ok() == Some(ctrl) {
                    set_text(hwnd, ID_BLUR_VAL, &format!("{} px", slider_pos(hwnd, ID_BLUR_SLIDER)));
                } else if GetDlgItem(hwnd, ID_FG_SLIDER).ok() == Some(ctrl) {
                    set_text(hwnd, ID_FG_VAL, &format!("{}%", slider_pos(hwnd, ID_FG_SLIDER)));
                } else if GetDlgItem(hwnd, ID_AUDIO_SENS_SLIDER).ok() == Some(ctrl) {
                    let v = slider_pos(hwnd, ID_AUDIO_SENS_SLIDER) as f32 / 100.0;
                    set_text(hwnd, ID_AUDIO_SENS_VAL, &format!("{:.2}x", v));
                } else if GetDlgItem(hwnd, ID_REFRESH_SLIDER).ok() == Some(ctrl) {
                    let v = (slider_pos(hwnd, ID_REFRESH_SLIDER) / 50) * 50;
                    set_text(hwnd, ID_REFRESH_VAL, &format!("{} ms", v));
                }
                if is_checked(hwnd, ID_LIVE_CHK) {
                    let _ = SetTimer(hwnd, TIMER_DEBOUNCE_SAVE, 80, None);
                }
            }
            LRESULT(0)
        }
        WM_TIMER => {
            if wparam.0 == TIMER_DEBOUNCE_SAVE {
                let _ = KillTimer(hwnd, TIMER_DEBOUNCE_SAVE);
                if UI_READY.load(Ordering::SeqCst) && is_checked(hwnd, ID_LIVE_CHK) {
                    apply_and_save(hwnd, "已实时应用到桌面");
                }
            }
            LRESULT(0)
        }
        WM_COMMAND => {
            let id = (wparam.0 & 0xFFFF) as i32;
            let code = ((wparam.0 >> 16) & 0xFFFF) as u32;
            let live = UI_READY.load(Ordering::SeqCst) && is_checked(hwnd, ID_LIVE_CHK);

            if (ID_NAV_BASE..ID_NAV_BASE + NAV_COUNT as i32).contains(&id) && code == BN_CLICKED {
                switch_tab(hwnd, (id - ID_NAV_BASE) as usize);
                return LRESULT(0);
            }

            if (ID_SYM_BASE..ID_SYM_BASE + ASCII_SYMBOLS.len() as i32).contains(&id)
                && code == BN_CLICKED
            {
                let idx = (id - ID_SYM_BASE) as usize;
                if let Ok(ed) = GetDlgItem(hwnd, ID_ICON_EDIT) {
                    let h = HSTRING::from(ASCII_SYMBOLS[idx]);
                    let _ = SendMessageW(ed, EM_REPLACESEL, WPARAM(1), LPARAM(h.as_ptr() as isize));
                }
                let cur = combo_idx(hwnd, ID_LOGO_COMBO);
                if cur != 3 && cur != 5 {
                    set_combo(hwnd, ID_LOGO_COMBO, 3);
                    set_combo(hwnd, ID_ICON_PRESET_COMBO, 3);
                }
                if live {
                    apply_and_save(hwnd, "已插入符号并实时更新");
                }
                return LRESULT(0);
            }

            if (ID_VAR_BASE..ID_VAR_BASE + CANVAS_VARS.len() as i32).contains(&id)
                && code == BN_CLICKED
            {
                let idx = (id - ID_VAR_BASE) as usize;
                if let Ok(ed) = GetDlgItem(hwnd, ID_ICON_EDIT) {
                    let h = HSTRING::from(CANVAS_VARS[idx]);
                    let _ = SendMessageW(ed, EM_REPLACESEL, WPARAM(1), LPARAM(h.as_ptr() as isize));
                }
                set_combo(hwnd, ID_LOGO_COMBO, 5);
                set_combo(hwnd, ID_ICON_PRESET_COMBO, 5);
                if live {
                    apply_and_save(hwnd, "已插入组件变量并切至自由画布");
                }
                return LRESULT(0);
            }

            if (ID_COL_BASE..ID_COL_BASE + 10).contains(&id) && code == BN_CLICKED {
                let idx = (id - ID_COL_BASE) as usize;
                let cur = CFG_STATE
                    .get()
                    .and_then(|m| m.lock().ok())
                    .map(|c| theme_color_get(&c.theme, idx))
                    .unwrap_or([255, 255, 255]);
                if let Ok(mut cust) = CUSTOM_COLORS
                    .get_or_init(|| Mutex::new([COLORREF(0); 16]))
                    .lock()
                {
                    let mut cc = CHOOSECOLORW {
                        lStructSize: size_of::<CHOOSECOLORW>() as u32,
                        hwndOwner: hwnd,
                        rgbResult: rgb(cur[0], cur[1], cur[2]),
                        lpCustColors: cust.as_mut_ptr(),
                        Flags: CC_FULLOPEN | CC_RGBINIT,
                        ..Default::default()
                    };
                    if ChooseColorW(&mut cc).as_bool() {
                        let r = (cc.rgbResult.0 & 0xFF) as u8;
                        let g = ((cc.rgbResult.0 >> 8) & 0xFF) as u8;
                        let b = ((cc.rgbResult.0 >> 16) & 0xFF) as u8;
                        if let Some(lock) = CFG_STATE.get() {
                            if let Ok(mut cfg) = lock.lock() {
                                theme_color_set(&mut cfg.theme, idx, [r, g, b]);
                            }
                        }
                        set_combo(hwnd, ID_THEME_COMBO, 5);
                        if let Ok(btn) = GetDlgItem(hwnd, id) {
                            let _ = InvalidateRect(btn, None, true);
                        }
                        if live {
                            apply_and_save(hwnd, "自定义配色已实时应用");
                        }
                    }
                }
                return LRESULT(0);
            }

            match id {
                ID_IMG_BROWSE if code == BN_CLICKED => {
                    if let Some(p) = tray::pick_file_dialog(
                        "选择底层壁纸图片",
                        &[
                            ("图片文件 (*.png;*.jpg;*.jpeg;*.webp)", "*.png;*.jpg;*.jpeg;*.webp"),
                            ("所有文件 (*.*)", "*.*"),
                        ],
                    ) {
                        set_text(hwnd, ID_IMG_EDIT, &p);
                        if live {
                            apply_and_save(hwnd, "壁纸路径已实时应用");
                        }
                    }
                }
                ID_IMG_CLEAR if code == BN_CLICKED => {
                    set_text(hwnd, ID_IMG_EDIT, "");
                    if live {
                        apply_and_save(hwnd, "已切换为系统默认壁纸");
                    }
                }
                ID_JSON_BTN if code == BN_CLICKED => {
                    let _ = Command::new("notepad.exe").arg(config_path()).spawn();
                }
                ID_RESET_BTN if code == BN_CLICKED => {
                    let def = AppConfig::default();
                    if let Some(lock) = CFG_STATE.get() {
                        if let Ok(mut cfg) = lock.lock() {
                            *cfg = def.clone();
                        }
                    }
                    populate_ui_from_cfg(hwnd, &def);
                    apply_and_save(hwnd, "已恢复默认配置并应用");
                }
                ID_STARTUP_CHK if code == BN_CLICKED => {
                    if UI_READY.load(Ordering::SeqCst) {
                        let on = is_checked(hwnd, ID_STARTUP_CHK);
                        let ok = set_startup_enabled(on);
                        set_status(
                            hwnd,
                            if ok {
                                if on {
                                    "✓ 已开启开机自动启动"
                                } else {
                                    "✓ 已关闭开机自动启动"
                                }
                            } else {
                                "× 开机启动项写入失败"
                            },
                        );
                    }
                }
                ID_THEME_COMBO if code == CBN_SELCHANGE => {
                    if UI_READY.load(Ordering::SeqCst) {
                        let preset = match combo_idx(hwnd, ID_THEME_COMBO) {
                            1 => "tokyo",
                            2 => "cyberpunk",
                            3 => "gruvbox",
                            4 => "aperture",
                            5 => "custom",
                            _ => "btop",
                        };
                        if preset != "custom" {
                            if let Some(lock) = CFG_STATE.get() {
                                if let Ok(mut cfg) = lock.lock() {
                                    cfg.theme = ThemeConfig::from_preset(preset);
                                }
                            }
                            for i in 0..10 {
                                if let Ok(btn) = GetDlgItem(hwnd, ID_COL_BASE + i) {
                                    let _ = InvalidateRect(btn, None, true);
                                }
                            }
                        }
                        if live {
                            apply_and_save(hwnd, "配色主题已实时应用");
                        }
                    }
                }
                ID_SAVE_BTN if code == BN_CLICKED => {
                    let _ = KillTimer(hwnd, TIMER_DEBOUNCE_SAVE);
                    apply_and_save(hwnd, "配置已保存并应用");
                }
                ID_LIVE_CHK if code == BN_CLICKED => {
                    if UI_READY.load(Ordering::SeqCst) {
                        if is_checked(hwnd, ID_LIVE_CHK) {
                            apply_and_save(hwnd, "实时更新已开启并同步");
                        } else {
                            let _ = KillTimer(hwnd, TIMER_DEBOUNCE_SAVE);
                            set_status(hwnd, "实时更新已暂停（点击“立即保存”生效）");
                        }
                    }
                }
                ID_LOGO_COMBO if code == CBN_SELCHANGE => {
                    let sel = combo_idx(hwnd, ID_LOGO_COMBO);
                    set_combo(hwnd, ID_ICON_PRESET_COMBO, sel);
                    if live {
                        apply_and_save(hwnd, "已实时应用到桌面");
                    }
                }
                ID_ICON_PRESET_COMBO if code == CBN_SELCHANGE => {
                    let sel = combo_idx(hwnd, ID_ICON_PRESET_COMBO);
                    set_combo(hwnd, ID_LOGO_COMBO, sel);
                    if live {
                        apply_and_save(hwnd, "图标预设已实时应用");
                    }
                }
                ID_ICON_EX_GRAD if code == BN_CLICKED => {
                    let sample = "@grad #00F0FF #FF2A6D\r\n██████  ██████\r\n██████  ██████\r\n██████  ██████\r\n\r\n██████  ██████\r\n██████  ██████\r\n██████  ██████";
                    set_text(hwnd, ID_ICON_EDIT, sample);
                    set_combo(hwnd, ID_LOGO_COMBO, 3);
                    set_combo(hwnd, ID_ICON_PRESET_COMBO, 3);
                    if live {
                        apply_and_save(hwnd, "竖向渐变示例已应用");
                    }
                }
                ID_ICON_EX_MULTI if code == BN_CLICKED => {
                    let sample = "{#F25022}██████  {#7FBA00}██████\r\n{#F25022}██████  {#7FBA00}██████\r\n{#F25022}██████  {#7FBA00}██████\r\n\r\n{#00A4EF}██████  {#FFB900}██████\r\n{#00A4EF}██████  {#FFB900}██████\r\n{#00A4EF}██████  {#FFB900}██████";
                    set_text(hwnd, ID_ICON_EDIT, sample);
                    set_combo(hwnd, ID_LOGO_COMBO, 3);
                    set_combo(hwnd, ID_ICON_PRESET_COMBO, 3);
                    if live {
                        apply_and_save(hwnd, "四色块示例已应用");
                    }
                }
                ID_ICON_EX_RAINBOW if code == BN_CLICKED => {
                    let sample = "@rainbow\r\n      ◢██◣\r\n    ◢██████◣\r\n  ◢██◤    ◥██◣\r\n ▐██▌  ★   ▐██▌\r\n  ◥██◣    ◢██◤\r\n    ◥██████◤\r\n      ◥██◤";
                    set_text(hwnd, ID_ICON_EDIT, sample);
                    set_combo(hwnd, ID_LOGO_COMBO, 3);
                    set_combo(hwnd, ID_ICON_PRESET_COMBO, 3);
                    if live {
                        apply_and_save(hwnd, "彩虹示例已应用");
                    }
                }
                ID_ICON_EX_CANVAS if code == BN_CLICKED => {
                    let sample = "{#00F0FF->#FF2A6D}┌──────────────────┐  {#FFB900}OS:{/}     {#E6EDF7}{OS:34}\r\n{#00F0FF->#FF2A6D}│    ◢██████◣      │  {#FFB900}Host:{/}   {#E6EDF7}{HOST:34}\r\n{#00F0FF->#FF2A6D}│  ◢██◤    ◥██◣    │  {#FFB900}Kernel:{/} {#E6EDF7}{KERNEL:34}\r\n{#00F0FF->#FF2A6D}│ ▐██▌  ★   ▐██▌   │  {#7DE098}CPU:{/}    {#E6EDF7}{CPU:34}\r\n{#00F0FF->#FF2A6D}│  ◥██◣    ◢██◤    │  {#7DE098}GPU:{/}    {#E6EDF7}{GPU:34}\r\n{#00F0FF->#FF2A6D}│    ◥██████◤      │  {#5CA8FF}MEM:{/}    {#E6EDF7}{MEM:34}\r\n{#00F0FF->#FF2A6D}│   > SF × BTOP    │  {#5CA8FF}Disk:{/}   {#E6EDF7}{DISK:34}\r\n{#00F0FF->#FF2A6D}└──────────────────┘  {#94A3B8}UP:{/} {#E6EDF7}{UPTIME}  {#94A3B8}IP:{/} {#E6EDF7}{IP}";
                    set_text(hwnd, ID_ICON_EDIT, sample);
                    set_combo(hwnd, ID_LOGO_COMBO, 5);
                    set_combo(hwnd, ID_ICON_PRESET_COMBO, 5);
                    if live {
                        apply_and_save(hwnd, "全框自由画布示例已应用");
                    }
                }
                ID_ICON_CLEAR if code == BN_CLICKED => {
                    set_text(hwnd, ID_ICON_EDIT, "");
                    if live {
                        apply_and_save(hwnd, "已清空自定义图标");
                    }
                }
                ID_ICON_EDIT if code == EN_CHANGE => {
                    if UI_READY.load(Ordering::SeqCst) {
                        let cur = combo_idx(hwnd, ID_LOGO_COMBO);
                        if cur != 3 && cur != 5 {
                            set_combo(hwnd, ID_LOGO_COMBO, 3);
                            set_combo(hwnd, ID_ICON_PRESET_COMBO, 3);
                        }
                        if live {
                            let _ = SetTimer(hwnd, TIMER_DEBOUNCE_SAVE, 180, None);
                        }
                    }
                }
                ID_BG_COMBO | ID_SCOPE_COMBO | ID_FONT_COMBO | ID_TOPBAR_CENTER_COMBO
                    if code == CBN_SELCHANGE =>
                {
                    if live {
                        apply_and_save(hwnd, "已实时应用到桌面");
                    }
                }
                ID_CLOCK_CHK if code == BN_CLICKED => {
                    set_checked(hwnd, ID_MOD_CLOCK_CHK, is_checked(hwnd, ID_CLOCK_CHK));
                    if live {
                        apply_and_save(hwnd, "已实时应用到桌面");
                    }
                }
                ID_MOD_CLOCK_CHK if code == BN_CLICKED => {
                    set_checked(hwnd, ID_CLOCK_CHK, is_checked(hwnd, ID_MOD_CLOCK_CHK));
                    if live {
                        apply_and_save(hwnd, "已实时应用到桌面");
                    }
                }
                ID_AUDIO_CHK if code == BN_CLICKED => {
                    set_checked(hwnd, ID_MOD_AUDIO_CHK, is_checked(hwnd, ID_AUDIO_CHK));
                    if live {
                        apply_and_save(hwnd, "已实时应用到桌面");
                    }
                }
                ID_MOD_AUDIO_CHK if code == BN_CLICKED => {
                    set_checked(hwnd, ID_AUDIO_CHK, is_checked(hwnd, ID_MOD_AUDIO_CHK));
                    if live {
                        apply_and_save(hwnd, "已实时应用到桌面");
                    }
                }
                ID_ACRYLIC_CHK | ID_VHS_CHK | ID_SF_OS_CHK | ID_SF_HOST_CHK | ID_SF_KERN_CHK
                | ID_SF_CPU_CHK | ID_SF_GPU_CHK | ID_SF_MEM_CHK | ID_SF_DISK_CHK
                | ID_SF_SHELL_CHK | ID_CLOCK_12H_CHK | ID_CLK0_CHK | ID_CLK1_CHK | ID_CLK2_CHK
                | ID_TMR0_CHK | ID_TMR1_CHK | ID_TOPBAR_CHK | ID_SF_MOD_CHK | ID_CPU_CHK
                | ID_GPU_CHK | ID_APPS_CHK | ID_MEM_CHK | ID_NET_CHK | ID_NL_CHK | ID_NR_CHK
                    if code == BN_CLICKED =>
                {
                    if live {
                        apply_and_save(hwnd, "已实时应用到桌面");
                    }
                }
                _ if code == EN_CHANGE && live => {
                    let _ = SetTimer(hwnd, TIMER_DEBOUNCE_SAVE, 180, None);
                }
                _ => {}
            }
            LRESULT(0)
        }
        WM_DESTROY => {
            let _ = KillTimer(hwnd, TIMER_DEBOUNCE_SAVE);
            PostQuitMessage(0);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

pub fn run_settings_window() {
    let (cfg, _) = load_or_create_config();
    let _ = CFG_STATE.set(Mutex::new(cfg.clone()));
    let _ = TAB_CTRLS.set(Mutex::new(Vec::new()));

    unsafe {
        enable_app_dark_mode();
        let icc = INITCOMMONCONTROLSEX {
            dwSize: size_of::<INITCOMMONCONTROLSEX>() as u32,
            dwICC: ICC_BAR_CLASSES,
        };
        let _ = InitCommonControlsEx(&icc);

        let bg_main = CreateSolidBrush(C_BG_MAIN);
        let bg_sidebar = CreateSolidBrush(C_BG_SIDEBAR);
        let bg_input = CreateSolidBrush(C_BG_INPUT);
        let font_ui = CreateFontW(
            -14,
            0,
            0,
            0,
            400,
            0,
            0,
            0,
            DEFAULT_CHARSET.0 as u32,
            OUT_DEFAULT_PRECIS.0 as u32,
            CLIP_DEFAULT_PRECIS.0 as u32,
            CLEARTYPE_QUALITY.0 as u32,
            (DEFAULT_PITCH.0 | FF_DONTCARE.0) as u32,
            w!("Microsoft YaHei UI"),
        );
        let font_bold = CreateFontW(
            -14,
            0,
            0,
            0,
            600,
            0,
            0,
            0,
            DEFAULT_CHARSET.0 as u32,
            OUT_DEFAULT_PRECIS.0 as u32,
            CLIP_DEFAULT_PRECIS.0 as u32,
            CLEARTYPE_QUALITY.0 as u32,
            (DEFAULT_PITCH.0 | FF_DONTCARE.0) as u32,
            w!("Microsoft YaHei UI"),
        );
        let font_small = CreateFontW(
            -13,
            0,
            0,
            0,
            400,
            0,
            0,
            0,
            DEFAULT_CHARSET.0 as u32,
            OUT_DEFAULT_PRECIS.0 as u32,
            CLIP_DEFAULT_PRECIS.0 as u32,
            CLEARTYPE_QUALITY.0 as u32,
            (DEFAULT_PITCH.0 | FF_DONTCARE.0) as u32,
            w!("Microsoft YaHei UI"),
        );
        let font_mono = CreateFontW(
            -14,
            0,
            0,
            0,
            400,
            0,
            0,
            0,
            DEFAULT_CHARSET.0 as u32,
            OUT_DEFAULT_PRECIS.0 as u32,
            CLIP_DEFAULT_PRECIS.0 as u32,
            CLEARTYPE_QUALITY.0 as u32,
            (DEFAULT_PITCH.0 | FF_DONTCARE.0) as u32,
            w!("Consolas"),
        );
        let _ = BRUSHES.set(Brushes {
            bg_main,
            bg_sidebar,
            bg_input,
            font_ui,
            font_bold,
            font_small,
            font_mono,
        });

        let hinst = GetModuleHandleW(None).unwrap_or_default();
        let cls = w!("SfBtopModernSettingsWnd");
        let wc = WNDCLASSW {
            lpfnWndProc: Some(settings_wnd_proc),
            hInstance: hinst.into(),
            lpszClassName: cls,
            hbrBackground: bg_main,
            ..Default::default()
        };
        RegisterClassW(&wc);

        let hwnd = CreateWindowExW(
            Default::default(),
            cls,
            w!("sf-btop 设置中心"),
            WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX | WS_VISIBLE,
            220,
            110,
            696,
            568,
            HWND::default(),
            None,
            hinst,
            None,
        )
        .unwrap_or_default();
        if hwnd.0.is_null() {
            return;
        }

        // Enable Windows 11 Dark Title Bar, Rounded Corners & Dark Mode UxTheme
        allow_dark_mode_for_window(hwnd);
        let dark: i32 = 1;
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_USE_IMMERSIVE_DARK_MODE,
            &dark as *const i32 as *const c_void,
            size_of::<i32>() as u32,
        );
        let corner = DWMWCP_ROUND.0;
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_WINDOW_CORNER_PREFERENCE,
            &corner as *const i32 as *const c_void,
            size_of::<i32>() as u32,
        );

        // Left Navigation Sidebar
        for (i, title) in NAV_TITLES.iter().enumerate() {
            mk_ctrl(
                hwnd,
                None,
                w!("BUTTON"),
                title,
                BS_OWNERDRAW as u32 | WS_TABSTOP.0,
                0,
                16 + (i as i32) * 44,
                145,
                40,
                ID_NAV_BASE + i as i32,
                font_ui,
            );
        }

        let lx = 168; // right pane left x

        // ============================================================
        // TAB 0: 外观与背景
        // ============================================================
        let mut y = 20;
        mk_ctrl(hwnd, Some(0), w!("STATIC"), "底层背景来源", 0, lx, y + 4, 100, 22, 0, font_ui);
        let cb_bg = mk_ctrl(hwnd, Some(0), w!("COMBOBOX"), "", CBS_DROPDOWNLIST as u32 | WS_TABSTOP.0, lx + 110, y, 280, 150, ID_BG_COMBO, font_ui);
        combo_add(cb_bg, &["透明叠加小红车 (动态壁纸)", "本地静态壁纸 (留空读系统壁纸)", "纯黑背景"], 0);
        y += 40;

        mk_ctrl(hwnd, Some(0), w!("STATIC"), "静态壁纸路径", 0, lx, y + 4, 100, 22, 0, font_ui);
        mk_ctrl(hwnd, Some(0), w!("EDIT"), "", WS_BORDER.0 | ES_AUTOHSCROLL as u32 | WS_TABSTOP.0, lx + 110, y, 240, 26, ID_IMG_EDIT, font_ui);
        mk_ctrl(hwnd, Some(0), w!("BUTTON"), "浏览", BS_OWNERDRAW as u32 | WS_TABSTOP.0, lx + 358, y, 60, 26, ID_IMG_BROWSE, font_ui);
        mk_ctrl(hwnd, Some(0), w!("BUTTON"), "清空", BS_OWNERDRAW as u32 | WS_TABSTOP.0, lx + 424, y, 60, 26, ID_IMG_CLEAR, font_ui);
        y += 44;

        mk_ctrl(hwnd, Some(0), w!("BUTTON"), "开启磨砂亚克力层", BS_AUTOCHECKBOX as u32 | WS_TABSTOP.0, lx, y + 2, 150, 24, ID_ACRYLIC_CHK, font_ui);
        let cb_scope = mk_ctrl(hwnd, Some(0), w!("COMBOBOX"), "", CBS_DROPDOWNLIST as u32 | WS_TABSTOP.0, lx + 160, y, 230, 120, ID_SCOPE_COMBO, font_ui);
        combo_add(cb_scope, &["全屏一整块磨砂亚克力", "仅模块区暗玻璃底"], 0);
        y += 44;

        mk_ctrl(hwnd, Some(0), w!("STATIC"), "磨砂遮罩浓度", 0, lx, y + 3, 100, 22, 0, font_ui);
        mk_slider(hwnd, 0, lx + 110, y, 310, ID_TINT_SLIDER, 0, 95, 45, font_ui);
        mk_ctrl(hwnd, Some(0), w!("STATIC"), "45%", 0, lx + 428, y + 3, 56, 22, ID_TINT_VAL, font_bold);
        y += 42;

        mk_ctrl(hwnd, Some(0), w!("STATIC"), "静态壁纸模糊", 0, lx, y + 3, 100, 22, 0, font_ui);
        mk_slider(hwnd, 0, lx + 110, y, 310, ID_BLUR_SLIDER, 0, 24, 10, font_ui);
        mk_ctrl(hwnd, Some(0), w!("STATIC"), "10 px", 0, lx + 428, y + 3, 56, 22, ID_BLUR_VAL, font_bold);
        y += 42;

        mk_ctrl(hwnd, Some(0), w!("STATIC"), "前景文字透明", 0, lx, y + 3, 100, 22, 0, font_ui);
        mk_slider(hwnd, 0, lx + 110, y, 310, ID_FG_SLIDER, 20, 100, 95, font_ui);
        mk_ctrl(hwnd, Some(0), w!("STATIC"), "95%", 0, lx + 428, y + 3, 56, 22, ID_FG_VAL, font_bold);
        y += 46;

        mk_ctrl(hwnd, Some(0), w!("STATIC"), "前景等宽字体", 0, lx, y + 4, 100, 22, 0, font_ui);
        let cb_font = mk_ctrl(hwnd, Some(0), w!("COMBOBOX"), "", CBS_DROPDOWNLIST as u32 | WS_TABSTOP.0, lx + 110, y, 200, 160, ID_FONT_COMBO, font_ui);
        combo_add(cb_font, &["Cascadia Mono", "Cascadia Code", "Consolas", "Courier New"], 0);
        mk_ctrl(hwnd, Some(0), w!("BUTTON"), "VHS 复古扫描线", BS_AUTOCHECKBOX as u32 | WS_TABSTOP.0, lx + 330, y + 2, 150, 24, ID_VHS_CHK, font_ui);

        // ============================================================
        // TAB 1: ScreenFetch
        // ============================================================
        let mut y = 20;
        mk_ctrl(hwnd, Some(1), w!("STATIC"), "ASCII Logo 预设", 0, lx, y + 4, 115, 22, 0, font_ui);
        let cb_logo = mk_ctrl(hwnd, Some(1), w!("COMBOBOX"), "", CBS_DROPDOWNLIST as u32 | WS_TABSTOP.0, lx + 122, y, 180, 160, ID_LOGO_COMBO, font_ui);
        combo_add(cb_logo, &["Windows 11", "Arch Linux", "极简方框", "自定义文本 (左图标)", "隐藏 Logo", "全框自由画布 (可插组件)"], 0);
        mk_ctrl(hwnd, Some(1), w!("STATIC"), "监控盘符", 0, lx + 324, y + 4, 65, 22, 0, font_ui);
        mk_ctrl(hwnd, Some(1), w!("EDIT"), "", WS_BORDER.0 | WS_TABSTOP.0, lx + 394, y, 48, 26, ID_DISK_EDIT, font_ui);
        y += 42;

        mk_ctrl(hwnd, Some(1), w!("STATIC"), "显示字段开关（Memory 与 Disk 为实时自动读取）", 0, lx, y, 460, 20, 0, font_small);
        y += 26;
        let sf_chks = [
            (ID_SF_OS_CHK, "OS", 0, 0),
            (ID_SF_HOST_CHK, "Host", 118, 0),
            (ID_SF_KERN_CHK, "Kernel", 236, 0),
            (ID_SF_CPU_CHK, "CPU", 354, 0),
            (ID_SF_GPU_CHK, "GPU", 0, 30),
            (ID_SF_MEM_CHK, "Memory", 118, 30),
            (ID_SF_DISK_CHK, "Disk", 236, 30),
            (ID_SF_SHELL_CHK, "Shell", 354, 30),
        ];
        for (cid, lbl, dx, dy) in sf_chks {
            mk_ctrl(hwnd, Some(1), w!("BUTTON"), lbl, BS_AUTOCHECKBOX as u32 | WS_TABSTOP.0, lx + dx, y + dy, 104, 24, cid, font_ui);
        }
        y += 72;

        mk_ctrl(hwnd, Some(1), w!("STATIC"), "静态信息自定义覆盖（留空则自动读取本机真实信息）", 0, lx, y, 460, 20, 0, font_small);
        y += 28;
        let ovrs = [
            ("顶部 user@host", ID_USERHOST_EDIT),
            ("OS 名称覆盖", ID_OS_OVR_EDIT),
            ("Host 覆盖", ID_HOST_OVR_EDIT),
            ("CPU 型号覆盖", ID_CPU_OVR_EDIT),
            ("GPU 型号覆盖", ID_GPU_OVR_EDIT),
        ];
        for (lbl, cid) in ovrs {
            mk_ctrl(hwnd, Some(1), w!("STATIC"), lbl, 0, lx, y + 4, 115, 22, 0, font_ui);
            mk_ctrl(hwnd, Some(1), w!("EDIT"), "", WS_BORDER.0 | ES_AUTOHSCROLL as u32 | WS_TABSTOP.0, lx + 122, y, 360, 26, cid, font_ui);
            y += 38;
        }

        // ============================================================
        // TAB 2: 自定义图标 / 全框自由画布
        // ============================================================
        let mut y = 14;
        mk_ctrl(hwnd, Some(2), w!("STATIC"), "当前模式", 0, lx, y + 4, 66, 22, 0, font_ui);
        let cb_icon_preset = mk_ctrl(hwnd, Some(2), w!("COMBOBOX"), "", CBS_DROPDOWNLIST as u32 | WS_TABSTOP.0, lx + 70, y, 198, 180, ID_ICON_PRESET_COMBO, font_ui);
        combo_add(cb_icon_preset, &["Windows 11", "Arch Linux", "极简方框", "自定义文本 (左图标)", "隐藏 Logo", "全框自由画布 (可插组件)"], 0);
        mk_ctrl(hwnd, Some(2), w!("STATIC"), "左图标9×18 | 全框12×72", 0, lx + 276, y + 4, 212, 22, 0, font_small);
        y += 32;

        mk_ctrl(hwnd, Some(2), w!("BUTTON"), "竖渐变示例", BS_OWNERDRAW as u32 | WS_TABSTOP.0, lx, y, 88, 25, ID_ICON_EX_GRAD, font_small);
        mk_ctrl(hwnd, Some(2), w!("BUTTON"), "微软四色", BS_OWNERDRAW as u32 | WS_TABSTOP.0, lx + 92, y, 76, 25, ID_ICON_EX_MULTI, font_small);
        mk_ctrl(hwnd, Some(2), w!("BUTTON"), "彩虹星图", BS_OWNERDRAW as u32 | WS_TABSTOP.0, lx + 172, y, 76, 25, ID_ICON_EX_RAINBOW, font_small);
        mk_ctrl(hwnd, Some(2), w!("BUTTON"), "全框自由画布示例", BS_OWNERDRAW as u32 | WS_TABSTOP.0, lx + 252, y, 134, 25, ID_ICON_EX_CANVAS, font_small);
        mk_ctrl(hwnd, Some(2), w!("BUTTON"), "清空", BS_OWNERDRAW as u32 | WS_TABSTOP.0, lx + 392, y, 52, 25, ID_ICON_CLEAR, font_small);
        y += 31;

        mk_ctrl(
            hwnd,
            Some(2),
            w!("EDIT"),
            "",
            WS_BORDER.0 | ES_MULTILINE as u32 | ES_AUTOVSCROLL as u32 | ES_AUTOHSCROLL as u32 | WS_VSCROLL.0 | WS_TABSTOP.0,
            lx,
            y,
            484,
            132,
            ID_ICON_EDIT,
            font_mono,
        );
        y += 138;

        mk_ctrl(hwnd, Some(2), w!("STATIC"), "插入动态组件（全框画布可用；{OS} 自适应宽，{OS:24} 固定24字符宽）：", 0, lx, y, 484, 18, 0, font_small);
        y += 20;
        for (i, tok) in CANVAS_VARS.iter().enumerate() {
            let col = i % 5;
            let row = i / 5;
            mk_ctrl(
                hwnd,
                Some(2),
                w!("BUTTON"),
                tok,
                BS_OWNERDRAW as u32 | WS_TABSTOP.0,
                lx + (col as i32) * 97,
                y + (row as i32) * 28,
                92,
                24,
                ID_VAR_BASE + i as i32,
                font_small,
            );
        }
        y += 60;

        mk_ctrl(hwnd, Some(2), w!("STATIC"), "ASCII 特殊符号（点击插入，或按 Win + . 打开系统符号面板）：", 0, lx, y, 484, 18, 0, font_small);
        y += 20;
        for (i, sym) in ASCII_SYMBOLS.iter().enumerate() {
            let col = i % 12;
            let row = i / 12;
            mk_ctrl(
                hwnd,
                Some(2),
                w!("BUTTON"),
                sym,
                BS_OWNERDRAW as u32 | WS_TABSTOP.0,
                lx + (col as i32) * 40,
                y + (row as i32) * 28,
                36,
                24,
                ID_SYM_BASE + i as i32,
                font_mono,
            );
        }
        y += 60;

        mk_ctrl(hwnd, Some(2), w!("STATIC"), "彩色语法：{#FF6B8B}单色  {#00F0FF->#FF2A6D}行渐变  {/}默认色", 0, lx, y, 484, 18, 0, font_small);
        y += 19;
        mk_ctrl(hwnd, Some(2), w!("STATIC"), "整图首行：@grad #色1 #色2 (竖) | @hgrad #色1 #色2 (横) | @rainbow", 0, lx, y, 484, 18, 0, font_small);

        // ============================================================
        // TAB 3: 时钟与音频
        // ============================================================
        let mut y = 20;
        mk_ctrl(hwnd, Some(3), w!("BUTTON"), "显示多时区时钟与倒计时", BS_AUTOCHECKBOX as u32 | WS_TABSTOP.0, lx, y, 210, 24, ID_CLOCK_CHK, font_ui);
        mk_ctrl(hwnd, Some(3), w!("BUTTON"), "使用 12 小时制 (AM/PM)", BS_AUTOCHECKBOX as u32 | WS_TABSTOP.0, lx + 230, y, 210, 24, ID_CLOCK_12H_CHK, font_ui);
        y += 36;

        mk_ctrl(hwnd, Some(3), w!("STATIC"), "世界时钟（标签 / UTC 偏移小时，如 +8、+11、-5）", 0, lx, y, 460, 20, 0, font_small);
        y += 26;
        let clk_rows = [
            ("时钟 1", ID_CLK0_CHK, ID_CLK0_LBL, ID_CLK0_OFF),
            ("时钟 2", ID_CLK1_CHK, ID_CLK1_LBL, ID_CLK1_OFF),
            ("时钟 3", ID_CLK2_CHK, ID_CLK2_LBL, ID_CLK2_OFF),
        ];
        for (name, c_id, l_id, o_id) in clk_rows {
            mk_ctrl(hwnd, Some(3), w!("BUTTON"), name, BS_AUTOCHECKBOX as u32 | WS_TABSTOP.0, lx, y + 2, 74, 24, c_id, font_ui);
            mk_ctrl(hwnd, Some(3), w!("STATIC"), "标签", 0, lx + 84, y + 4, 36, 22, 0, font_ui);
            mk_ctrl(hwnd, Some(3), w!("EDIT"), "", WS_BORDER.0 | WS_TABSTOP.0, lx + 124, y, 90, 26, l_id, font_ui);
            mk_ctrl(hwnd, Some(3), w!("STATIC"), "UTC 偏移", 0, lx + 234, y + 4, 68, 22, 0, font_ui);
            mk_ctrl(hwnd, Some(3), w!("EDIT"), "", WS_BORDER.0 | WS_TABSTOP.0, lx + 308, y, 72, 26, o_id, font_ui);
            y += 36;
        }
        y += 10;

        mk_ctrl(hwnd, Some(3), w!("STATIC"), "倒计时（名称 / 目标日期，格式 MM-DD 或 YYYY-MM-DD）", 0, lx, y, 460, 20, 0, font_small);
        y += 26;
        let tmr_rows = [
            ("倒计时 1", ID_TMR0_CHK, ID_TMR0_LBL, ID_TMR0_DATE),
            ("倒计时 2", ID_TMR1_CHK, ID_TMR1_LBL, ID_TMR1_DATE),
        ];
        for (name, c_id, l_id, d_id) in tmr_rows {
            mk_ctrl(hwnd, Some(3), w!("BUTTON"), name, BS_AUTOCHECKBOX as u32 | WS_TABSTOP.0, lx, y + 2, 84, 24, c_id, font_ui);
            mk_ctrl(hwnd, Some(3), w!("EDIT"), "", WS_BORDER.0 | WS_TABSTOP.0, lx + 92, y, 160, 26, l_id, font_ui);
            mk_ctrl(hwnd, Some(3), w!("STATIC"), "日期", 0, lx + 266, y + 4, 36, 22, 0, font_ui);
            mk_ctrl(hwnd, Some(3), w!("EDIT"), "", WS_BORDER.0 | WS_TABSTOP.0, lx + 308, y, 130, 26, d_id, font_ui);
            y += 36;
        }
        y += 18;

        mk_ctrl(hwnd, Some(3), w!("BUTTON"), "显示三频段 WASAPI 音频响应波形", BS_AUTOCHECKBOX as u32 | WS_TABSTOP.0, lx, y, 280, 24, ID_AUDIO_CHK, font_ui);
        y += 36;
        mk_ctrl(hwnd, Some(3), w!("STATIC"), "音频灵敏度", 0, lx, y + 3, 95, 22, 0, font_ui);
        mk_slider(hwnd, 3, lx + 102, y, 310, ID_AUDIO_SENS_SLIDER, 30, 300, 100, font_ui);
        mk_ctrl(hwnd, Some(3), w!("STATIC"), "1.00x", 0, lx + 422, y + 3, 60, 22, ID_AUDIO_SENS_VAL, font_bold);

        // ============================================================
        // TAB 4: 模块与便签 (全部 11 个组件独立开关)
        // ============================================================
        let mut y = 16;
        mk_ctrl(hwnd, Some(4), w!("STATIC"), "各桌面组件独立开关（取消勾选即可单独关闭对应模块）：", 0, lx, y, 480, 20, 0, font_small);
        y += 24;
        let mod_chks = [
            (ID_TOPBAR_CHK, "顶部状态栏", 0, 0),
            (ID_SF_MOD_CHK, "ScreenFetch", 122, 0),
            (ID_MOD_CLOCK_CHK, "时钟倒计时", 244, 0),
            (ID_MOD_AUDIO_CHK, "音频响应", 366, 0),
            (ID_CPU_CHK, "CPU 监控", 0, 28),
            (ID_GPU_CHK, "GPU 监控", 122, 28),
            (ID_APPS_CHK, "Apps 应用", 244, 28),
            (ID_MEM_CHK, "MEM 内存", 366, 28),
            (ID_NET_CHK, "NET 网络", 0, 56),
            (ID_NL_CHK, "左下便签", 122, 56),
            (ID_NR_CHK, "右下竖便签", 244, 56),
        ];
        for (cid, lbl, dx, dy) in mod_chks {
            mk_ctrl(hwnd, Some(4), w!("BUTTON"), lbl, BS_AUTOCHECKBOX as u32 | WS_TABSTOP.0, lx + dx, y + dy, 118, 24, cid, font_ui);
        }
        y += 88;

        mk_ctrl(hwnd, Some(4), w!("STATIC"), "顶栏居中信息", 0, lx, y + 4, 96, 22, 0, font_ui);
        let cb_tbc = mk_ctrl(hwnd, Some(4), w!("COMBOBOX"), "", CBS_DROPDOWNLIST as u32 | WS_TABSTOP.0, lx + 102, y, 270, 180, ID_TOPBAR_CENTER_COMBO, font_ui);
        combo_add(
            cb_tbc,
            &[
                "智能优先 (告警 > 音乐 > 日月历)",
                "当前播放音乐 (系统媒体 SMTC)",
                "字符实时日月历 (月相 + 日进度)",
                "高占用与系统告警监控",
                "终端指令知识轮播 (每12秒)",
                "关闭顶栏居中显示",
            ],
            0,
        );
        y += 36;

        mk_ctrl(hwnd, Some(4), w!("STATIC"), "Apps 最大行数", 0, lx, y + 4, 100, 22, 0, font_ui);
        mk_ctrl(hwnd, Some(4), w!("EDIT"), "", WS_BORDER.0 | WS_TABSTOP.0, lx + 106, y, 48, 26, ID_MAX_APPS_EDIT, font_ui);
        mk_ctrl(hwnd, Some(4), w!("STATIC"), "网卡筛选关键词", 0, lx + 174, y + 4, 105, 22, 0, font_ui);
        mk_ctrl(hwnd, Some(4), w!("EDIT"), "", WS_BORDER.0 | ES_AUTOHSCROLL as u32 | WS_TABSTOP.0, lx + 284, y, 198, 26, ID_NET_FLT_EDIT, font_ui);
        y += 36;

        mk_ctrl(hwnd, Some(4), w!("STATIC"), "左下便签标题", 0, lx, y + 4, 96, 22, 0, font_ui);
        mk_ctrl(hwnd, Some(4), w!("EDIT"), "", WS_BORDER.0 | WS_TABSTOP.0, lx + 102, y, 160, 26, ID_NL_TITLE_EDIT, font_ui);
        y += 28;
        mk_ctrl(hwnd, Some(4), w!("EDIT"), "", WS_BORDER.0 | ES_MULTILINE as u32 | ES_AUTOVSCROLL as u32 | WS_VSCROLL.0 | WS_TABSTOP.0, lx, y, 482, 62, ID_NOTE_L_EDIT, font_ui);
        y += 70;

        mk_ctrl(hwnd, Some(4), w!("STATIC"), "右下便签标题", 0, lx, y + 4, 96, 22, 0, font_ui);
        mk_ctrl(hwnd, Some(4), w!("EDIT"), "", WS_BORDER.0 | WS_TABSTOP.0, lx + 102, y, 160, 26, ID_NR_TITLE_EDIT, font_ui);
        y += 28;
        mk_ctrl(hwnd, Some(4), w!("EDIT"), "", WS_BORDER.0 | ES_MULTILINE as u32 | ES_AUTOVSCROLL as u32 | WS_VSCROLL.0 | WS_TABSTOP.0, lx, y, 482, 64, ID_NOTE_R_EDIT, font_ui);

        // ============================================================
        // TAB 5: 配色与系统
        // ============================================================
        let mut y = 20;
        mk_ctrl(hwnd, Some(5), w!("STATIC"), "配色主题预设", 0, lx, y + 4, 100, 22, 0, font_ui);
        let cb_theme = mk_ctrl(hwnd, Some(5), w!("COMBOBOX"), "", CBS_DROPDOWNLIST as u32 | WS_TABSTOP.0, lx + 110, y, 220, 180, ID_THEME_COMBO, font_ui);
        combo_add(
            cb_theme,
            &["btop 默认", "Tokyo Night", "Cyberpunk 霓虹", "Gruvbox 复古", "Aperture 琥珀", "自定义配色"],
            0,
        );
        y += 42;

        mk_ctrl(hwnd, Some(5), w!("STATIC"), "点击任意色块打开取色盘，即时自定义该项颜色：", 0, lx, y, 460, 20, 0, font_small);
        y += 28;
        for (i, lbl) in COLOR_LABELS.iter().enumerate() {
            let col = i % 5;
            let row = i / 5;
            mk_ctrl(
                hwnd,
                Some(5),
                w!("BUTTON"),
                lbl,
                BS_OWNERDRAW as u32 | WS_TABSTOP.0,
                lx + (col as i32) * 98,
                y + (row as i32) * 40,
                90,
                32,
                ID_COL_BASE + i as i32,
                font_small,
            );
        }
        y += 100;

        mk_ctrl(hwnd, Some(5), w!("STATIC"), "系统采样间隔", 0, lx, y + 3, 100, 22, 0, font_ui);
        mk_slider(hwnd, 5, lx + 110, y, 300, ID_REFRESH_SLIDER, 500, 3000, 1200, font_ui);
        mk_ctrl(hwnd, Some(5), w!("STATIC"), "1200 ms", 0, lx + 418, y + 3, 70, 22, ID_REFRESH_VAL, font_bold);
        y += 50;

        mk_ctrl(hwnd, Some(5), w!("BUTTON"), "开机自动启动 sf-btop", BS_AUTOCHECKBOX as u32 | WS_TABSTOP.0, lx, y, 220, 24, ID_STARTUP_CHK, font_ui);
        y += 48;

        mk_ctrl(hwnd, Some(5), w!("BUTTON"), "一键恢复默认配置", BS_OWNERDRAW as u32 | WS_TABSTOP.0, lx, y, 160, 34, ID_RESET_BTN, font_ui);
        mk_ctrl(hwnd, Some(5), w!("BUTTON"), "用记事本打开 config.json", BS_OWNERDRAW as u32 | WS_TABSTOP.0, lx + 176, y, 200, 34, ID_JSON_BTN, font_ui);

        // ============================================================
        // Bottom Persistent Bar (y = 482)
        // ============================================================
        let chk_live = mk_ctrl(hwnd, None, w!("BUTTON"), "实时更新", BS_AUTOCHECKBOX as u32 | WS_TABSTOP.0, 16, 488, 92, 24, ID_LIVE_CHK, font_ui);
        let _ = SendMessageW(chk_live, BM_SETCHECK, WPARAM(1), LPARAM(0));
        mk_ctrl(hwnd, None, w!("STATIC"), "✓ 实时更新已开启 — 修改即刻同步到桌面", 0, 168, 490, 360, 22, ID_STATUS_LBL, font_small);
        mk_ctrl(hwnd, None, w!("BUTTON"), "立即保存", BS_OWNERDRAW as u32 | WS_TABSTOP.0, 558, 484, 104, 32, ID_SAVE_BTN, font_bold);

        populate_ui_from_cfg(hwnd, &cfg);

        let _ = ShowWindow(hwnd, SW_SHOW);
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, HWND::default(), 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        let _ = DestroyWindow(hwnd);
    }
}
