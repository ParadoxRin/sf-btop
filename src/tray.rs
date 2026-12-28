use std::mem::size_of;
use std::process::Command;
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
use std::sync::{Arc, OnceLock};
use std::thread;
use windows::core::{w, PCWSTR, PWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::Graphics::Gdi::{CreateBitmap, DeleteObject};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::Dialogs::{
    GetOpenFileNameW, OFN_FILEMUSTEXIST, OFN_NOCHANGEDIR, OFN_PATHMUSTEXIST, OPENFILENAMEW,
};
use windows::Win32::UI::Shell::{
    Shell_NotifyIconW, NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NOTIFYICONDATAW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreateIconIndirect, CreatePopupMenu, CreateWindowExW, DefWindowProcW,
    DestroyIcon, DestroyMenu, DispatchMessageW, GetCursorPos, GetMessageW, PostMessageW,
    PostQuitMessage, RegisterClassW, SetForegroundWindow, TrackPopupMenu, TranslateMessage, HICON,
    ICONINFO, MF_SEPARATOR, MF_STRING, MSG, TPM_BOTTOMALIGN, TPM_LEFTALIGN, TPM_RETURNCMD,
    WM_CLOSE, WM_DESTROY, WM_LBUTTONDBLCLK, WM_RBUTTONUP, WM_USER, WNDCLASSW,
};

const WM_TRAYICON: u32 = WM_USER + 42;
const CMD_SETTINGS: usize = 1001;
const CMD_PAUSE: usize = 1002;
const CMD_FOLDER: usize = 1003;
const CMD_EXIT: usize = 1004;

#[derive(Clone)]
pub struct TraySignals {
    pub paused: Arc<AtomicBool>,
    pub should_exit: Arc<AtomicBool>,
    tray_hwnd: Arc<AtomicIsize>,
}

impl TraySignals {
    pub fn shutdown(&self) {
        let raw = self.tray_hwnd.swap(0, Ordering::SeqCst);
        if raw != 0 {
            unsafe {
                let _ = PostMessageW(HWND(raw as *mut _), WM_CLOSE, WPARAM(0), LPARAM(0));
            }
        }
    }
}

static TRAY_STATE: OnceLock<TraySignals> = OnceLock::new();

fn launch_settings_process() {
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            let winui = dir.join("sf-btop-settings.exe");
            if winui.exists() {
                let _ = Command::new(winui).current_dir(dir).spawn();
                return;
            }
        }
        let _ = Command::new(exe).arg("--settings").spawn();
    }
}

fn open_app_folder() {
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            let _ = Command::new("explorer.exe").arg(dir).spawn();
        }
    }
}

unsafe fn create_terminal_tray_icon() -> HICON {
    let w = 16i32;
    let h = 16i32;
    let mut bgra = vec![0u8; (w * h * 4) as usize];

    for y in 0..h {
        for x in 0..w {
            let idx = ((y * w + x) * 4) as usize;
            let border = x == 0 || x == w - 1 || y == 0 || y == h - 1;
            let chevron = (x == 3 && (y == 5 || y == 10))
                || (x == 4 && (y == 6 || y == 9))
                || (x == 5 && (y == 7 || y == 8))
                || (x == 6 && (y == 7 || y == 8));
            let underscore = y == 11 && (8..=12).contains(&x);

            if chevron || underscore {
                bgra[idx] = 0x8A;
                bgra[idx + 1] = 0xD6;
                bgra[idx + 2] = 0x7E;
                bgra[idx + 3] = 0xFF;
            } else if border {
                bgra[idx] = 0x67;
                bgra[idx + 1] = 0xB0;
                bgra[idx + 2] = 0xE8;
                bgra[idx + 3] = 0xFF;
            } else {
                bgra[idx] = 0x12;
                bgra[idx + 1] = 0x10;
                bgra[idx + 2] = 0x0E;
                bgra[idx + 3] = 0xFF;
            }
        }
    }

    let color_bmp = CreateBitmap(w, h, 1, 32, Some(bgra.as_ptr() as *const _));
    let mask_bytes = vec![0u8; (w * h / 8) as usize];
    let mask_bmp = CreateBitmap(w, h, 1, 1, Some(mask_bytes.as_ptr() as *const _));

    let ii = ICONINFO {
        fIcon: true.into(),
        xHotspot: 0,
        yHotspot: 0,
        hbmMask: mask_bmp,
        hbmColor: color_bmp,
    };
    let hicon = CreateIconIndirect(&ii).unwrap_or_default();
    let _ = DeleteObject(color_bmp);
    let _ = DeleteObject(mask_bmp);
    hicon
}

unsafe extern "system" fn tray_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_TRAYICON => {
            let ev = (lparam.0 & 0xFFFF) as u32;
            if ev == WM_LBUTTONDBLCLK {
                launch_settings_process();
            } else if ev == WM_RBUTTONUP {
                if let Ok(menu) = CreatePopupMenu() {
                    let is_paused = TRAY_STATE
                        .get()
                        .map(|s| s.paused.load(Ordering::SeqCst))
                        .unwrap_or(false);
                    let _ = AppendMenuW(menu, MF_STRING, CMD_SETTINGS, w!("打开设置"));
                    let pause_lbl = if is_paused {
                        w!("恢复刷新")
                    } else {
                        w!("暂停刷新")
                    };
                    let _ = AppendMenuW(menu, MF_STRING, CMD_PAUSE, pause_lbl);
                    let _ = AppendMenuW(menu, MF_STRING, CMD_FOLDER, w!("打开程序目录"));
                    let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
                    let _ = AppendMenuW(menu, MF_STRING, CMD_EXIT, w!("退出 sf-btop"));

                    let mut pt = POINT::default();
                    let _ = GetCursorPos(&mut pt);
                    let _ = SetForegroundWindow(hwnd);
                    let cmd = TrackPopupMenu(
                        menu,
                        TPM_RETURNCMD | TPM_BOTTOMALIGN | TPM_LEFTALIGN,
                        pt.x,
                        pt.y,
                        0,
                        hwnd,
                        None,
                    );
                    let _ = DestroyMenu(menu);

                    match cmd.0 as usize {
                        CMD_SETTINGS => launch_settings_process(),
                        CMD_PAUSE => {
                            if let Some(s) = TRAY_STATE.get() {
                                let cur = s.paused.load(Ordering::SeqCst);
                                s.paused.store(!cur, Ordering::SeqCst);
                            }
                        }
                        CMD_FOLDER => open_app_folder(),
                        CMD_EXIT => {
                            if let Some(s) = TRAY_STATE.get() {
                                s.should_exit.store(true, Ordering::SeqCst);
                            }
                            let nid = NOTIFYICONDATAW {
                                cbSize: size_of::<NOTIFYICONDATAW>() as u32,
                                hWnd: hwnd,
                                uID: 1,
                                ..Default::default()
                            };
                            let _ = Shell_NotifyIconW(NIM_DELETE, &nid);
                            PostQuitMessage(0);
                        }
                        _ => {}
                    }
                }
            }
            LRESULT(0)
        }
        WM_CLOSE | WM_DESTROY => {
            let nid = NOTIFYICONDATAW {
                cbSize: size_of::<NOTIFYICONDATAW>() as u32,
                hWnd: hwnd,
                uID: 1,
                ..Default::default()
            };
            let _ = Shell_NotifyIconW(NIM_DELETE, &nid);
            PostQuitMessage(0);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

pub fn spawn_tray() -> TraySignals {
    let signals = TRAY_STATE
        .get_or_init(|| TraySignals {
            paused: Arc::new(AtomicBool::new(false)),
            should_exit: Arc::new(AtomicBool::new(false)),
            tray_hwnd: Arc::new(AtomicIsize::new(0)),
        })
        .clone();

    let hwnd_slot = Arc::clone(&signals.tray_hwnd);
    thread::spawn(move || unsafe {
        let hinstance = GetModuleHandleW(None).unwrap_or_default();
        let class_name = w!("SfBtopTrayHiddenWnd");

        let wc = WNDCLASSW {
            lpfnWndProc: Some(tray_wnd_proc),
            hInstance: hinstance.into(),
            lpszClassName: class_name,
            ..Default::default()
        };
        RegisterClassW(&wc);

        let hwnd = CreateWindowExW(
            Default::default(),
            class_name,
            w!("sf-btop tray"),
            Default::default(),
            0,
            0,
            0,
            0,
            HWND::default(),
            None,
            hinstance,
            None,
        )
        .unwrap_or_default();

        if hwnd.0.is_null() {
            return;
        }
        hwnd_slot.store(hwnd.0 as isize, Ordering::SeqCst);

        let hicon = create_terminal_tray_icon();
        let mut nid = NOTIFYICONDATAW {
            cbSize: size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: hwnd,
            uID: 1,
            uFlags: NIF_ICON | NIF_MESSAGE | NIF_TIP,
            uCallbackMessage: WM_TRAYICON,
            hIcon: hicon,
            ..Default::default()
        };
        let tip: Vec<u16> = "sf-btop 桌面壁纸（右键打开设置/退出）"
            .encode_utf16()
            .collect();
        for (i, &c) in tip.iter().take(127).enumerate() {
            nid.szTip[i] = c;
        }

        let _ = Shell_NotifyIconW(NIM_ADD, &nid);

        let mut msg = MSG::default();
        while GetMessageW(&mut msg, HWND::default(), 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }

        let _ = Shell_NotifyIconW(NIM_DELETE, &nid);
        hwnd_slot.store(0, Ordering::SeqCst);
        if !hicon.0.is_null() {
            let _ = DestroyIcon(hicon);
        }
    });

    signals
}

pub fn pick_file_dialog(title: &str, filter_pairs: &[(&str, &str)]) -> Option<String> {
    let mut filter_w: Vec<u16> = Vec::new();
    for (desc, pat) in filter_pairs {
        filter_w.extend(desc.encode_utf16());
        filter_w.push(0);
        filter_w.extend(pat.encode_utf16());
        filter_w.push(0);
    }
    filter_w.push(0);

    let title_w: Vec<u16> = title.encode_utf16().chain(std::iter::once(0)).collect();
    let mut file_buf = vec![0u16; 1024];

    let mut ofn = OPENFILENAMEW {
        lStructSize: size_of::<OPENFILENAMEW>() as u32,
        lpstrFilter: PCWSTR(filter_w.as_ptr()),
        lpstrFile: PWSTR(file_buf.as_mut_ptr()),
        nMaxFile: file_buf.len() as u32,
        lpstrTitle: PCWSTR(title_w.as_ptr()),
        Flags: OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR,
        ..Default::default()
    };

    unsafe {
        if GetOpenFileNameW(&mut ofn).as_bool() {
            let len = file_buf.iter().position(|&c| c == 0).unwrap_or(0);
            if len > 0 {
                return Some(String::from_utf16_lossy(&file_buf[..len]));
            }
        }
    }
    None
}
