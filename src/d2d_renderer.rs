use crate::audio::AudioSnapshot;
use crate::config::{logo_art, AppConfig, AppearanceConfig, ThemeConfig, TimerItem};
use crate::desktop;
use crate::telemetry::{format_bytes_short, format_speed, format_uptime, TelemetrySnapshot};
use chrono::{Datelike, FixedOffset, Local, NaiveDate, Timelike, Utc};
use image::imageops::FilterType;
use windows::core::{Interface, HSTRING, PCWSTR};
use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_COLOR_F, D2D1_PIXEL_FORMAT, D2D_POINT_2F, D2D_RECT_F,
    D2D_SIZE_U,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1CreateFactory, ID2D1Bitmap1, ID2D1Device, ID2D1DeviceContext, ID2D1Factory1,
    ID2D1RenderTarget, ID2D1SolidColorBrush, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
    D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, D2D1_BITMAP_OPTIONS_CANNOT_DRAW,
    D2D1_BITMAP_OPTIONS_NONE, D2D1_BITMAP_OPTIONS_TARGET, D2D1_BITMAP_PROPERTIES1,
    D2D1_DEVICE_CONTEXT_OPTIONS_NONE, D2D1_DRAW_TEXT_OPTIONS_CLIP,
    D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT, D2D1_FACTORY_TYPE_SINGLE_THREADED,
    D2D1_ROUNDED_RECT, D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE,
};
use windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_HARDWARE;
use windows::Win32::Graphics::Direct3D11::{
    D3D11CreateDevice, ID3D11Device, D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_SDK_VERSION,
};
use windows::Win32::Graphics::DirectComposition::{
    DCompositionCreateDevice, IDCompositionDevice, IDCompositionTarget, IDCompositionVisual,
};
use windows::Win32::Graphics::DirectWrite::{
    DWriteCreateFactory, IDWriteFactory, IDWriteTextFormat, DWRITE_FONT_STRETCH_NORMAL,
    DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_WEIGHT_BOLD, DWRITE_FONT_WEIGHT_NORMAL,
    DWRITE_FACTORY_TYPE_SHARED, DWRITE_MEASURING_MODE_NATURAL, DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
    DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_TEXT_ALIGNMENT_TRAILING,
    DWRITE_WORD_WRAPPING_NO_WRAP, DWRITE_WORD_WRAPPING_WRAP,
};
use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_ALPHA_MODE_PREMULTIPLIED, DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SAMPLE_DESC,
};
use windows::Win32::Graphics::Dxgi::{
    IDXGIDevice, IDXGIFactory2, IDXGISurface, IDXGISwapChain1, DXGI_PRESENT, DXGI_SCALING_STRETCH,
    DXGI_SWAP_CHAIN_DESC1, DXGI_SWAP_CHAIN_FLAG, DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL,
    DXGI_USAGE_RENDER_TARGET_OUTPUT,
};

#[derive(Clone, Copy)]
struct Col {
    r: f32,
    g: f32,
    b: f32,
    a: f32,
}

impl Col {
    fn from_rgb(rgb: [u8; 3], a: f32) -> Self {
        Self {
            r: rgb[0] as f32 / 255.0,
            g: rgb[1] as f32 / 255.0,
            b: rgb[2] as f32 / 255.0,
            a,
        }
    }
    fn rgb(r: u8, g: u8, b: u8, a: f32) -> Self {
        Self::from_rgb([r, g, b], a)
    }
    #[allow(dead_code)]
    fn with_a(self, a: f32) -> Self {
        Self { a, ..self }
    }
    fn to_d2d(self) -> D2D1_COLOR_F {
        D2D1_COLOR_F {
            r: self.r,
            g: self.g,
            b: self.b,
            a: self.a,
        }
    }
}

fn lerp_col(a: Col, b: Col, t: f32) -> Col {
    let t = t.clamp(0.0, 1.0);
    Col {
        r: a.r + (b.r - a.r) * t,
        g: a.g + (b.g - a.g) * t,
        b: a.b + (b.b - a.b) * t,
        a: a.a + (b.a - a.a) * t,
    }
}

#[derive(Clone, Copy)]
struct ThemeColors {
    white: Col,
    text: Col,
    dim: Col,
    stip: Col,
    div: Col,
    amber: Col,
    cyan: Col,
    mint: Col,
    lime: Col,
    red: Col,
    purple: Col,
    pink: Col,
}

impl ThemeColors {
    fn from_cfg(t: &ThemeConfig, fg_alpha: f32) -> Self {
        let a = fg_alpha.clamp(0.15, 1.0);
        Self {
            white: Col::from_rgb(t.highlight, a),
            text: Col::from_rgb(t.text, a),
            dim: Col::from_rgb(t.dim, a),
            stip: Col::rgb(38, 44, 51, a * 0.85),
            div: Col::rgb(26, 31, 38, a),
            amber: Col::from_rgb(t.accent, a),
            cyan: Col::from_rgb(t.cyan, a),
            mint: Col::from_rgb(t.primary, a),
            lime: Col::from_rgb(t.warn, a),
            red: Col::from_rgb(t.hot, a),
            purple: Col::from_rgb(t.net, a),
            pink: Col::from_rgb(t.audio, a),
        }
    }
}

struct ImageBackdrop {
    loaded_key: String,
    sharp: Option<ID2D1Bitmap1>,
    blur: Option<ID2D1Bitmap1>,
    img_w: f32,
    img_h: f32,
}

impl ImageBackdrop {
    fn new() -> Self {
        Self {
            loaded_key: String::new(),
            sharp: None,
            blur: None,
            img_w: 1920.0,
            img_h: 1080.0,
        }
    }

    fn clear(&mut self) {
        self.loaded_key.clear();
        self.sharp = None;
        self.blur = None;
    }

    fn sync(&mut self, ctx: &ID2D1DeviceContext, cfg: &AppearanceConfig) {
        if cfg.bg_source != "image" {
            self.clear();
            return;
        }
        let resolved = if cfg.wallpaper_path.trim().is_empty() {
            desktop::get_system_wallpaper_path().unwrap_or_default()
        } else {
            cfg.wallpaper_path.trim().to_string()
        };
        if resolved.is_empty() {
            self.clear();
            return;
        }
        let blur_q = (cfg.acrylic_blur.clamp(0.0, 24.0) * 2.0).round() as i32;
        let noise_q = (cfg.acrylic_noise.clamp(0.0, 0.2) * 100.0).round() as i32;
        let key = format!("{}|{}|{}", resolved, blur_q, noise_q);
        if key == self.loaded_key {
            return;
        }
        self.loaded_key = key;

        let Ok(dyn_img) = image::open(&resolved) else {
            self.sharp = None;
            self.blur = None;
            return;
        };

        let (ow, oh) = (dyn_img.width().max(1), dyn_img.height().max(1));
        self.img_w = ow as f32;
        self.img_h = oh as f32;

        let sharp_rgba = if ow > 2560 {
            dyn_img.resize(2560, 1440, FilterType::Triangle).to_rgba8()
        } else {
            dyn_img.to_rgba8()
        };
        self.sharp = upload_rgba_to_d2d(ctx, sharp_rgba.width(), sharp_rgba.height(), sharp_rgba.as_raw());

        let bw = 480u32;
        let bh = ((bw as f32 / (ow as f32 / oh as f32)).round() as u32).clamp(120, 480);
        let small = dyn_img.resize_exact(bw, bh, FilterType::Triangle).to_rgba8();
        let sigma = (cfg.acrylic_blur.clamp(0.0, 24.0) * 0.55).max(0.1);
        let mut blurred = if cfg.acrylic_blur > 0.2 {
            image::imageops::blur(&small, sigma)
        } else {
            small
        };
        let noise_amt = cfg.acrylic_noise.clamp(0.0, 0.15) * 255.0;
        if noise_amt > 0.5 {
            let mut seed: u32 = 0x1234_5678;
            for px in blurred.pixels_mut() {
                seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
                let n = (((seed >> 24) as f32 / 255.0) - 0.5) * noise_amt;
                px[0] = (px[0] as f32 + n).clamp(0.0, 255.0) as u8;
                px[1] = (px[1] as f32 + n).clamp(0.0, 255.0) as u8;
                px[2] = (px[2] as f32 + n).clamp(0.0, 255.0) as u8;
            }
        }
        self.blur = upload_rgba_to_d2d(ctx, blurred.width(), blurred.height(), blurred.as_raw());
    }

    fn cover_src_rect(&self, bmp_w: f32, bmp_h: f32, dst_w: f32, dst_h: f32) -> D2D_RECT_F {
        let img_aspect = bmp_w / bmp_h.max(1.0);
        let dst_aspect = dst_w / dst_h.max(1.0);
        if img_aspect > dst_aspect {
            let visible_w = bmp_h * dst_aspect;
            let margin = (bmp_w - visible_w) * 0.5;
            D2D_RECT_F {
                left: margin,
                top: 0.0,
                right: bmp_w - margin,
                bottom: bmp_h,
            }
        } else {
            let visible_h = bmp_w / dst_aspect;
            let margin = (bmp_h - visible_h) * 0.5;
            D2D_RECT_F {
                left: 0.0,
                top: margin,
                right: bmp_w,
                bottom: bmp_h - margin,
            }
        }
    }
}

fn upload_rgba_to_d2d(ctx: &ID2D1DeviceContext, w: u32, h: u32, rgba: &[u8]) -> Option<ID2D1Bitmap1> {
    let mut bgra = vec![0u8; rgba.len()];
    for (src, dst) in rgba.as_chunks::<4>().0.iter().zip(bgra.as_chunks_mut::<4>().0.iter_mut()) {
        dst[0] = src[2];
        dst[1] = src[1];
        dst[2] = src[0];
        dst[3] = 255;
    }
    let props = D2D1_BITMAP_PROPERTIES1 {
        pixelFormat: D2D1_PIXEL_FORMAT {
            format: DXGI_FORMAT_B8G8R8A8_UNORM,
            alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
        },
        dpiX: 96.0,
        dpiY: 96.0,
        bitmapOptions: D2D1_BITMAP_OPTIONS_NONE,
        ..Default::default()
    };
    unsafe {
        ctx.CreateBitmap(
            D2D_SIZE_U { width: w, height: h },
            Some(bgra.as_ptr() as *const _),
            w * 4,
            &props,
        )
        .ok()
    }
}

pub struct D2DRenderer {
    _d3d_device: ID3D11Device,
    _d2d_factory: ID2D1Factory1,
    _d2d_device: ID2D1Device,
    d2d_ctx: ID2D1DeviceContext,
    dwrite: IDWriteFactory,
    swapchain: IDXGISwapChain1,
    _dcomp_device: IDCompositionDevice,
    _dcomp_target: IDCompositionTarget,
    _dcomp_visual: IDCompositionVisual,
    target_bmp: Option<ID2D1Bitmap1>,
    brush: ID2D1SolidColorBrush,

    width: u32,
    height: u32,
    backdrop: ImageBackdrop,
    cached_font_family: String,
    cached_scale_q: i32,
    fmt_14: Option<IDWriteTextFormat>,
    fmt_14_c: Option<IDWriteTextFormat>,
    fmt_14_r: Option<IDWriteTextFormat>,
    fmt_13: Option<IDWriteTextFormat>,
    fmt_13_b: Option<IDWriteTextFormat>,
    fmt_13_r: Option<IDWriteTextFormat>,
    fmt_12: Option<IDWriteTextFormat>,
    fmt_12_r: Option<IDWriteTextFormat>,
    fmt_11: Option<IDWriteTextFormat>,
    fmt_11_r: Option<IDWriteTextFormat>,
    fmt_wrap: Option<IDWriteTextFormat>,
}

impl D2DRenderer {
    pub fn new(hwnd: HWND, width: u32, height: u32) -> windows::core::Result<Self> {
        let width = width.max(320);
        let height = height.max(200);
        unsafe {
            let mut d3d_dev_opt: Option<ID3D11Device> = None;
            D3D11CreateDevice(
                None,
                D3D_DRIVER_TYPE_HARDWARE,
                None,
                D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                None,
                D3D11_SDK_VERSION,
                Some(&mut d3d_dev_opt),
                None,
                None,
            )?;
            let d3d_device = d3d_dev_opt
                .ok_or_else(|| windows::core::Error::from(windows::Win32::Foundation::E_FAIL))?;
            let dxgi_device: IDXGIDevice = d3d_device.cast()?;
            let dxgi_adapter = dxgi_device.GetAdapter()?;
            let dxgi_factory: IDXGIFactory2 = dxgi_adapter.GetParent()?;

            let sc_desc = DXGI_SWAP_CHAIN_DESC1 {
                Width: width,
                Height: height,
                Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                Stereo: false.into(),
                SampleDesc: DXGI_SAMPLE_DESC {
                    Count: 1,
                    Quality: 0,
                },
                BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
                BufferCount: 2,
                Scaling: DXGI_SCALING_STRETCH,
                SwapEffect: DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL,
                AlphaMode: DXGI_ALPHA_MODE_PREMULTIPLIED,
                Flags: 0,
            };
            let swapchain = dxgi_factory.CreateSwapChainForComposition(&dxgi_device, &sc_desc, None)?;

            let dcomp_device: IDCompositionDevice = DCompositionCreateDevice(&dxgi_device)?;
            let dcomp_target = dcomp_device.CreateTargetForHwnd(hwnd, true)?;
            let dcomp_visual = dcomp_device.CreateVisual()?;
            dcomp_visual.SetContent(&swapchain)?;
            dcomp_target.SetRoot(&dcomp_visual)?;
            dcomp_device.Commit()?;

            let d2d_factory: ID2D1Factory1 =
                D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
            let d2d_device = d2d_factory.CreateDevice(&dxgi_device)?;
            let d2d_ctx = d2d_device.CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE)?;
            d2d_ctx.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);

            let backbuf: IDXGISurface = swapchain.GetBuffer(0)?;
            let bmp_props = D2D1_BITMAP_PROPERTIES1 {
                pixelFormat: D2D1_PIXEL_FORMAT {
                    format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                },
                dpiX: 96.0,
                dpiY: 96.0,
                bitmapOptions: D2D1_BITMAP_OPTIONS_TARGET | D2D1_BITMAP_OPTIONS_CANNOT_DRAW,
                ..Default::default()
            };
            let target_bmp = d2d_ctx.CreateBitmapFromDxgiSurface(&backbuf, Some(&bmp_props))?;
            d2d_ctx.SetTarget(&target_bmp);

            let brush = d2d_ctx.CreateSolidColorBrush(
                &D2D1_COLOR_F {
                    r: 1.0,
                    g: 1.0,
                    b: 1.0,
                    a: 1.0,
                },
                None,
            )?;

            let dwrite: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;

            Ok(Self {
                _d3d_device: d3d_device,
                _d2d_factory: d2d_factory,
                _d2d_device: d2d_device,
                d2d_ctx,
                dwrite,
                swapchain,
                _dcomp_device: dcomp_device,
                _dcomp_target: dcomp_target,
                _dcomp_visual: dcomp_visual,
                target_bmp: Some(target_bmp),
                brush,
                width,
                height,
                backdrop: ImageBackdrop::new(),
                cached_font_family: String::new(),
                cached_scale_q: -1,
                fmt_14: None,
                fmt_14_c: None,
                fmt_14_r: None,
                fmt_13: None,
                fmt_13_b: None,
                fmt_13_r: None,
                fmt_12: None,
                fmt_12_r: None,
                fmt_11: None,
                fmt_11_r: None,
                fmt_wrap: None,
            })
        }
    }

    pub fn resize(&mut self, width: u32, height: u32) {
        let width = width.max(320);
        let height = height.max(200);
        if width == self.width && height == self.height {
            return;
        }
        unsafe {
            self.d2d_ctx.SetTarget(None);
            self.target_bmp = None;
            if self
                .swapchain
                .ResizeBuffers(
                    2,
                    width,
                    height,
                    DXGI_FORMAT_B8G8R8A8_UNORM,
                    DXGI_SWAP_CHAIN_FLAG(0),
                )
                .is_ok()
            {
                if let Ok(backbuf) = self.swapchain.GetBuffer::<IDXGISurface>(0) {
                    let bmp_props = D2D1_BITMAP_PROPERTIES1 {
                        pixelFormat: D2D1_PIXEL_FORMAT {
                            format: DXGI_FORMAT_B8G8R8A8_UNORM,
                            alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                        },
                        dpiX: 96.0,
                        dpiY: 96.0,
                        bitmapOptions: D2D1_BITMAP_OPTIONS_TARGET | D2D1_BITMAP_OPTIONS_CANNOT_DRAW,
                        ..Default::default()
                    };
                    if let Ok(bmp) = self
                        .d2d_ctx
                        .CreateBitmapFromDxgiSurface(&backbuf, Some(&bmp_props))
                    {
                        self.d2d_ctx.SetTarget(&bmp);
                        self.target_bmp = Some(bmp);
                    }
                }
            }
            self.width = width;
            self.height = height;
        }
    }

    fn ensure_fonts(&mut self, cfg: &AppearanceConfig, s: f32) {
        let fam = resolve_font_family(cfg);
        let sq = (s * 100.0).round() as i32;
        if fam == self.cached_font_family && sq == self.cached_scale_q && self.fmt_14.is_some() {
            return;
        }
        self.cached_font_family = fam.clone();
        self.cached_scale_q = sq;

        let mk = |size: f32, bold: bool, right: bool, wrap: bool| -> Option<IDWriteTextFormat> {
            unsafe {
                let fam_h = HSTRING::from(fam.as_str());
                let locale_h = HSTRING::from("en-us");
                let weight = if bold {
                    DWRITE_FONT_WEIGHT_BOLD
                } else {
                    DWRITE_FONT_WEIGHT_NORMAL
                };
                let tf = self
                    .dwrite
                    .CreateTextFormat(
                        PCWSTR(fam_h.as_ptr()),
                        None,
                        weight,
                        DWRITE_FONT_STYLE_NORMAL,
                        DWRITE_FONT_STRETCH_NORMAL,
                        size.max(8.0),
                        PCWSTR(locale_h.as_ptr()),
                    )
                    .ok()?;
                let _ = tf.SetTextAlignment(if right {
                    DWRITE_TEXT_ALIGNMENT_TRAILING
                } else {
                    DWRITE_TEXT_ALIGNMENT_LEADING
                });
                let _ = tf.SetWordWrapping(if wrap {
                    DWRITE_WORD_WRAPPING_WRAP
                } else {
                    DWRITE_WORD_WRAPPING_NO_WRAP
                });
                Some(tf)
            }
        };

        self.fmt_14 = mk(14.5 * s, false, false, false);
        self.fmt_14_c = mk(13.5 * s, false, false, false);
        self.fmt_14_r = mk(14.5 * s, false, true, false);
        unsafe {
            if let Some(tf) = &self.fmt_14 {
                let _ = tf.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
            }
            if let Some(tf) = &self.fmt_14_c {
                let _ = tf.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER);
                let _ = tf.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
            }
            if let Some(tf) = &self.fmt_14_r {
                let _ = tf.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
            }
        }
        self.fmt_13 = mk(13.0 * s, false, false, false);
        self.fmt_13_b = mk(13.0 * s, true, false, false);
        self.fmt_13_r = mk(13.0 * s, false, true, false);
        self.fmt_12 = mk(12.0 * s, false, false, false);
        self.fmt_12_r = mk(12.0 * s, false, true, false);
        self.fmt_11 = mk(11.0 * s, false, false, false);
        self.fmt_11_r = mk(11.0 * s, false, true, false);
        self.fmt_wrap = mk(13.0 * s, false, false, true);
    }

    fn draw_text(&self, text: &str, fmt: Option<&IDWriteTextFormat>, rect: D2D_RECT_F, col: Col) {
        let Some(tf) = fmt else { return };
        let wide: Vec<u16> = text.encode_utf16().collect();
        unsafe {
            self.brush.SetColor(&col.to_d2d());
            self.d2d_ctx.DrawText(
                &wide,
                tf,
                &rect,
                &self.brush,
                D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT | D2D1_DRAW_TEXT_OPTIONS_CLIP,
                DWRITE_MEASURING_MODE_NATURAL,
            );
        }
    }

    /// Builds the centered Top Bar info ticker for all 6 modes:
    /// "auto" | "music" | "calendar" | "alerts" | "tips" | "off"
    fn build_top_bar_center(
        mode: &str,
        snap: &TelemetrySnapshot,
        pal: &ThemeColors,
    ) -> Option<(String, Col)> {
        if mode == "off" {
            return None;
        }

        fn trunc(s: &str, max_chars: usize) -> String {
            let chars: Vec<char> = s.chars().collect();
            if chars.len() <= max_chars {
                s.to_string()
            } else {
                let mut out: String = chars[..max_chars.saturating_sub(1)].iter().collect();
                out.push('…');
                out
            }
        }

        fn make_alert(snap: &TelemetrySnapshot, pal: &ThemeColors) -> (bool, String, Col) {
            let mem_pct = if snap.mem_total_gib > 0.0 {
                snap.mem_used_gib / snap.mem_total_gib * 100.0
            } else {
                0.0
            };
            let disk_pct = if snap.disk_total_gib > 0.0 {
                snap.disk_used_gib / snap.disk_total_gib * 100.0
            } else {
                0.0
            };
            let top_app = snap
                .running_apps
                .first()
                .map(|a| format!("{} {}", trunc(&a.name, 14), format_bytes_short(a.mem_bytes)))
                .unwrap_or_else(|| "Idle".into());

            let mut warns: Vec<String> = Vec::new();
            if snap.cpu_total >= 80.0 {
                warns.push(format!("CPU {:.0}%", snap.cpu_total));
            }
            if mem_pct >= 85.0 {
                warns.push(format!("MEM {:.0}%", mem_pct));
            }
            if snap.gpu_usage_pct >= 88.0 {
                warns.push(format!("GPU {:.0}%", snap.gpu_usage_pct));
            }
            if disk_pct >= 90.0 {
                warns.push(format!("DISK {:.0}%", disk_pct));
            }

            if !warns.is_empty() {
                (
                    true,
                    format!("⚠ 高负载告警 · {} · TOP: {}", warns.join(" / "), top_app),
                    pal.red,
                )
            } else {
                (
                    false,
                    format!(
                        "✓ 系统正常 · CPU {:.0}% · GPU {:.0}% · MEM {:.0}% · TOP: {}",
                        snap.cpu_total, snap.gpu_usage_pct, mem_pct, top_app
                    ),
                    pal.mint,
                )
            }
        }

        fn make_music(snap: &TelemetrySnapshot, pal: &ThemeColors) -> (bool, String, Col) {
            let title = snap.media_title.trim();
            let artist = snap.media_artist.trim();
            if title.is_empty() {
                return (false, "♪ 当前无音乐播放".into(), pal.dim);
            }
            let label = if artist.is_empty() {
                trunc(title, 52)
            } else {
                trunc(&format!("{} — {}", artist, title), 52)
            };
            if snap.media_playing {
                (true, format!("♪ {}", label), pal.cyan)
            } else {
                (false, format!("⏸ {}", label), pal.dim)
            }
        }

        fn make_calendar(pal: &ThemeColors) -> (String, Col) {
            let now = Local::now();
            let wd = match now.weekday().num_days_from_monday() {
                0 => "周一",
                1 => "周二",
                2 => "周三",
                3 => "周四",
                4 => "周五",
                5 => "周六",
                _ => "周日",
            };
            let week = now.iso_week().week();
            let h = now.hour();
            let day_icon = if (6..18).contains(&h) { "☀" } else { "☾" };

            // Real astronomical lunar phase age (synodic month = 29.53058867d)
            let unix_days = Utc::now().timestamp() as f64 / 86400.0;
            // Reference New Moon: 2000-01-06 18:14 UTC -> Unix day 10962.7597
            let age = ((unix_days - 10962.7597) % 29.53058867 + 29.53058867) % 29.53058867;
            let (m_glyph, m_name) = if age < 1.85 || age >= 27.68 {
                ("○", "新月")
            } else if age < 5.54 {
                ("☽", "蛾眉月")
            } else if age < 9.23 {
                ("◐", "上弦月")
            } else if age < 12.92 {
                ("◕", "盈凸月")
            } else if age < 16.61 {
                ("●", "满月")
            } else if age < 20.30 {
                ("◔", "亏凸月")
            } else if age < 23.99 {
                ("◑", "下弦月")
            } else {
                ("☾", "残月")
            };

            let day_frac =
                (now.hour() * 3600 + now.minute() * 60 + now.second()) as f32 / 86400.0;
            let bar_len = 10usize;
            let pos = ((day_frac * bar_len as f32).round() as usize).min(bar_len);
            let mut bar = String::with_capacity(bar_len * 3);
            for i in 0..bar_len {
                if i < pos {
                    bar.push('━');
                } else if i == pos {
                    bar.push('●');
                } else {
                    bar.push('─');
                }
            }
            (
                format!(
                    "{} {} {} · W{:02} · {} {} · [{}] {:>2.0}%",
                    day_icon,
                    now.format("%Y-%m-%d"),
                    wd,
                    week,
                    m_glyph,
                    m_name,
                    bar,
                    day_frac * 100.0
                ),
                pal.cyan,
            )
        }

        fn make_tip(pal: &ThemeColors) -> (String, Col) {
            const TIPS: [&str; 24] = [
                "TIP [git]  git switch -c <name>  —  创建并切换到新分支",
                "TIP [git]  git log --oneline --graph -15  —  精简分支提交树",
                "TIP [git]  git stash -u  —  连同未追踪文件一起暂存",
                "TIP [git]  git diff --staged  —  预览已 add 将提交的改动",
                "TIP [ps]   Get-NetTCPConnection -State Listen  —  查看本机监听端口",
                "TIP [ps]   Get-Process | Sort CPU -Desc | Select -First 8  —  CPU 占用榜",
                "TIP [ps]   Test-NetConnection host -Port 443  —  检测端口连通性",
                "TIP [ps]   Get-FileHash file -Algorithm SHA256  —  计算文件校验值",
                "TIP [win]  Win + V  —  打开剪贴板历史记录",
                "TIP [win]  Win + .  —  打开系统特殊符号与表情面板",
                "TIP [win]  Win + Shift + S  —  区域截图到剪贴板",
                "TIP [win]  Ctrl + Shift + Esc  —  直达任务管理器",
                "TIP [win]  Win + Ctrl + D / ←→  —  新建与切换虚拟桌面",
                "TIP [cli]  rg -i \"pattern\" -g \"*.rs\"  —  ripgrep 极速代码检索",
                "TIP [cli]  curl -I https://example.com  —  仅查看 HTTP 响应头",
                "TIP [cli]  ssh -L 8080:127.0.0.1:80 user@host  —  本地端口转发",
                "TIP [cli]  tar -czvf out.tar.gz dir/  —  打包并 gzip 压缩目录",
                "TIP [cli]  netstat -ano | findstr :8080  —  排查占用端口的 PID",
                "TIP [cli]  winget upgrade --all  —  一键更新本机所有软件",
                "TIP [cli]  robocopy src dst /MIR /MT:16  —  多线程高速镜像同步",
                "TIP [rust] cargo check --tests  —  极速语法与测试类型检查",
                "TIP [rust] cargo clippy -- -W clippy::pedantic  —  深度代码审查",
                "TIP [docker] docker stats --no-stream  —  查看容器实时资源占用",
                "TIP [vim]  ci\" / di( / va{  —  快速修改或选中成对括号内文本",
            ];
            let idx = ((Utc::now().timestamp() / 12).unsigned_abs() as usize) % TIPS.len();
            (TIPS[idx].to_string(), pal.amber)
        }

        match mode {
            "music" => {
                let (_, txt, col) = make_music(snap, pal);
                Some((txt, col))
            }
            "calendar" => Some(make_calendar(pal)),
            "alerts" => {
                let (_, txt, col) = make_alert(snap, pal);
                Some((txt, col))
            }
            "tips" => Some(make_tip(pal)),
            _ => {
                // "auto": Alert > Playing Music > Live Sun/Moon Calendar
                let (has_warn, warn_txt, warn_col) = make_alert(snap, pal);
                if has_warn {
                    return Some((warn_txt, warn_col));
                }
                let (is_playing, music_txt, music_col) = make_music(snap, pal);
                if is_playing {
                    return Some((music_txt, music_col));
                }
                Some(make_calendar(pal))
            }
        }
    }

    /// Expands live telemetry variables inside a Free Canvas ASCII template:
    /// `{OS}`, `{HOST}`, `{KERNEL}`, `{CPU}`, `{GPU}`, `{MEM}`, `{DISK}`, `{SHELL}`,
    /// `{USER}`, `{UPTIME}`, `{IP}`, `{TIME}` — with optional fixed width `{OS:24}`!
    fn expand_canvas_template(tpl: &str, cfg: &AppConfig, snap: &TelemetrySnapshot) -> String {
        let sf = &cfg.screenfetch;
        let pick = |ov: &str, auto: &str| -> String {
            if ov.trim().is_empty() {
                auto.to_string()
            } else {
                ov.to_string()
            }
        };
        let os_v = pick(&sf.os_override, &snap.os_name);
        let host_v = pick(&sf.host_override, &snap.hostname);
        let kern_v = pick(&sf.kernel_override, &snap.kernel_ver);
        let cpu_auto = format!(
            "{} ({}) @ {:.1}G",
            snap.cpu_brand
                .replace("AMD ", "")
                .replace("Intel(R) Core(TM) ", "")
                .replace(" Processor", "")
                .replace(" 8-Core", ""),
            snap.cpu_cores.len(),
            snap.cpu_ghz
        );
        let cpu_v = pick(&sf.cpu_override, &cpu_auto);
        let gpu_v = pick(&sf.gpu_override, &snap.gpu_name);
        let mem_pct = if snap.mem_total_gib > 0.0 {
            snap.mem_used_gib / snap.mem_total_gib * 100.0
        } else {
            0.0
        };
        let mem_v = format!(
            "{:.1}/{:.1}G ({:.0}%)",
            snap.mem_used_gib, snap.mem_total_gib, mem_pct
        );
        let disk_pct = if snap.disk_total_gib > 0.0 {
            snap.disk_used_gib / snap.disk_total_gib * 100.0
        } else {
            0.0
        };
        let disk_v = format!(
            "{:.0}G/{:.1}T ({:.0}%)",
            snap.disk_used_gib,
            snap.disk_total_gib / 1024.0,
            disk_pct
        );
        let shell_v = pick(&sf.shell_override, "PowerShell");
        let up_v = format_uptime(snap.uptime_secs);
        let time_v = if cfg.clocks.use_12h {
            Local::now().format("%I:%M:%S %p").to_string()
        } else {
            Local::now().format("%H:%M:%S").to_string()
        };

        let mut out = String::with_capacity(tpl.len() + 128);
        let bytes = tpl.as_bytes();
        let mut i = 0usize;
        while i < bytes.len() {
            if bytes[i] == b'{' {
                if let Some(rel_end) = tpl[i..].find('}') {
                    let inner = &tpl[i + 1..i + rel_end];
                    // Keep color tags `{#...}` and `{/}` untouched for draw_ascii_logo
                    if !inner.starts_with('#') && inner != "/" {
                        let (key, width_opt) = match inner.split_once(':') {
                            Some((k, w)) => (k.trim(), w.trim().parse::<usize>().ok()),
                            None => (inner.trim(), None),
                        };
                        let val_opt: Option<&str> = match key.to_ascii_uppercase().as_str() {
                            "OS" => Some(&os_v),
                            "HOST" => Some(&host_v),
                            "KERNEL" => Some(&kern_v),
                            "CPU" => Some(&cpu_v),
                            "GPU" => Some(&gpu_v),
                            "MEM" | "MEMORY" => Some(&mem_v),
                            "DISK" => Some(&disk_v),
                            "SHELL" => Some(&shell_v),
                            "USER" => Some(&snap.username),
                            "UPTIME" | "UP" => Some(&up_v),
                            "IP" => Some(&snap.local_ip),
                            "TIME" => Some(&time_v),
                            _ => None,
                        };
                        if let Some(val) = val_opt {
                            if let Some(w) = width_opt {
                                let w = w.clamp(1, 64);
                                let mut used = 0usize;
                                let mut built = String::new();
                                let mut truncated = false;
                                for c in val.chars() {
                                    let cw = char_cell_width(c);
                                    if used + cw > w {
                                        truncated = true;
                                        break;
                                    }
                                    built.push(c);
                                    used += cw;
                                }
                                if truncated && w > 1 {
                                    while used + 1 > w {
                                        if let Some(last) = built.pop() {
                                            used = used.saturating_sub(char_cell_width(last));
                                        } else {
                                            break;
                                        }
                                    }
                                    built.push('…');
                                    used += 1;
                                }
                                out.push_str(&built);
                                for _ in used..w {
                                    out.push(' ');
                                }
                            } else {
                                out.push_str(val);
                            }
                            i += rel_end + 1;
                            continue;
                        }
                    }
                }
            }
            if let Some(ch) = tpl[i..].chars().next() {
                out.push(ch);
                i += ch.len_utf8();
            } else {
                break;
            }
        }
        out
    }

    /// Renders ASCII logo / Free Canvas with strict bounding-box clip
    /// and full color / gradient support:
    /// - Line 1 directives: `@grad #RRGGBB #RRGGBB`, `@hgrad #RRGGBB #RRGGBB`, `@rainbow`
    /// - Inline tags: `{#RRGGBB}`, `{#RRGGBB->#RRGGBB}`, `{/}`
    fn draw_ascii_logo(
        &self,
        art: &str,
        rect: D2D_RECT_F,
        default_col: Col,
        s: f32,
        max_lines: usize,
        max_cols: usize,
    ) {

        fn parse_hex_col(s: &str, alpha: f32) -> Option<Col> {
            let h = s.trim().strip_prefix('#')?;
            if h.len() != 6 {
                return None;
            }
            let r = u8::from_str_radix(&h[0..2], 16).ok()?;
            let g = u8::from_str_radix(&h[2..4], 16).ok()?;
            let b = u8::from_str_radix(&h[4..6], 16).ok()?;
            Some(Col::rgb(r, g, b, alpha))
        }

        fn lerp_col(a: Col, b: Col, t: f32) -> Col {
            let t = t.clamp(0.0, 1.0);
            Col {
                r: a.r + (b.r - a.r) * t,
                g: a.g + (b.g - a.g) * t,
                b: a.b + (b.b - a.b) * t,
                a: a.a,
            }
        }

        fn rainbow_col(t: f32, alpha: f32) -> Col {
            let h = (t.fract() + 1.0).fract() * 6.0;
            let x = 1.0 - (h % 2.0 - 1.0).abs();
            let (r, g, b) = match h as i32 {
                0 => (1.0, x, 0.2),
                1 => (x, 1.0, 0.2),
                2 => (0.2, 1.0, x),
                3 => (0.2, x, 1.0),
                4 => (x, 0.2, 1.0),
                _ => (1.0, 0.2, x),
            };
            Col { r, g, b, a: alpha }
        }

        #[derive(Clone, Copy)]
        enum GlobalMode {
            Solid,
            VGrad(Col, Col),
            HGrad(Col, Col),
            Rainbow,
        }

        let raw_lines: Vec<&str> = art.lines().collect();
        if raw_lines.is_empty() {
            return;
        }

        let mut mode = GlobalMode::Solid;
        let mut start_idx = 0usize;
        let first = raw_lines[0].trim();
        if let Some(rest) = first.strip_prefix("@grad ") {
            let parts: Vec<&str> = rest.split_whitespace().collect();
            if parts.len() >= 2 {
                if let (Some(c1), Some(c2)) = (
                    parse_hex_col(parts[0], default_col.a),
                    parse_hex_col(parts[1], default_col.a),
                ) {
                    mode = GlobalMode::VGrad(c1, c2);
                    start_idx = 1;
                }
            }
        } else if let Some(rest) = first.strip_prefix("@hgrad ") {
            let parts: Vec<&str> = rest.split_whitespace().collect();
            if parts.len() >= 2 {
                if let (Some(c1), Some(c2)) = (
                    parse_hex_col(parts[0], default_col.a),
                    parse_hex_col(parts[1], default_col.a),
                ) {
                    mode = GlobalMode::HGrad(c1, c2);
                    start_idx = 1;
                }
            }
        } else if first.eq_ignore_ascii_case("@rainbow") {
            mode = GlobalMode::Rainbow;
            start_idx = 1;
        }

        let lines: Vec<&str> = raw_lines
            .into_iter()
            .skip(start_idx)
            .take(max_lines)
            .collect();
        if lines.is_empty() {
            return;
        }

        // Fast path: plain solid text without any `{#` color tags
        let has_tags = lines.iter().any(|l| l.contains("{#") || l.contains("{/}"));
        let cell_w = 7.4 * s;
        let line_h = 18.0 * s;

        unsafe {
            self.d2d_ctx
                .PushAxisAlignedClip(&rect, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
        }

        let total_rows = lines.len().max(1);
        for (row_idx, line) in lines.iter().enumerate() {
            let y = rect.top + row_idx as f32 * line_h;
            if y >= rect.bottom {
                break;
            }
            let row_t = if total_rows > 1 {
                row_idx as f32 / (total_rows - 1) as f32
            } else {
                0.0
            };
            let base_line_col = match mode {
                GlobalMode::Solid => default_col,
                GlobalMode::VGrad(c1, c2) => lerp_col(c1, c2, row_t),
                GlobalMode::HGrad(c1, _) => c1,
                GlobalMode::Rainbow => rainbow_col(row_t * 0.65, default_col.a),
            };

            if !has_tags
                && matches!(mode, GlobalMode::Solid | GlobalMode::VGrad(_, _))
                && !line.chars().any(|c| char_cell_width(c) > 1)
            {
                let clipped: String = line.chars().take(max_cols).collect();
                self.draw_text(
                    &clipped,
                    self.fmt_12.as_ref(),
                    D2D_RECT_F {
                        left: rect.left,
                        top: y,
                        right: rect.right,
                        bottom: y + line_h + 2.0 * s,
                    },
                    base_line_col,
                );
                continue;
            }

            // Parse inline `{#RRGGBB}`, `{#A->#B}`, `{/}` into visible (char, color) cells
            #[derive(Clone, Copy)]
            enum SegCol {
                Base,
                Solid(Col),
                HGrad(Col, Col),
            }
            let mut segs: Vec<(SegCol, Vec<char>)> = Vec::new();
            let mut cur_col = SegCol::Base;
            let mut cur_chars: Vec<char> = Vec::new();
            let mut vis_count = 0usize;
            let bytes = line.as_bytes();
            let mut i = 0usize;
            while i < bytes.len() && vis_count < max_cols {
                if bytes[i] == b'{' {
                    if let Some(rel_end) = line[i..].find('}') {
                        let tag = &line[i + 1..i + rel_end];
                        let parsed = if tag == "/" {
                            Some(SegCol::Base)
                        } else if let Some((a, b)) = tag.split_once("->") {
                            match (
                                parse_hex_col(a, default_col.a),
                                parse_hex_col(b, default_col.a),
                            ) {
                                (Some(c1), Some(c2)) => Some(SegCol::HGrad(c1, c2)),
                                _ => None,
                            }
                        } else {
                            parse_hex_col(tag, default_col.a).map(SegCol::Solid)
                        };
                        if let Some(next_col) = parsed {
                            if !cur_chars.is_empty() {
                                segs.push((cur_col, std::mem::take(&mut cur_chars)));
                            }
                            cur_col = next_col;
                            i += rel_end + 1;
                            continue;
                        }
                    }
                }
                if let Some(ch) = line[i..].chars().next() {
                    let cw = char_cell_width(ch);
                    if vis_count + cw > max_cols {
                        break;
                    }
                    cur_chars.push(ch);
                    vis_count += cw;
                    i += ch.len_utf8();
                } else {
                    break;
                }
            }
            if !cur_chars.is_empty() {
                segs.push((cur_col, cur_chars));
            }

            let mut col_idx = 0usize;
            let line_cols = vis_count.max(1);
            for (sc, chars) in segs {
                let seg_len = chars.len().max(1);
                for (si, ch) in chars.into_iter().enumerate() {
                    let cw = char_cell_width(ch);
                    if ch != ' ' {
                        let c = match sc {
                            SegCol::Solid(col) => col,
                            SegCol::HGrad(c1, c2) => {
                                let t = if seg_len > 1 {
                                    si as f32 / (seg_len - 1) as f32
                                } else {
                                    0.0
                                };
                                lerp_col(c1, c2, t)
                            }
                            SegCol::Base => match mode {
                                GlobalMode::HGrad(c1, c2) => {
                                    let t = if line_cols > 1 {
                                        col_idx as f32 / (line_cols - 1) as f32
                                    } else {
                                        0.0
                                    };
                                    lerp_col(c1, c2, t)
                                }
                                GlobalMode::Rainbow => {
                                    let ct = col_idx as f32 / max_cols.max(1) as f32;
                                    rainbow_col(ct * 0.65 + row_t * 0.35, default_col.a)
                                }
                                _ => base_line_col,
                            },
                        };
                        let cx = rect.left + col_idx as f32 * cell_w;
                        if cx < rect.right {
                            let mut buf = [0u8; 4];
                            let s_ch = ch.encode_utf8(&mut buf);
                            self.draw_text(
                                s_ch,
                                self.fmt_12.as_ref(),
                                D2D_RECT_F {
                                    left: cx,
                                    top: y,
                                    right: (cx + cell_w * (cw as f32 + 1.2)).min(rect.right),
                                    bottom: y + line_h + 2.0 * s,
                                },
                                c,
                            );
                        }
                    }
                    col_idx += cw;
                }
            }
        }

        unsafe {
            self.d2d_ctx.PopAxisAlignedClip();
        }
    }

    fn fill_rect(&self, rect: D2D_RECT_F, col: Col) {
        unsafe {
            self.brush.SetColor(&col.to_d2d());
            self.d2d_ctx.FillRectangle(&rect, &self.brush);
        }
    }

    fn fill_rounded(&self, rect: D2D_RECT_F, r: f32, col: Col) {
        unsafe {
            self.brush.SetColor(&col.to_d2d());
            let rr = D2D1_ROUNDED_RECT {
                rect,
                radiusX: r,
                radiusY: r,
            };
            self.d2d_ctx.FillRoundedRectangle(&rr, &self.brush);
        }
    }

    /// Draws a horizontal dense pixel-dot occupancy bar (2x4 fine micro-pixels, zero missing glyphs!)
    #[allow(clippy::too_many_arguments)]
    fn draw_pixel_meter(
        &self,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        pct: f32,
        heat: bool,
        solid_col: Col,
        pal: &ThemeColors,
        s: f32,
    ) {
        let dot = (2.1 * s).max(1.5);
        let step_x = (4.2 * s).max(3.0);
        let step_y = (3.8 * s).max(2.6);
        let cols = ((w / step_x).floor() as usize).max(1);
        let rows = ((h / step_y).floor() as usize).clamp(2, 4);
        let filled = ((pct.clamp(0.0, 100.0) / 100.0) * cols as f32).round() as usize;

        for c in 0..cols {
            let col = if c < filled {
                if heat {
                    let ratio = c as f32 / cols as f32;
                    if ratio < 0.52 {
                        pal.mint
                    } else if ratio < 0.80 {
                        pal.lime
                    } else {
                        pal.red
                    }
                } else {
                    solid_col
                }
            } else {
                pal.stip
            };
            let px = x + c as f32 * step_x;
            for r in 0..rows {
                let py = y + r as f32 * step_y;
                self.fill_rect(
                    D2D_RECT_F {
                        left: px,
                        top: py,
                        right: px + dot,
                        bottom: py + dot,
                    },
                    col,
                );
            }
        }
    }

    /// Draws a dense micro-pixel history wave (CPU upward / NET upward & mirrored downward)
    #[allow(clippy::too_many_arguments)]
    fn draw_pixel_wave<F>(
        &self,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        samples: &[f32],
        max_val: f32,
        inverted: bool,
        pal: &ThemeColors,
        s: f32,
        color_fn: F,
    ) where
        F: Fn(f32) -> Col,
    {
        let dot = (2.2 * s).max(1.5);
        let step_x = (4.8 * s).max(3.4);
        let step_y = (4.6 * s).max(3.2);
        let cols = ((w / step_x).floor() as usize).max(1);
        let rows = ((h / step_y).floor() as usize).max(2);
        let max_safe = max_val.max(0.001);

        let start = samples.len().saturating_sub(cols);
        let pad = cols.saturating_sub(samples.len());

        for c in 0..cols {
            let raw = if c < pad {
                0.0
            } else {
                samples.get(start + c - pad).copied().unwrap_or(0.0)
            };
            let lit_rows = ((raw.clamp(0.0, max_safe) / max_safe) * rows as f32).round() as usize;
            let active_col = color_fn(raw);
            let px = x + c as f32 * step_x;

            for r in 0..rows {
                let is_lit = if inverted {
                    r < lit_rows
                } else {
                    (rows - 1 - r) < lit_rows
                };
                let py = y + r as f32 * step_y;
                self.fill_rect(
                    D2D_RECT_F {
                        left: px,
                        top: py,
                        right: px + dot,
                        bottom: py + dot,
                    },
                    if is_lit { active_col } else { pal.stip },
                );
            }
        }
    }

    /// Draws a 3-band fixed-position micro-pixel continuous audio wave (smooth brightness modulation)
    #[allow(clippy::too_many_arguments)]
    fn draw_audio_band(
        &self,
        x: f32,
        y: f32,
        w: f32,
        label: &str,
        level: f32,
        wave: &[f32],
        sens: f32,
        base_col: Col,
        peak_col: Col,
        pal: &ThemeColors,
        s: f32,
    ) {
        let pct = (level * sens * 100.0).clamp(0.0, 100.0);
        let lbl_w = 46.0 * s;
        let pct_w = 44.0 * s;
        let bar_x = x + lbl_w;
        let bar_w = (w - lbl_w - pct_w).max(60.0);
        let bar_h = 34.0 * s;

        self.draw_text(
            label,
            self.fmt_12.as_ref(),
            D2D_RECT_F {
                left: x,
                top: y + 9.0 * s,
                right: bar_x,
                bottom: y + bar_h,
            },
            pal.dim,
        );

        let dot = (2.4 * s).max(1.7);
        let step_x = (5.4 * s).max(3.8);
        let step_y = (5.0 * s).max(3.5);
        let cols = ((bar_w / step_x).floor() as usize).max(1);
        let rows = ((bar_h / step_y).floor() as usize).max(3);
        let mid_r = (rows as f32 - 1.0) * 0.5;
        let dim_dot = Col::rgb(24, 28, 34, pal.text.a * 0.75);
        let slen = wave.len().max(1);

        for c in 0..cols {
            let pos = if cols > 1 {
                (c as f32 / (cols - 1) as f32) * (slen - 1) as f32
            } else {
                0.0
            };
            let i0 = (pos.floor() as usize).min(slen - 1);
            let i1 = (i0 + 1).min(slen - 1);
            let frac = pos - i0 as f32;
            let amp = ((wave.get(i0).copied().unwrap_or(0.0) * (1.0 - frac)
                + wave.get(i1).copied().unwrap_or(0.0) * frac)
                * sens)
                .clamp(0.0, 1.0);
            let edge_t = c as f32 / cols.max(1) as f32;
            let env = (edge_t * std::f32::consts::PI).sin().powf(0.25);
            let eff = (amp * env).clamp(0.0, 1.0);
            let half_span = eff * (mid_r + 0.65);

            let px = bar_x + c as f32 * step_x;
            for r in 0..rows {
                let dist = (r as f32 - mid_r).abs();
                let intensity = if half_span <= 0.04 {
                    if dist < 0.6 { 0.16 } else { 0.0 }
                } else {
                    (1.0 - ((dist - (half_span - 0.85)).max(0.0) / 1.15)).clamp(0.0, 1.0)
                };
                let col = if intensity <= 0.02 {
                    dim_dot
                } else {
                    let hc = if eff > 0.72 {
                        lerp_col(base_col, peak_col, (eff - 0.72) / 0.28)
                    } else {
                        base_col
                    };
                    lerp_col(dim_dot, hc, intensity)
                };
                let py = y + r as f32 * step_y;
                self.fill_rect(
                    D2D_RECT_F {
                        left: px,
                        top: py,
                        right: px + dot,
                        bottom: py + dot,
                    },
                    col,
                );
            }
        }

        let vc = if pct > 75.0 {
            peak_col
        } else if pct > 15.0 {
            base_col
        } else {
            pal.dim
        };
        self.draw_text(
            &format!("{:>3.0}%", pct),
            self.fmt_12_r.as_ref(),
            D2D_RECT_F {
                left: bar_x + bar_w,
                top: y + 9.0 * s,
                right: x + w,
                bottom: y + bar_h,
            },
            vc,
        );
    }

    fn paint_module_bg(&self, rect: D2D_RECT_F, cfg: &AppearanceConfig) {
        if cfg.bg_source == "black" || !cfg.acrylic_enabled || cfg.acrylic_scope != "modules" {
            return;
        }
        let alpha = cfg.acrylic_tint_alpha.clamp(0.0, 0.95);
        self.fill_rounded(rect, 6.0, Col::rgb(10, 12, 16, alpha));
    }

    pub fn render(
        &mut self,
        cfg: &AppConfig,
        snap: &TelemetrySnapshot,
        audio: &AudioSnapshot,
        work_insets: [f32; 4],
    ) -> bool {
        let w = self.width as f32;
        let h = self.height as f32;
        let [il, it, ir, ib] = work_insets;
        let wx = w * il;
        let wy = h * it;
        let ww = (w * (1.0 - il - ir)).max(320.0);
        let wh = (h * (1.0 - it - ib)).max(200.0);
        let sx = ww / 1920.0;
        let sy = wh / 1080.0;
        let s = sx.min(sy);

        self.ensure_fonts(&cfg.appearance, s);
        self.backdrop.sync(&self.d2d_ctx, &cfg.appearance);
        let pal = ThemeColors::from_cfg(&cfg.theme, cfg.appearance.fg_opacity);

        let bx = |x: f32, y: f32, bw: f32, bh: f32| D2D_RECT_F {
            left: wx + x * sx,
            top: wy + y * sy,
            right: wx + (x + bw) * sx,
            bottom: wy + (y + bh) * sy,
        };

        unsafe {
            self.d2d_ctx.BeginDraw();

            // Layer 1: Background Clear (TRUE transparent [0,0,0,0] for Wallpaper Engine overlay!)
            let is_we = cfg.appearance.bg_source == "wallpaper_engine";
            let full_dst = D2D_RECT_F {
                left: 0.0,
                top: 0.0,
                right: w,
                bottom: h,
            };
            if is_we {
                self.d2d_ctx.Clear(Some(&D2D1_COLOR_F {
                    r: 0.0,
                    g: 0.0,
                    b: 0.0,
                    a: 0.0,
                }));
                if cfg.appearance.acrylic_enabled && cfg.appearance.acrylic_scope == "fullscreen" {
                    let tint = cfg.appearance.acrylic_tint_alpha.clamp(0.0, 0.95);
                    if tint > 0.001 {
                        self.fill_rect(full_dst, Col::rgb(8, 10, 14, tint));
                    }
                }
            } else {
                self.d2d_ctx.Clear(Some(&D2D1_COLOR_F {
                    r: 0.0,
                    g: 0.0,
                    b: 0.0,
                    a: 1.0,
                }));
            }

            // Layer 1b: Local / Windows Static Wallpaper + optional fullscreen frosted blur
            if cfg.appearance.bg_source == "image" {
                if cfg.appearance.acrylic_enabled && cfg.appearance.acrylic_scope == "fullscreen" {
                    if let Some(bmp) = &self.backdrop.blur {
                        let sz = bmp.GetSize();
                        let src = self.backdrop.cover_src_rect(sz.width, sz.height, w, h);
                        ID2D1RenderTarget::DrawBitmap(
                            &self.d2d_ctx,
                            bmp,
                            Some(&full_dst),
                            1.0,
                            D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
                            Some(&src),
                        );
                        self.fill_rect(
                            full_dst,
                            Col::rgb(8, 10, 14, cfg.appearance.acrylic_tint_alpha.clamp(0.0, 0.95)),
                        );
                    }
                } else if let Some(bmp) = &self.backdrop.sharp {
                    let sz = bmp.GetSize();
                    let src = self.backdrop.cover_src_rect(sz.width, sz.height, w, h);
                    ID2D1RenderTarget::DrawBitmap(
                        &self.d2d_ctx,
                        bmp,
                        Some(&full_dst),
                        1.0,
                        D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
                        Some(&src),
                    );
                }
            }

            // ---------------------------------------------------------
            // 01 / Top Bar (48, 32, 1824, 40)
            // ---------------------------------------------------------
            if cfg.modules.show_top_bar {
            let r_top = bx(48.0, 32.0, 1824.0, 40.0);
            self.paint_module_bg(r_top, &cfg.appearance);
            let uh = if cfg.user_host_override.trim().is_empty() {
                format!("{}@{}", snap.username, snap.hostname)
            } else {
                cfg.user_host_override.clone()
            };
            let top_left = format!(
                "{}   ·   up {}   ·   IP {}",
                uh,
                format_uptime(snap.uptime_secs),
                snap.local_ip
            );
            let now_str = if cfg.clocks.use_12h {
                Local::now().format("%I:%M:%S %p").to_string()
            } else {
                Local::now().format("%H:%M:%S").to_string()
            };
            let top_right = format!("refresh {}ms     {}", cfg.refresh_ms, now_str);
            self.draw_text(
                &top_left,
                self.fmt_14.as_ref(),
                D2D_RECT_F {
                    left: r_top.left + 14.0 * s,
                    top: r_top.top,
                    right: r_top.left + 520.0 * s,
                    bottom: r_top.bottom,
                },
                pal.amber,
            );
            if let Some((center_txt, center_col)) =
                Self::build_top_bar_center(&cfg.modules.top_bar_center_mode, snap, &pal)
            {
                self.draw_text(
                    &center_txt,
                    self.fmt_14_c.as_ref(),
                    D2D_RECT_F {
                        left: r_top.left + 520.0 * s,
                        top: r_top.top,
                        right: r_top.right - 340.0 * s,
                        bottom: r_top.bottom,
                    },
                    center_col,
                );
            }
            self.draw_text(
                &top_right,
                self.fmt_14_r.as_ref(),
                D2D_RECT_F {
                    left: r_top.right - 340.0 * s,
                    top: r_top.top,
                    right: r_top.right - 14.0 * s,
                    bottom: r_top.bottom,
                },
                pal.white,
            );
            }

            // ---------------------------------------------------------
            // 02 / ScreenFetch (48, 96, 555, 252) — left width -5%
            // ---------------------------------------------------------
            if cfg.modules.show_screenfetch {
            let r_sf = bx(48.0, 96.0, 555.0, 252.0);
            self.paint_module_bg(r_sf, &cfg.appearance);
            if cfg.screenfetch.logo_preset == "canvas" {
                let expanded =
                    Self::expand_canvas_template(&cfg.screenfetch.custom_logo, cfg, snap);
                let full_rect = D2D_RECT_F {
                    left: r_sf.left + 12.0 * s,
                    top: r_sf.top + 10.0 * s,
                    right: r_sf.right - 12.0 * s,
                    bottom: r_sf.bottom - 10.0 * s,
                };
                self.draw_ascii_logo(&expanded, full_rect, pal.cyan, s, 12, 72);
            } else {
            let mut text_x = r_sf.left + 12.0 * s;
            if let Some(art) = logo_art(&cfg.screenfetch) {
                let logo_rect = D2D_RECT_F {
                    left: text_x,
                    top: r_sf.top + 12.0 * s,
                    right: text_x + 146.0 * s,
                    bottom: r_sf.bottom - 10.0 * s,
                };
                self.draw_ascii_logo(art, logo_rect, pal.cyan, s, 9, 18);
                text_x += 152.0 * s;
            }
            let sf = &cfg.screenfetch;
            let pick = |ov: &str, auto: &str| -> String {
                if ov.trim().is_empty() {
                    auto.to_string()
                } else {
                    ov.to_string()
                }
            };
            let mut sf_rows: Vec<(String, String)> = Vec::new();
            if sf.show_os {
                sf_rows.push(("OS: ".into(), pick(&sf.os_override, &snap.os_name)));
            }
            if sf.show_host {
                sf_rows.push(("Host: ".into(), pick(&sf.host_override, &snap.hostname)));
            }
            if sf.show_kernel {
                sf_rows.push(("Kernel: ".into(), pick(&sf.kernel_override, &snap.kernel_ver)));
            }
            if sf.show_cpu {
                let auto_cpu = format!(
                    "{} ({}) @ {:.1} GHz",
                    snap.cpu_brand,
                    snap.cpu_cores.len(),
                    snap.cpu_ghz
                );
                sf_rows.push(("CPU: ".into(), pick(&sf.cpu_override, &auto_cpu)));
            }
            if sf.show_gpu {
                sf_rows.push(("GPU: ".into(), pick(&sf.gpu_override, &snap.gpu_name)));
            }
            if sf.show_memory {
                let pct = if snap.mem_total_gib > 0.0 {
                    (snap.mem_used_gib / snap.mem_total_gib * 100.0).round()
                } else {
                    0.0
                };
                sf_rows.push((
                    "Memory: ".into(),
                    format!(
                        "{:.2} GiB / {:.1} GiB ({:.0}%)",
                        snap.mem_used_gib, snap.mem_total_gib, pct
                    ),
                ));
            }
            if sf.show_disk && snap.disk_total_gib > 0.0 {
                let pct = (snap.disk_used_gib / snap.disk_total_gib * 100.0).round();
                let tot_s = if snap.disk_total_gib >= 1024.0 {
                    format!("{:.2} TiB", snap.disk_total_gib / 1024.0)
                } else {
                    format!("{:.0} GiB", snap.disk_total_gib)
                };
                sf_rows.push((
                    format!("{}: ", snap.disk_label),
                    format!("{:.0} GiB / {} ({:.0}%)", snap.disk_used_gib, tot_s, pct),
                ));
            }
            if sf.show_shell {
                sf_rows.push(("Shell: ".into(), pick(&sf.shell_override, "PowerShell")));
            }
            let mut ry = r_sf.top + 12.0 * s;
            for (k, v) in sf_rows {
                let kw = (k.len() as f32) * 8.2 * s;
                self.draw_text(
                    &k,
                    self.fmt_13.as_ref(),
                    D2D_RECT_F {
                        left: text_x,
                        top: ry,
                        right: text_x + kw + 10.0 * s,
                        bottom: ry + 22.0 * s,
                    },
                    pal.amber,
                );
                self.draw_text(
                    &v,
                    self.fmt_13.as_ref(),
                    D2D_RECT_F {
                        left: text_x + kw,
                        top: ry,
                        right: r_sf.right - 10.0 * s,
                        bottom: ry + 22.0 * s,
                    },
                    pal.text,
                );
                ry += 23.0 * s;
            }
            }
            }

            // ---------------------------------------------------------
            // 03 / Clocks & Timers (48, 368, 555, 160) — uniform 20px gap
            // ---------------------------------------------------------
            if cfg.clocks.show {
                let r_clk = bx(48.0, 368.0, 555.0, 160.0);
                self.paint_module_bg(r_clk, &cfg.appearance);
                let mut cy = r_clk.top + 10.0 * s;
                self.draw_text(
                    "clocks & timers",
                    self.fmt_13_b.as_ref(),
                    D2D_RECT_F {
                        left: r_clk.left + 12.0 * s,
                        top: cy,
                        right: r_clk.right - 12.0 * s,
                        bottom: cy + 20.0 * s,
                    },
                    pal.cyan,
                );
                cy += 24.0 * s;

                let utc_now = Utc::now();
                for (idx, item) in cfg
                    .clocks
                    .items
                    .iter()
                    .filter(|c| c.enabled)
                    .take(4)
                    .enumerate()
                {
                    let Some(tz) = FixedOffset::east_opt((item.utc_offset_hours * 3600.0) as i32)
                        .or_else(|| FixedOffset::east_opt(0))
                    else {
                        continue;
                    };
                    let dt = utc_now.with_timezone(&tz);
                    let day_pct = (dt.num_seconds_from_midnight() as f32 / 86400.0) * 100.0;
                    let tstr = if cfg.clocks.use_12h {
                        dt.format("%I:%M:%S %p").to_string()
                    } else {
                        dt.format("%H:%M:%S").to_string()
                    };
                    let col = if idx % 2 == 0 { pal.mint } else { pal.lime };
                    self.draw_text(
                        &format!("[{}]", item.label),
                        self.fmt_13.as_ref(),
                        D2D_RECT_F {
                            left: r_clk.left + 12.0 * s,
                            top: cy,
                            right: r_clk.left + 78.0 * s,
                            bottom: cy + 20.0 * s,
                        },
                        pal.dim,
                    );
                    self.draw_text(
                        &tstr,
                        self.fmt_13.as_ref(),
                        D2D_RECT_F {
                            left: r_clk.left + 82.0 * s,
                            top: cy,
                            right: r_clk.left + 190.0 * s,
                            bottom: cy + 20.0 * s,
                        },
                        pal.white,
                    );
                    self.draw_pixel_meter(
                        r_clk.left + 210.0 * s,
                        cy + 3.0 * s,
                        290.0 * s,
                        12.0 * s,
                        day_pct,
                        false,
                        col,
                        &pal,
                        s,
                    );
                    self.draw_text(
                        &format!("{:>3.0}%", day_pct),
                        self.fmt_13_r.as_ref(),
                        D2D_RECT_F {
                            left: r_clk.right - 64.0 * s,
                            top: cy,
                            right: r_clk.right - 12.0 * s,
                            bottom: cy + 20.0 * s,
                        },
                        pal.dim,
                    );
                    cy += 22.0 * s;
                }

                let timers: Vec<&TimerItem> =
                    cfg.timers.iter().filter(|t| t.enabled).take(4).collect();
                if !timers.is_empty() {
                    let mut line = String::new();
                    for (i, t) in timers.iter().enumerate() {
                        if i > 0 {
                            line.push_str("    ");
                        }
                        line.push_str(&format!("Timer {} [{}] {}d", i, t.label, days_until(&t.date)));
                    }
                    self.draw_text(
                        &line,
                        self.fmt_13.as_ref(),
                        D2D_RECT_F {
                            left: r_clk.left + 12.0 * s,
                            top: cy + 4.0 * s,
                            right: r_clk.right - 12.0 * s,
                            bottom: r_clk.bottom - 6.0 * s,
                        },
                        pal.amber,
                    );
                }
            }

            // ---------------------------------------------------------
            // 03.5 / Audio 3-Band Fixed-Pixel Continuous Wave (48, 548, 584, 264)
            // ---------------------------------------------------------
            if cfg.audio.show {
                let r_aud = bx(48.0, 548.0, 555.0, 264.0);
                self.paint_module_bg(r_aud, &cfg.appearance);
                let sens = cfg.audio.sensitivity.clamp(0.2, 3.0);
                self.draw_text(
                    "audio   3-band pixel wave",
                    self.fmt_13_b.as_ref(),
                    D2D_RECT_F {
                        left: r_aud.left + 12.0 * s,
                        top: r_aud.top + 10.0 * s,
                        right: r_aud.right - 80.0 * s,
                        bottom: r_aud.top + 30.0 * s,
                    },
                    pal.pink,
                );
                self.draw_text(
                    if audio.active { "WASAPI" } else { "idle" },
                    self.fmt_11_r.as_ref(),
                    D2D_RECT_F {
                        left: r_aud.right - 80.0 * s,
                        top: r_aud.top + 11.0 * s,
                        right: r_aud.right - 12.0 * s,
                        bottom: r_aud.top + 30.0 * s,
                    },
                    pal.dim,
                );

                let aw = (r_aud.right - r_aud.left) - 24.0 * s;
                let ax = r_aud.left + 12.0 * s;
                self.draw_audio_band(
                    ax,
                    r_aud.top + 48.0 * s,
                    aw,
                    "BASS",
                    audio.bass,
                    &audio.bass_wave,
                    sens,
                    pal.mint,
                    pal.red,
                    &pal,
                    s,
                );
                self.draw_audio_band(
                    ax,
                    r_aud.top + 112.0 * s,
                    aw,
                    "MID",
                    audio.mid,
                    &audio.mid_wave,
                    sens,
                    pal.cyan,
                    pal.lime,
                    &pal,
                    s,
                );
                self.draw_audio_band(
                    ax,
                    r_aud.top + 176.0 * s,
                    aw,
                    "HIGH",
                    audio.high,
                    &audio.high_wave,
                    sens,
                    pal.purple,
                    pal.pink,
                    &pal,
                    s,
                );
            }

            // ---------------------------------------------------------
            // 04 / Note Left (48, 832, 555, 184) — bottom = 1016
            // ---------------------------------------------------------
            if cfg.note_left.show {
                let r_nl = bx(48.0, 832.0, 555.0, 184.0);
                self.paint_module_bg(r_nl, &cfg.appearance);
                self.draw_text(
                    &cfg.note_left.title,
                    self.fmt_13_b.as_ref(),
                    D2D_RECT_F {
                        left: r_nl.left + 12.0 * s,
                        top: r_nl.top + 10.0 * s,
                        right: r_nl.right - 12.0 * s,
                        bottom: r_nl.top + 30.0 * s,
                    },
                    pal.amber,
                );
                self.draw_text(
                    &cfg.note_left.content,
                    self.fmt_wrap.as_ref(),
                    D2D_RECT_F {
                        left: r_nl.left + 12.0 * s,
                        top: r_nl.top + 34.0 * s,
                        right: r_nl.right - 12.0 * s,
                        bottom: r_nl.bottom - 10.0 * s,
                    },
                    pal.cyan,
                );
            }

            // ---------------------------------------------------------
            // 05 / CPU (1317, 96, 555, 252) — symmetric with left column width (555), right edge 1872
            // ---------------------------------------------------------
            if cfg.modules.show_cpu {
            let r_cpu = bx(1317.0, 96.0, 555.0, 252.0);
            self.paint_module_bg(r_cpu, &cfg.appearance);
            let short_cpu = snap
                .cpu_brand
                .replace("AMD ", "")
                .replace("Intel(R) Core(TM) ", "")
                .replace(" Processor", "")
                .replace(" 8-Core", "");
            self.draw_text(
                &format!("cpu   {}", short_cpu),
                self.fmt_13_b.as_ref(),
                D2D_RECT_F {
                    left: r_cpu.left + 12.0 * s,
                    top: r_cpu.top + 10.0 * s,
                    right: r_cpu.right - 130.0 * s,
                    bottom: r_cpu.top + 30.0 * s,
                },
                pal.mint,
            );
            self.draw_text(
                &format!("{:.1} GHz   {:>2.0}%", snap.cpu_ghz, snap.cpu_total),
                self.fmt_13_r.as_ref(),
                D2D_RECT_F {
                    left: r_cpu.right - 150.0 * s,
                    top: r_cpu.top + 10.0 * s,
                    right: r_cpu.right - 12.0 * s,
                    bottom: r_cpu.top + 30.0 * s,
                },
                pal.white,
            );

            self.draw_text(
                "CPU",
                self.fmt_12.as_ref(),
                D2D_RECT_F {
                    left: r_cpu.left + 12.0 * s,
                    top: r_cpu.top + 34.0 * s,
                    right: r_cpu.left + 44.0 * s,
                    bottom: r_cpu.top + 52.0 * s,
                },
                pal.dim,
            );
            self.draw_pixel_meter(
                r_cpu.left + 48.0 * s,
                r_cpu.top + 36.0 * s,
                (r_cpu.right - r_cpu.left) - 60.0 * s,
                12.0 * s,
                snap.cpu_total,
                true,
                pal.mint,
                &pal,
                s,
            );

            // Left: CPU Pixel History Wave; Right: C0-C15 Intuitive Core Matrix
            let wave_y = r_cpu.top + 62.0 * s;
            let wave_h = (r_cpu.bottom - wave_y) - 14.0 * s;
            let wave_w = 222.0 * s;
            self.draw_pixel_wave(
                r_cpu.left + 12.0 * s,
                wave_y,
                wave_w,
                wave_h,
                &snap.cpu_history,
                100.0,
                false,
                &pal,
                s,
                |v| {
                    if v < 35.0 {
                        pal.mint
                    } else if v < 65.0 {
                        pal.lime
                    } else {
                        pal.red
                    }
                },
            );

            let cores = &snap.cpu_cores;
            let rows_n = cores.len().min(16).div_ceil(2);
            let c_x0 = r_cpu.left + 248.0 * s;
            let col_w = 148.0 * s;
            let row_h = (wave_h / rows_n.max(1) as f32).min(21.0 * s);
            for i in 0..rows_n {
                let cy = wave_y + i as f32 * row_h;
                for (col_idx, core_idx) in [(0, i), (1, i + rows_n)] {
                    if let Some(&val) = cores.get(core_idx) {
                        let cx = c_x0 + col_idx as f32 * col_w;
                        self.draw_text(
                            &format!("C{:<2}", core_idx),
                            self.fmt_11.as_ref(),
                            D2D_RECT_F {
                                left: cx,
                                top: cy,
                                right: cx + 28.0 * s,
                                bottom: cy + 16.0 * s,
                            },
                            pal.white,
                        );
                        self.draw_pixel_meter(
                            cx + 30.0 * s,
                            cy + 2.0 * s,
                            72.0 * s,
                            10.0 * s,
                            val,
                            true,
                            pal.mint,
                            &pal,
                            s,
                        );
                        self.draw_text(
                            &format!("{:>2.0}%", val),
                            self.fmt_11_r.as_ref(),
                            D2D_RECT_F {
                                left: cx + 104.0 * s,
                                top: cy,
                                right: cx + 138.0 * s,
                                bottom: cy + 16.0 * s,
                            },
                            if val > 55.0 { pal.red } else { pal.mint },
                        );
                    }
                }
            }
            }

            // ---------------------------------------------------------
            // 06 / GPU (1317, 368, 555, 76)
            // ---------------------------------------------------------
            if cfg.modules.show_gpu {
                let r_gpu = bx(1317.0, 368.0, 555.0, 76.0);
                self.paint_module_bg(r_gpu, &cfg.appearance);
                self.draw_text(
                    &format!("gpu   {}", snap.gpu_name),
                    self.fmt_13_b.as_ref(),
                    D2D_RECT_F {
                        left: r_gpu.left + 12.0 * s,
                        top: r_gpu.top + 10.0 * s,
                        right: r_gpu.right - 70.0 * s,
                        bottom: r_gpu.top + 30.0 * s,
                    },
                    pal.cyan,
                );
                self.draw_text(
                    &format!("{:>2.0}%", snap.gpu_usage_pct),
                    self.fmt_13_r.as_ref(),
                    D2D_RECT_F {
                        left: r_gpu.right - 64.0 * s,
                        top: r_gpu.top + 10.0 * s,
                        right: r_gpu.right - 12.0 * s,
                        bottom: r_gpu.top + 30.0 * s,
                    },
                    pal.white,
                );

                let gy = r_gpu.top + 40.0 * s;
                self.draw_text(
                    "Core",
                    self.fmt_12.as_ref(),
                    D2D_RECT_F {
                        left: r_gpu.left + 12.0 * s,
                        top: gy,
                        right: r_gpu.left + 50.0 * s,
                        bottom: gy + 20.0 * s,
                    },
                    pal.dim,
                );
                self.draw_pixel_meter(
                    r_gpu.left + 54.0 * s,
                    gy + 2.0 * s,
                    150.0 * s,
                    11.0 * s,
                    snap.gpu_usage_pct,
                    false,
                    pal.cyan,
                    &pal,
                    s,
                );
                self.draw_text(
                    &format!("{:>2.0}%", snap.gpu_usage_pct),
                    self.fmt_12_r.as_ref(),
                    D2D_RECT_F {
                        left: r_gpu.left + 208.0 * s,
                        top: gy,
                        right: r_gpu.left + 250.0 * s,
                        bottom: gy + 20.0 * s,
                    },
                    pal.white,
                );

                let vram_pct = if snap.gpu_vram_total_gib > 0.0 {
                    snap.gpu_vram_used_gib / snap.gpu_vram_total_gib * 100.0
                } else {
                    0.0
                };
                self.draw_text(
                    "VRAM",
                    self.fmt_12.as_ref(),
                    D2D_RECT_F {
                        left: r_gpu.left + 272.0 * s,
                        top: gy,
                        right: r_gpu.left + 312.0 * s,
                        bottom: gy + 20.0 * s,
                    },
                    pal.dim,
                );
                self.draw_pixel_meter(
                    r_gpu.left + 316.0 * s,
                    gy + 2.0 * s,
                    140.0 * s,
                    11.0 * s,
                    vram_pct,
                    false,
                    pal.purple,
                    &pal,
                    s,
                );
                self.draw_text(
                    &format!("{:.1}/{:.0}G", snap.gpu_vram_used_gib, snap.gpu_vram_total_gib),
                    self.fmt_12_r.as_ref(),
                    D2D_RECT_F {
                        left: r_gpu.right - 92.0 * s,
                        top: gy,
                        right: r_gpu.right - 12.0 * s,
                        bottom: gy + 20.0 * s,
                    },
                    pal.white,
                );
            }

            // ---------------------------------------------------------
            // 04 / Note Right Vertical (1317, 464, 188, 552) — width 188 unchanged, gap 16 unchanged
            // ---------------------------------------------------------
            if cfg.note_right.show {
                let r_nr = bx(1317.0, 464.0, 188.0, 552.0);
                self.paint_module_bg(r_nr, &cfg.appearance);
                self.draw_text(
                    &cfg.note_right.title,
                    self.fmt_13_b.as_ref(),
                    D2D_RECT_F {
                        left: r_nr.left + 12.0 * s,
                        top: r_nr.top + 10.0 * s,
                        right: r_nr.right - 12.0 * s,
                        bottom: r_nr.top + 30.0 * s,
                    },
                    pal.amber,
                );
                self.draw_text(
                    &cfg.note_right.content,
                    self.fmt_wrap.as_ref(),
                    D2D_RECT_F {
                        left: r_nr.left + 12.0 * s,
                        top: r_nr.top + 36.0 * s,
                        right: r_nr.right - 12.0 * s,
                        bottom: r_nr.bottom - 10.0 * s,
                    },
                    pal.cyan,
                );
            }

            // ---------------------------------------------------------
            // 10 / APPS (1521, 464, 351, 156) — right edge 1872 unchanged
            // ---------------------------------------------------------
            if cfg.modules.show_apps {
                let r_app = bx(1521.0, 464.0, 351.0, 156.0);
                self.paint_module_bg(r_app, &cfg.appearance);
                self.draw_text(
                    "apps",
                    self.fmt_13_b.as_ref(),
                    D2D_RECT_F {
                        left: r_app.left + 12.0 * s,
                        top: r_app.top + 10.0 * s,
                        right: r_app.left + 100.0 * s,
                        bottom: r_app.top + 28.0 * s,
                    },
                    pal.red,
                );
                self.draw_text(
                    &format!("apps only · {} running", snap.total_running_apps),
                    self.fmt_11_r.as_ref(),
                    D2D_RECT_F {
                        left: r_app.left + 110.0 * s,
                        top: r_app.top + 11.0 * s,
                        right: r_app.right - 12.0 * s,
                        bottom: r_app.top + 28.0 * s,
                    },
                    pal.dim,
                );
                let mut ay = r_app.top + 32.0 * s;
                self.draw_text(
                    "App",
                    self.fmt_11.as_ref(),
                    D2D_RECT_F {
                        left: r_app.left + 12.0 * s,
                        top: ay,
                        right: r_app.left + 180.0 * s,
                        bottom: ay + 16.0 * s,
                    },
                    pal.dim,
                );
                self.draw_text(
                    "Procs   Mem   Cpu%",
                    self.fmt_11_r.as_ref(),
                    D2D_RECT_F {
                        left: r_app.left + 180.0 * s,
                        top: ay,
                        right: r_app.right - 12.0 * s,
                        bottom: ay + 16.0 * s,
                    },
                    pal.dim,
                );
                ay += 19.0 * s;

                for (idx, app) in snap.running_apps.iter().enumerate() {
                    let short_name: String = app.name.chars().take(15).collect();
                    self.draw_text(
                        &short_name,
                        self.fmt_12.as_ref(),
                        D2D_RECT_F {
                            left: r_app.left + 12.0 * s,
                            top: ay,
                            right: r_app.left + 166.0 * s,
                            bottom: ay + 18.0 * s,
                        },
                        if idx < 2 { pal.mint } else { pal.white },
                    );
                    self.draw_text(
                        &format!(
                            "x{:<2} {:>5} {:>4.1}%",
                            app.proc_count.min(99),
                            format_bytes_short(app.mem_bytes),
                            app.cpu_pct
                        ),
                        self.fmt_12_r.as_ref(),
                        D2D_RECT_F {
                            left: r_app.left + 166.0 * s,
                            top: ay,
                            right: r_app.right - 12.0 * s,
                            bottom: ay + 18.0 * s,
                        },
                        if app.cpu_pct > 2.0 { pal.lime } else { pal.mint },
                    );
                    ay += 19.0 * s;
                }
            }

            // ---------------------------------------------------------
            // 07 / MEM (1521, 640, 351, 144)
            // ---------------------------------------------------------
            if cfg.modules.show_mem {
                let r_mem = bx(1521.0, 640.0, 351.0, 144.0);
                self.paint_module_bg(r_mem, &cfg.appearance);
                self.draw_text(
                    "mem",
                    self.fmt_13_b.as_ref(),
                    D2D_RECT_F {
                        left: r_mem.left + 12.0 * s,
                        top: r_mem.top + 10.0 * s,
                        right: r_mem.left + 120.0 * s,
                        bottom: r_mem.top + 28.0 * s,
                    },
                    pal.lime,
                );
                self.draw_text(
                    &format!("{:.1} GiB", snap.mem_total_gib),
                    self.fmt_12_r.as_ref(),
                    D2D_RECT_F {
                        left: r_mem.right - 120.0 * s,
                        top: r_mem.top + 10.0 * s,
                        right: r_mem.right - 12.0 * s,
                        bottom: r_mem.top + 28.0 * s,
                    },
                    pal.white,
                );
                let tot = snap.mem_total_gib.max(0.1);
                let rows = [
                    ("Used", snap.mem_used_gib, snap.mem_used_gib / tot * 100.0, pal.red),
                    ("Avail", snap.mem_avail_gib, snap.mem_avail_gib / tot * 100.0, pal.lime),
                    ("Cache", snap.mem_cached_gib, snap.mem_cached_gib / tot * 100.0, pal.cyan),
                    (
                        "Commit",
                        snap.mem_commit_gib,
                        snap.mem_commit_gib / snap.mem_commit_total_gib.max(0.1) * 100.0,
                        pal.amber,
                    ),
                ];
                let mut my = r_mem.top + 36.0 * s;
                for (lbl, gib, pct, col) in rows {
                    self.draw_text(
                        lbl,
                        self.fmt_12.as_ref(),
                        D2D_RECT_F {
                            left: r_mem.left + 12.0 * s,
                            top: my,
                            right: r_mem.left + 68.0 * s,
                            bottom: my + 20.0 * s,
                        },
                        pal.dim,
                    );
                    let mem_bar_w = ((r_mem.right - r_mem.left) - 188.0 * s).max(80.0 * s);
                    self.draw_pixel_meter(
                        r_mem.left + 72.0 * s,
                        my + 2.0 * s,
                        mem_bar_w,
                        11.0 * s,
                        pct,
                        false,
                        col,
                        &pal,
                        s,
                    );
                    self.draw_text(
                        &format!("{:>4.1}G {:>2.0}%", gib, pct),
                        self.fmt_11_r.as_ref(),
                        D2D_RECT_F {
                            left: r_mem.right - 108.0 * s,
                            top: my + 1.0 * s,
                            right: r_mem.right - 12.0 * s,
                            bottom: my + 20.0 * s,
                        },
                        pal.white,
                    );
                    my += 24.0 * s;
                }
            }

            // ---------------------------------------------------------
            // 09 / NET (1521, 804, 351, 212) — uniform 20px gap (784 -> 804), bottom = 1016
            // ---------------------------------------------------------
            if cfg.modules.show_net {
                let r_net = bx(1521.0, 804.0, 351.0, 212.0);
                self.paint_module_bg(r_net, &cfg.appearance);
                let short_if: String = snap.net_iface.chars().take(16).collect();
                self.draw_text(
                    &format!("net   {}", short_if),
                    self.fmt_13_b.as_ref(),
                    D2D_RECT_F {
                        left: r_net.left + 12.0 * s,
                        top: r_net.top + 10.0 * s,
                        right: r_net.right - 90.0 * s,
                        bottom: r_net.top + 28.0 * s,
                    },
                    pal.purple,
                );
                self.draw_text(
                    "auto scale",
                    self.fmt_11_r.as_ref(),
                    D2D_RECT_F {
                        left: r_net.right - 90.0 * s,
                        top: r_net.top + 11.0 * s,
                        right: r_net.right - 12.0 * s,
                        bottom: r_net.top + 28.0 * s,
                    },
                    pal.dim,
                );

                self.draw_text(
                    &format!("▼ {}", format_speed(snap.net_down_bps)),
                    self.fmt_12.as_ref(),
                    D2D_RECT_F {
                        left: r_net.left + 12.0 * s,
                        top: r_net.top + 32.0 * s,
                        right: r_net.right - 100.0 * s,
                        bottom: r_net.top + 50.0 * s,
                    },
                    pal.white,
                );
                self.draw_text(
                    &format!("Tot {}", format_bytes_short(snap.net_down_total_bytes)),
                    self.fmt_11_r.as_ref(),
                    D2D_RECT_F {
                        left: r_net.right - 110.0 * s,
                        top: r_net.top + 33.0 * s,
                        right: r_net.right - 12.0 * s,
                        bottom: r_net.top + 50.0 * s,
                    },
                    pal.dim,
                );

                let nw = (r_net.right - r_net.left) - 24.0 * s;
                let dn_max = snap.net_down_history.iter().copied().fold(1024.0f32, f32::max);
                self.draw_pixel_wave(
                    r_net.left + 12.0 * s,
                    r_net.top + 54.0 * s,
                    nw,
                    58.0 * s,
                    &snap.net_down_history,
                    dn_max,
                    false,
                    &pal,
                    s,
                    |v| if v < dn_max * 0.55 { pal.purple } else { pal.cyan },
                );

                // Center divider line
                self.fill_rect(
                    D2D_RECT_F {
                        left: r_net.left + 12.0 * s,
                        top: r_net.top + 117.0 * s,
                        right: r_net.right - 12.0 * s,
                        bottom: r_net.top + 118.0 * s,
                    },
                    pal.div,
                );

                let up_max = snap.net_up_history.iter().copied().fold(1024.0f32, f32::max);
                self.draw_pixel_wave(
                    r_net.left + 12.0 * s,
                    r_net.top + 122.0 * s,
                    nw,
                    58.0 * s,
                    &snap.net_up_history,
                    up_max,
                    true,
                    &pal,
                    s,
                    |v| if v < up_max * 0.55 { pal.pink } else { pal.red },
                );

                self.draw_text(
                    &format!("▲ {}", format_speed(snap.net_up_bps)),
                    self.fmt_12.as_ref(),
                    D2D_RECT_F {
                        left: r_net.left + 12.0 * s,
                        top: r_net.top + 186.0 * s,
                        right: r_net.right - 100.0 * s,
                        bottom: r_net.bottom - 4.0 * s,
                    },
                    pal.white,
                );
                self.draw_text(
                    &format!("Tot {}", format_bytes_short(snap.net_up_total_bytes)),
                    self.fmt_11_r.as_ref(),
                    D2D_RECT_F {
                        left: r_net.right - 110.0 * s,
                        top: r_net.top + 187.0 * s,
                        right: r_net.right - 12.0 * s,
                        bottom: r_net.bottom - 4.0 * s,
                    },
                    pal.dim,
                );
            }

            // Optional VHS scanline overlay
            if cfg.vhs_scanlines {
                let sc = Col::rgb(0, 0, 0, 0.25);
                let mut sy_line = 0.0;
                while sy_line < h {
                    self.brush.SetColor(&sc.to_d2d());
                    self.d2d_ctx.DrawLine(
                        D2D_POINT_2F { x: 0.0, y: sy_line },
                        D2D_POINT_2F { x: w, y: sy_line },
                        &self.brush,
                        1.0,
                        None,
                    );
                    sy_line += 3.0;
                }
            }

            let end_res = self.d2d_ctx.EndDraw(None, None);
            let pres_hr = self.swapchain.Present(1, DXGI_PRESENT(0));
            const D2DERR_RECREATE_TARGET: i32 = 0x8899_000Cu32 as i32;
            const DXGI_ERROR_DEVICE_REMOVED: i32 = 0x887A_0005u32 as i32;
            const DXGI_ERROR_DEVICE_RESET: i32 = 0x887A_0007u32 as i32;
            let lost_d2d = end_res
                .err()
                .is_some_and(|e| e.code().0 == D2DERR_RECREATE_TARGET);
            let lost_dxgi =
                pres_hr.0 == DXGI_ERROR_DEVICE_REMOVED || pres_hr.0 == DXGI_ERROR_DEVICE_RESET;
            lost_d2d || lost_dxgi
        }
    }
}

/// Returns monospaced cell width: 2 for CJK / Fullwidth characters, 1 otherwise.
fn char_cell_width(c: char) -> usize {
    let u = c as u32;
    if (0x1100..=0x115F).contains(&u)
        || (0x2E80..=0x9FFF).contains(&u)
        || (0xAC00..=0xD7A3).contains(&u)
        || (0xF900..=0xFAFF).contains(&u)
        || (0xFE10..=0xFE6F).contains(&u)
        || (0xFF00..=0xFF60).contains(&u)
        || (0xFFE0..=0xFFE6).contains(&u)
    {
        2
    } else {
        1
    }
}

fn resolve_font_family(cfg: &AppearanceConfig) -> String {
    match cfg.font_preset.as_str() {
        "CascadiaCode" => "Cascadia Code".into(),
        "Consolas" => "Consolas".into(),
        "CourierNew" => "Courier New".into(),
        "Custom" => {
            if !cfg.custom_font_path.trim().is_empty() {
                cfg.custom_font_path.trim().to_string()
            } else {
                "Cascadia Mono".into()
            }
        }
        _ => "Cascadia Mono".into(),
    }
}

fn days_until(date_str: &str) -> i64 {
    let today = Local::now().date_naive();
    let trimmed = date_str.trim();
    if let Ok(full) = NaiveDate::parse_from_str(trimmed, "%Y-%m-%d") {
        return (full - today).num_days().max(0);
    }
    let parts: Vec<&str> = trimmed.split(['-', '/']).collect();
    if parts.len() == 2 {
        if let (Ok(m), Ok(d)) = (parts[0].parse::<u32>(), parts[1].parse::<u32>()) {
            if let Some(mut target) = NaiveDate::from_ymd_opt(today.year(), m, d) {
                if target < today {
                    if let Some(next_y) = NaiveDate::from_ymd_opt(today.year() + 1, m, d) {
                        target = next_y;
                    }
                }
                return (target - today).num_days();
            }
        }
    }
    0
}
