#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod audio;
mod config;
mod d2d_renderer;
mod desktop;
mod settings_ui;
mod telemetry;
mod tray;

use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};
use windows::core::w;
use windows::Win32::Foundation::{CloseHandle, GetLastError, ERROR_ALREADY_EXISTS, HANDLE, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetClientRect,
    GetSystemMetrics, PeekMessageW, PostQuitMessage, RegisterClassW, ShowWindow, TranslateMessage,
    MSG, PM_REMOVE, SM_CXSCREEN, SM_CYSCREEN, SW_SHOWNOACTIVATE, WM_DESTROY, WM_QUIT, WNDCLASSW,
    WS_EX_NOACTIVATE, WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOOLWINDOW, WS_EX_TRANSPARENT,
    WS_OVERLAPPEDWINDOW, WS_POPUP, WS_VISIBLE,
};

struct SingleInstanceGuard(HANDLE);

impl Drop for SingleInstanceGuard {
    fn drop(&mut self) {
        if !self.0.is_invalid() {
            unsafe {
                let _ = CloseHandle(self.0);
            }
        }
    }
}

fn acquire_single_instance(name: windows::core::PCWSTR) -> Option<SingleInstanceGuard> {
    unsafe {
        let handle = CreateMutexW(None, false, name).ok()?;
        if GetLastError() == ERROR_ALREADY_EXISTS {
            let _ = CloseHandle(handle);
            return None;
        }
        Some(SingleInstanceGuard(handle))
    }
}

unsafe extern "system" fn main_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_DESTROY => {
            PostQuitMessage(0);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let settings_only = args.iter().any(|a| a == "--settings" || a == "-s");
    let windowed = args.iter().any(|a| a == "--windowed" || a == "-w");

    let _guard = if settings_only {
        match acquire_single_instance(w!("Local\\SfBtopSettingsSingleton")) {
            Some(g) => g,
            None => return,
        }
    } else {
        match acquire_single_instance(w!("Local\\SfBtopDesktopSingleton")) {
            Some(g) => g,
            None => return,
        }
    };

    if settings_only {
        settings_ui::run_settings_window();
        return;
    }

    let desktop_mode = !windowed;
    let (mut cfg, mut cfg_mtime) = config::load_or_create_config();

    let hwnd = unsafe {
        let hinst = GetModuleHandleW(None).unwrap_or_default();
        let cls = w!("SfBtopD2DWindow");
        let wc = WNDCLASSW {
            lpfnWndProc: Some(main_wnd_proc),
            hInstance: hinst.into(),
            lpszClassName: cls,
            ..Default::default()
        };
        RegisterClassW(&wc);

        let sw = GetSystemMetrics(SM_CXSCREEN).max(1280);
        let sh = GetSystemMetrics(SM_CYSCREEN).max(720);

        if desktop_mode {
            // WS_EX_NOREDIRECTIONBITMAP is REQUIRED for true DirectComposition per-pixel alpha!
            CreateWindowExW(
                WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT,
                cls,
                w!("sf-btop"),
                WS_POPUP | WS_VISIBLE,
                0,
                0,
                sw,
                sh,
                HWND::default(),
                None,
                hinst,
                None,
            )
            .unwrap_or_default()
        } else {
            CreateWindowExW(
                WS_EX_NOREDIRECTIONBITMAP,
                cls,
                w!("sf-btop 预览模式 (Direct2D + DirectComposition)"),
                WS_OVERLAPPEDWINDOW | WS_VISIBLE,
                120,
                80,
                1360,
                765,
                HWND::default(),
                None,
                hinst,
                None,
            )
            .unwrap_or_default()
        }
    };

    if hwnd.0.is_null() {
        return;
    }

    let (init_w, init_h) = unsafe {
        let mut rc = windows::Win32::Foundation::RECT::default();
        let _ = GetClientRect(hwnd, &mut rc);
        ((rc.right - rc.left).max(320) as u32, (rc.bottom - rc.top).max(200) as u32)
    };

    let Ok(mut renderer) = d2d_renderer::D2DRenderer::new(hwnd, init_w, init_h) else {
        unsafe {
            let _ = DestroyWindow(hwnd);
        }
        return;
    };

    let tray_sig = tray::spawn_tray();
    let telemetry = telemetry::TelemetryEngine::start(
        cfg.refresh_ms,
        cfg.modules.max_apps,
        cfg.modules.net_interface_filter.clone(),
        cfg.screenfetch.disk_letter.clone(),
    );
    let audio = audio::AudioEngine::start();

    let mut snap = telemetry.snapshot();
    let mut last_snap_gen = 0u64;
    let mut applied_desktop_sig = String::new();
    let mut work_insets = if desktop_mode {
        desktop::work_area_insets(Some(hwnd))
    } else {
        [0.0; 4]
    };
    let mut fullscreen_paused = false;

    let mut last_cfg_check = Instant::now();
    let mut last_fs_check = Instant::now();
    let mut last_z_check = Instant::now();
    let mut last_render = Instant::now() - Duration::from_secs(1);

    unsafe {
        let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
    }

    let mut msg = MSG::default();
    'main_loop: loop {
        unsafe {
            while PeekMessageW(&mut msg, HWND::default(), 0, 0, PM_REMOVE).as_bool() {
                if msg.message == WM_QUIT {
                    break 'main_loop;
                }
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }

        if tray_sig.should_exit.load(Ordering::SeqCst) {
            break 'main_loop;
        }

        // Check client resize
        unsafe {
            let mut rc = windows::Win32::Foundation::RECT::default();
            if GetClientRect(hwnd, &mut rc).is_ok() {
                let cw = (rc.right - rc.left).max(320) as u32;
                let ch = (rc.bottom - rc.top).max(200) as u32;
                renderer.resize(cw, ch);
            }
        }

        // Hot-reload config.json every 120ms for instant live settings preview
        let mut force_render = false;
        if last_cfg_check.elapsed() >= Duration::from_millis(120) {
            last_cfg_check = Instant::now();
            if let Some(new_cfg) = config::check_hot_reload(&mut cfg_mtime) {
                cfg = new_cfg;
                force_render = true;
                telemetry.update_settings(
                    cfg.refresh_ms,
                    cfg.modules.max_apps,
                    &cfg.modules.net_interface_filter,
                    &cfg.screenfetch.disk_letter,
                );
            }
        }

        // Fullscreen game auto-pause + dock work-area update every 1s
        if desktop_mode && last_fs_check.elapsed() >= Duration::from_secs(1) {
            last_fs_check = Instant::now();
            fullscreen_paused = desktop::is_fullscreen_app_running(Some(hwnd));
            work_insets = desktop::work_area_insets(Some(hwnd));
        }

        let is_paused = tray_sig.paused.load(Ordering::SeqCst) || fullscreen_paused;
        telemetry.set_paused(is_paused);
        audio.set_paused(is_paused || !cfg.audio.show);

        // Apply desktop layering (Transparent Overlay over Wallpaper Engine vs WorkerW behind icons)
        if desktop_mode {
            let is_we = cfg.appearance.bg_source == "wallpaper_engine";
            let dwm_full = is_we
                && cfg.appearance.acrylic_enabled
                && cfg.appearance.acrylic_scope == "fullscreen";
            let tint_q = (cfg.appearance.acrylic_tint_alpha * 100.0).round() as i32;
            let sig = format!("{}:{}:{}", cfg.appearance.bg_source, dwm_full, tint_q);
            if sig != applied_desktop_sig {
                if is_we {
                    desktop::apply_wallpaper_engine_overlay(
                        hwnd,
                        dwm_full,
                        cfg.appearance.acrylic_tint_alpha,
                    );
                } else {
                    desktop::attach_behind_icons(hwnd);
                }
                applied_desktop_sig = sig;
            } else if last_z_check.elapsed() >= Duration::from_secs(1) {
                last_z_check = Instant::now();
                if desktop::keep_at_bottom(hwnd, dwm_full, cfg.appearance.acrylic_tint_alpha) {
                    force_render = true;
                }
            }
        }

        if !is_paused {
            if let Some(new_snap) = telemetry.snapshot_if_changed(&mut last_snap_gen) {
                snap = new_snap;
            }
        }
        let audio_snap = audio.snapshot();

        // Adaptive FPS: 1 FPS paused/fullscreen, 30 FPS when audio active, 2 FPS silent idle
        let target_ms = if is_paused {
            1000
        } else if cfg.audio.show && audio_snap.has_sound {
            33
        } else {
            500
        };

        if force_render || last_render.elapsed() >= Duration::from_millis(target_ms) {
            last_render = Instant::now();
            if renderer.render(&cfg, &snap, &audio_snap, work_insets) {
                // GPU device lost / driver reset -> transparently recreate D2D/DXGI pipeline
                let (rw, rh) = unsafe {
                    let mut rc = windows::Win32::Foundation::RECT::default();
                    let _ = GetClientRect(hwnd, &mut rc);
                    (
                        (rc.right - rc.left).max(320) as u32,
                        (rc.bottom - rc.top).max(200) as u32,
                    )
                };
                if let Ok(new_r) = d2d_renderer::D2DRenderer::new(hwnd, rw, rh) {
                    renderer = new_r;
                }
            }
        } else {
            std::thread::sleep(Duration::from_millis(12));
        }
    }

    tray_sig.shutdown();
    unsafe {
        let _ = DestroyWindow(hwnd);
    }
}
