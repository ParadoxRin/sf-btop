use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;
use std::sync::OnceLock;
use std::time::SystemTime;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AppConfig {
    pub user_host_override: String,
    pub refresh_ms: u64,
    pub vhs_scanlines: bool,
    pub show_guide_borders: bool,
    pub screenfetch: ScreenFetchConfig,
    pub clocks: ClocksConfig,
    pub timers: Vec<TimerItem>,
    pub note_left: NoteConfig,
    pub note_right: NoteConfig,
    pub audio: AudioConfig,
    pub appearance: AppearanceConfig,
    pub theme: ThemeConfig,
    pub modules: ModulesConfig,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct ThemeConfig {
    pub preset: String, // "btop" | "tokyo" | "cyberpunk" | "gruvbox" | "aperture" | "custom"
    pub text: [u8; 3],
    pub highlight: [u8; 3],
    pub dim: [u8; 3],
    pub accent: [u8; 3],
    pub cyan: [u8; 3],
    pub primary: [u8; 3],
    pub warn: [u8; 3],
    pub hot: [u8; 3],
    pub net: [u8; 3],
    pub audio: [u8; 3],
}

impl ThemeConfig {
    pub fn from_preset(preset: &str) -> Self {
        match preset {
            "tokyo" => Self {
                preset: "tokyo".into(),
                text: [192, 202, 245],
                highlight: [235, 240, 255],
                dim: [96, 108, 150],
                accent: [224, 175, 104],
                cyan: [125, 207, 255],
                primary: [158, 206, 106],
                warn: [224, 175, 104],
                hot: [247, 118, 142],
                net: [187, 154, 247],
                audio: [247, 118, 142],
            },
            "cyberpunk" => Self {
                preset: "cyberpunk".into(),
                text: [226, 236, 250],
                highlight: [255, 255, 255],
                dim: [108, 118, 148],
                accent: [252, 238, 10],
                cyan: [0, 240, 255],
                primary: [0, 255, 159],
                warn: [252, 238, 10],
                hot: [255, 42, 109],
                net: [179, 98, 255],
                audio: [255, 42, 109],
            },
            "gruvbox" => Self {
                preset: "gruvbox".into(),
                text: [235, 219, 178],
                highlight: [251, 241, 199],
                dim: [146, 131, 116],
                accent: [250, 189, 47],
                cyan: [131, 165, 152],
                primary: [184, 187, 38],
                warn: [254, 128, 25],
                hot: [251, 73, 52],
                net: [211, 134, 155],
                audio: [254, 128, 25],
            },
            "aperture" => Self {
                preset: "aperture".into(),
                text: [255, 186, 92],
                highlight: [255, 224, 168],
                dim: [154, 101, 40],
                accent: [255, 140, 0],
                cyan: [255, 210, 125],
                primary: [255, 176, 66],
                warn: [255, 122, 0],
                hot: [255, 59, 31],
                net: [255, 160, 51],
                audio: [255, 94, 0],
            },
            _ => Self {
                preset: "btop".into(),
                text: [212, 212, 212],
                highlight: [236, 239, 244],
                dim: [90, 98, 110],
                accent: [216, 166, 87],
                cyan: [103, 176, 232],
                primary: [126, 214, 138],
                warn: [184, 233, 134],
                hot: [224, 82, 82],
                net: [156, 122, 224],
                audio: [216, 108, 163],
            },
        }
    }
}

impl Default for ThemeConfig {
    fn default() -> Self {
        Self::from_preset("btop")
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AppearanceConfig {
    pub bg_source: String,        // "wallpaper_engine" | "image" | "black"
    pub renderer_backend: String, // "auto" | "dx12" | "vulkan"
    pub wallpaper_path: String,
    pub acrylic_enabled: bool,
    pub acrylic_scope: String,   // "modules" | "fullscreen"
    pub acrylic_blur: f32,       // 0.0 .. 24.0
    pub acrylic_tint_alpha: f32, // 0.0 .. 0.95 (dark acrylic tint)
    pub acrylic_noise: f32,      // 0.0 .. 0.15
    pub fg_opacity: f32,         // 0.2 .. 1.0
    pub font_preset: String,     // "CascadiaMono" | "CascadiaCode" | "Consolas" | "CourierNew" | "Custom"
    pub custom_font_path: String,
    pub console_theme: String,   // "system" | "dark" | "light"
}

impl Default for AppearanceConfig {
    fn default() -> Self {
        Self {
            bg_source: "wallpaper_engine".into(),
            renderer_backend: "auto".into(),
            wallpaper_path: String::new(),
            acrylic_enabled: true,
            acrylic_scope: "fullscreen".into(),
            acrylic_blur: 10.0,
            acrylic_tint_alpha: 0.45,
            acrylic_noise: 0.04,
            fg_opacity: 0.95,
            font_preset: "CascadiaMono".into(),
            custom_font_path: String::new(),
            console_theme: "system".into(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AudioConfig {
    pub show: bool,
    pub sensitivity: f32,
}

impl Default for AudioConfig {
    fn default() -> Self {
        Self {
            show: true,
            sensitivity: 1.0,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct ScreenFetchConfig {
    pub logo_preset: String, // "win11" | "arch" | "minimal" | "custom" | "none"
    pub custom_logo: String,
    pub show_os: bool,
    pub show_host: bool,
    pub show_kernel: bool,
    pub show_cpu: bool,
    pub show_gpu: bool,
    pub show_memory: bool,
    pub show_disk: bool,
    pub disk_letter: String,
    pub show_shell: bool,
    pub os_override: String,
    pub host_override: String,
    pub kernel_override: String,
    pub cpu_override: String,
    pub gpu_override: String,
    pub shell_override: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct ClocksConfig {
    pub show: bool,
    pub use_12h: bool,
    pub items: Vec<ClockItem>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ClockItem {
    pub label: String,
    pub utc_offset_hours: f32,
    pub enabled: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TimerItem {
    pub label: String,
    pub date: String, // "MM-DD" or "YYYY-MM-DD"
    pub enabled: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct NoteConfig {
    pub show: bool,
    pub title: String,
    pub content: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct ModulesConfig {
    pub show_top_bar: bool,
    pub top_bar_center_mode: String, // "auto" | "music" | "calendar" | "alerts" | "tips" | "off"
    pub show_screenfetch: bool,
    pub show_cpu: bool,
    pub show_gpu: bool,
    pub show_mem: bool,
    pub show_net: bool,
    pub show_apps: bool,
    pub max_apps: usize,
    pub net_interface_filter: String,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            user_host_override: String::new(),
            refresh_ms: 1200,
            vhs_scanlines: false,
            show_guide_borders: false,
            screenfetch: ScreenFetchConfig::default(),
            clocks: ClocksConfig::default(),
            timers: vec![
                TimerItem {
                    label: "NEW YEAR".into(),
                    date: "01-01".into(),
                    enabled: true,
                },
                TimerItem {
                    label: "BIRTHDAY".into(),
                    date: "04-05".into(),
                    enabled: true,
                },
            ],
            note_left: NoteConfig {
                show: true,
                title: "note".into(),
                content: "Focus · Deep Work\n- Custom desktop wallpaper".into(),
            },
            note_right: NoteConfig {
                show: true,
                title: "todo".into(),
                content: "- Check system stats\n- Stay hydrated\n- Ship project".into(),
            },
            audio: AudioConfig::default(),
            appearance: AppearanceConfig::default(),
            theme: ThemeConfig::default(),
            modules: ModulesConfig::default(),
        }
    }
}

impl Default for ScreenFetchConfig {
    fn default() -> Self {
        Self {
            logo_preset: "win11".into(),
            custom_logo: "┌────────────┐\n│  > _       │\n│  SF × BTOP │\n└────────────┘".into(),
            show_os: true,
            show_host: true,
            show_kernel: true,
            show_cpu: true,
            show_gpu: true,
            show_memory: true,
            show_disk: true,
            disk_letter: "C".into(),
            show_shell: false,
            os_override: String::new(),
            host_override: String::new(),
            kernel_override: String::new(),
            cpu_override: String::new(),
            gpu_override: String::new(),
            shell_override: "PowerShell".into(),
        }
    }
}

impl Default for ClocksConfig {
    fn default() -> Self {
        Self {
            show: true,
            use_12h: false,
            items: vec![
                ClockItem {
                    label: "SYD".into(),
                    utc_offset_hours: 11.0,
                    enabled: true,
                },
                ClockItem {
                    label: "BJS".into(),
                    utc_offset_hours: 8.0,
                    enabled: true,
                },
                ClockItem {
                    label: "TYO".into(),
                    utc_offset_hours: 9.0,
                    enabled: true,
                },
            ],
        }
    }
}

impl Default for NoteConfig {
    fn default() -> Self {
        Self {
            show: true,
            title: "note".into(),
            content: String::new(),
        }
    }
}

impl Default for ModulesConfig {
    fn default() -> Self {
        Self {
            show_top_bar: true,
            top_bar_center_mode: "auto".into(),
            show_screenfetch: true,
            show_cpu: true,
            show_gpu: true,
            show_mem: true,
            show_net: true,
            show_apps: true,
            max_apps: 5,
            net_interface_filter: String::new(),
        }
    }
}

static CONFIG_PATH_CACHE: OnceLock<PathBuf> = OnceLock::new();

pub fn config_path() -> PathBuf {
    CONFIG_PATH_CACHE
        .get_or_init(|| {
            if let Ok(exe) = std::env::current_exe() {
                if let Some(dir) = exe.parent() {
                    let candidate = dir.join("config.json");
                    if candidate.exists() {
                        if fs::OpenOptions::new().write(true).open(&candidate).is_ok() {
                            return candidate;
                        }
                    } else {
                        let probe = dir.join(".sf_btop_write_test");
                        if fs::write(&probe, b"").is_ok() {
                            let _ = fs::remove_file(&probe);
                            return candidate;
                        }
                    }
                }
            }
            if let Ok(appdata) = std::env::var("APPDATA") {
                let dir = PathBuf::from(appdata).join("sf-btop");
                let _ = fs::create_dir_all(&dir);
                return dir.join("config.json");
            }
            PathBuf::from("config.json")
        })
        .clone()
}

pub fn load_or_create_config() -> (AppConfig, Option<SystemTime>) {
    let path = config_path();
    if let Ok(text) = fs::read_to_string(&path) {
        if let Ok(cfg) = serde_json::from_str::<AppConfig>(&text) {
            let mtime = fs::metadata(&path).and_then(|m| m.modified()).ok();
            return (cfg, mtime);
        }
    }
    let cfg = AppConfig::default();
    let _ = save_config(&cfg);
    let mtime = fs::metadata(&path).and_then(|m| m.modified()).ok();
    (cfg, mtime)
}

pub fn save_config(cfg: &AppConfig) -> std::io::Result<()> {
    let path = config_path();
    let json = serde_json::to_string_pretty(cfg)?;
    let tmp = path.with_extension("json.tmp");
    if fs::write(&tmp, &json).is_ok() {
        if fs::rename(&tmp, &path).is_ok() {
            return Ok(());
        }
        let _ = fs::remove_file(&tmp);
    }
    fs::write(path, json)
}

pub fn check_hot_reload(last_mtime: &mut Option<SystemTime>) -> Option<AppConfig> {
    let path = config_path();
    let mtime = fs::metadata(&path).and_then(|m| m.modified()).ok()?;
    if Some(mtime) != *last_mtime {
        if let Ok(text) = fs::read_to_string(&path) {
            if let Ok(cfg) = serde_json::from_str::<AppConfig>(&text) {
                *last_mtime = Some(mtime);
                return Some(cfg);
            }
        }
    }
    None
}

pub fn logo_art(cfg: &ScreenFetchConfig) -> Option<&str> {
    match cfg.logo_preset.as_str() {
        "none" => None,
        "arch" => Some(
            "      /\\\n     /  \\\n    /\\   \\\n   /      \\\n  /   ,,   \\\n /   |  |  -\\\n/_-''    ''-_\\",
        ),
        "minimal" => Some(
            "┌────────────┐\n│  > _       │\n│  SF × BTOP │\n│  LIVE.EXE  │\n└────────────┘",
        ),
        "custom" => Some(cfg.custom_logo.as_str()),
        _ => Some(
            "██████  ██████\n██████  ██████\n██████  ██████\n\n██████  ██████\n██████  ██████\n██████  ██████",
        ),
    }
}
