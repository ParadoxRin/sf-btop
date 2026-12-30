use std::collections::{HashMap, HashSet, VecDeque};
use std::mem::size_of;
use std::net::UdpSocket;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};
use sysinfo::{Disks, ProcessRefreshKind, ProcessesToUpdate, System};
use windows::core::{w, Interface};
use windows::Media::Control::{
    GlobalSystemMediaTransportControlsSessionManager,
    GlobalSystemMediaTransportControlsSessionPlaybackStatus,
};
use windows::Win32::Foundation::{BOOL, HWND, LPARAM};
use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};
use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED};
use windows::Win32::Graphics::Dxgi::{
    CreateDXGIFactory1, IDXGIAdapter3, IDXGIFactory4, DXGI_ADAPTER_FLAG_SOFTWARE,
    DXGI_MEMORY_SEGMENT_GROUP_LOCAL, DXGI_QUERY_VIDEO_MEMORY_INFO,
};
use windows::Win32::NetworkManagement::IpHelper::{FreeMibTable, GetIfTable2, MIB_IF_TABLE2};
use windows::Win32::NetworkManagement::Ndis::IfOperStatusUp;
use windows::Win32::System::Performance::{
    PdhAddEnglishCounterW, PdhCloseQuery, PdhCollectQueryData, PdhGetFormattedCounterArrayW,
    PdhOpenQueryW, PDH_FMT_COUNTERVALUE_ITEM_W, PDH_FMT_DOUBLE,
};
use windows::Win32::System::ProcessStatus::{GetPerformanceInfo, PERFORMANCE_INFORMATION};
use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetWindowTextLengthW, GetWindowThreadProcessId, IsWindowVisible,
};

#[derive(Debug, Clone)]
pub struct AppEntry {
    pub name: String,
    pub proc_count: usize,
    pub mem_bytes: u64,
    pub cpu_pct: f32,
}

#[derive(Debug, Clone, Default)]
pub struct TelemetrySnapshot {
    pub username: String,
    pub hostname: String,
    pub local_ip: String,
    pub uptime_secs: u64,

    pub os_name: String,
    pub kernel_ver: String,
    pub cpu_brand: String,
    pub cpu_ghz: f32,
    pub cpu_total: f32,
    pub cpu_cores: Vec<f32>,
    pub cpu_history: Vec<f32>,

    pub gpu_name: String,
    pub gpu_usage_pct: f32,
    pub gpu_vram_used_gib: f32,
    pub gpu_vram_total_gib: f32,

    pub mem_total_gib: f32,
    pub mem_used_gib: f32,
    pub mem_avail_gib: f32,
    pub mem_cached_gib: f32,
    pub mem_commit_gib: f32,
    pub mem_commit_total_gib: f32,

    pub disk_label: String,
    pub disk_used_gib: f32,
    pub disk_total_gib: f32,

    pub net_iface: String,
    pub net_down_bps: f64,
    pub net_up_bps: f64,
    pub net_down_total_bytes: u64,
    pub net_up_total_bytes: u64,
    pub net_down_history: Vec<f32>,
    pub net_up_history: Vec<f32>,

    pub running_apps: Vec<AppEntry>,
    pub total_running_apps: usize,

    pub media_title: String,
    pub media_artist: String,
    pub media_playing: bool,
}

#[derive(Clone)]
pub struct TelemetryParams {
    pub iface_filter: String,
    pub disk_letter: String,
}

pub struct TelemetryEngine {
    shared: Arc<Mutex<TelemetrySnapshot>>,
    generation: Arc<AtomicU64>,
    params: Arc<Mutex<TelemetryParams>>,
    refresh_ms: Arc<AtomicU64>,
    max_apps: Arc<AtomicUsize>,
    paused: Arc<AtomicBool>,
    stop: Arc<AtomicBool>,
}

impl TelemetryEngine {
    pub fn start(
        refresh_ms: u64,
        max_apps: usize,
        iface_filter: String,
        disk_letter: String,
    ) -> Self {
        let shared = Arc::new(Mutex::new(TelemetrySnapshot::default()));
        let generation = Arc::new(AtomicU64::new(0));
        let params = Arc::new(Mutex::new(TelemetryParams {
            iface_filter,
            disk_letter,
        }));
        let refresh_atom = Arc::new(AtomicU64::new(refresh_ms.clamp(300, 10_000)));
        let max_apps_atom = Arc::new(AtomicUsize::new(max_apps.clamp(1, 12)));
        let paused = Arc::new(AtomicBool::new(false));
        let stop = Arc::new(AtomicBool::new(false));

        let s_bg = Arc::clone(&shared);
        let g_bg = Arc::clone(&generation);
        let p_bg = Arc::clone(&params);
        let r_bg = Arc::clone(&refresh_atom);
        let m_bg = Arc::clone(&max_apps_atom);
        let pause_bg = Arc::clone(&paused);
        let stop_bg = Arc::clone(&stop);

        thread::spawn(move || {
            unsafe {
                let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            }
            let mut collector = TelemetryCollector::new();
            loop {
                if stop_bg.load(Ordering::Relaxed) {
                    break;
                }
                if !pause_bg.load(Ordering::Relaxed) {
                    let (iface, disk) = p_bg
                        .lock()
                        .map(|g| (g.iface_filter.clone(), g.disk_letter.clone()))
                        .unwrap_or_default();
                    let max_a = m_bg.load(Ordering::Relaxed);
                    let snap = collector.sample(&iface, &disk, max_a);
                    if let Ok(mut g) = s_bg.lock() {
                        *g = snap;
                    }
                    g_bg.fetch_add(1, Ordering::Release);
                }
                let sleep_ms = r_bg.load(Ordering::Relaxed).clamp(300, 10_000);
                let mut waited = 0u64;
                while waited < sleep_ms && !stop_bg.load(Ordering::Relaxed) {
                    let step = (sleep_ms - waited).min(150);
                    thread::sleep(Duration::from_millis(step));
                    waited += step;
                }
            }
        });

        Self {
            shared,
            generation,
            params,
            refresh_ms: refresh_atom,
            max_apps: max_apps_atom,
            paused,
            stop,
        }
    }

    pub fn update_settings(&self, refresh_ms: u64, max_apps: usize, iface_filter: &str, disk_letter: &str) {
        self.refresh_ms
            .store(refresh_ms.clamp(300, 10_000), Ordering::Relaxed);
        self.max_apps
            .store(max_apps.clamp(1, 12), Ordering::Relaxed);
        if let Ok(mut g) = self.params.lock() {
            if g.iface_filter != iface_filter {
                g.iface_filter = iface_filter.to_string();
            }
            if g.disk_letter != disk_letter {
                g.disk_letter = disk_letter.to_string();
            }
        }
    }

    pub fn set_paused(&self, paused: bool) {
        self.paused.store(paused, Ordering::Relaxed);
    }

    pub fn snapshot_if_changed(&self, last_gen: &mut u64) -> Option<TelemetrySnapshot> {
        let cur = self.generation.load(Ordering::Acquire);
        if cur != *last_gen {
            *last_gen = cur;
            return self.shared.lock().ok().map(|g| g.clone());
        }
        None
    }

    pub fn snapshot(&self) -> TelemetrySnapshot {
        self.shared
            .lock()
            .map(|g| g.clone())
            .unwrap_or_default()
    }
}

impl Drop for TelemetryEngine {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

struct GpuPdhSampler {
    query: isize,
    counter: isize,
    ready: bool,
}

impl GpuPdhSampler {
    fn new() -> Self {
        unsafe {
            let mut query: isize = 0;
            let mut counter: isize = 0;
            if PdhOpenQueryW(None, 0, &mut query) == 0 {
                if PdhAddEnglishCounterW(
                    query,
                    w!("\\GPU Engine(*)\\Utilization Percentage"),
                    0,
                    &mut counter,
                ) == 0
                {
                    let _ = PdhCollectQueryData(query);
                    return Self {
                        query,
                        counter,
                        ready: true,
                    };
                }
                let _ = PdhCloseQuery(query);
            }
        }
        Self {
            query: 0,
            counter: 0,
            ready: false,
        }
    }

    fn sample_pct(&self) -> f32 {
        if !self.ready {
            return 0.0;
        }
        unsafe {
            if PdhCollectQueryData(self.query) != 0 {
                return 0.0;
            }
            let mut buf_size = 0u32;
            let mut item_count = 0u32;
            let _ = PdhGetFormattedCounterArrayW(
                self.counter,
                PDH_FMT_DOUBLE,
                &mut buf_size,
                &mut item_count,
                None,
            );
            if buf_size == 0 || item_count == 0 {
                return 0.0;
            }
            let mut buffer = vec![0u8; buf_size as usize];
            let items_ptr = buffer.as_mut_ptr() as *mut PDH_FMT_COUNTERVALUE_ITEM_W;
            if PdhGetFormattedCounterArrayW(
                self.counter,
                PDH_FMT_DOUBLE,
                &mut buf_size,
                &mut item_count,
                Some(items_ptr),
            ) != 0
            {
                return 0.0;
            }

            let items = std::slice::from_raw_parts(items_ptr, item_count as usize);
            let mut eng_3d = 0.0f64;
            let mut eng_max = 0.0f64;
            for item in items {
                if item.FmtValue.CStatus == 0 {
                    let val = item.FmtValue.Anonymous.doubleValue;
                    if val > 0.0 && val <= 100.0 {
                        let name = item.szName.to_string().unwrap_or_default();
                        if name.contains("engtype_3D") {
                            eng_3d += val;
                        } else if val > eng_max {
                            eng_max = val;
                        }
                    }
                }
            }
            eng_3d.max(eng_max).clamp(0.0, 100.0) as f32
        }
    }
}

impl Drop for GpuPdhSampler {
    fn drop(&mut self) {
        if self.ready {
            unsafe {
                let _ = PdhCloseQuery(self.query);
            }
        }
    }
}

struct PersistentDxgi {
    adapter: Option<IDXGIAdapter3>,
    name: String,
    vram_total_gib: f32,
}

impl PersistentDxgi {
    fn new() -> Self {
        unsafe {
            if let Ok(factory) = CreateDXGIFactory1::<IDXGIFactory4>() {
                let mut best: Option<(u64, IDXGIAdapter3, String)> = None;
                let mut idx = 0u32;
                while let Ok(adapter) = factory.EnumAdapters1(idx) {
                    idx += 1;
                    if let Ok(desc) = adapter.GetDesc1() {
                        if (desc.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32) != 0 {
                            continue;
                        }
                        let name_len = desc
                            .Description
                            .iter()
                            .position(|&c| c == 0)
                            .unwrap_or(desc.Description.len());
                        let name = String::from_utf16_lossy(&desc.Description[..name_len])
                            .trim()
                            .to_string();
                        let total_bytes = desc.DedicatedVideoMemory as u64;
                        if let Ok(adapter3) = adapter.cast::<IDXGIAdapter3>() {
                            if best.as_ref().is_none_or(|(b, _, _)| total_bytes > *b) {
                                best = Some((total_bytes, adapter3, name));
                            }
                        }
                    }
                }
                if let Some((total_bytes, adapter, name)) = best {
                    return Self {
                        adapter: Some(adapter),
                        name,
                        vram_total_gib: total_bytes as f32 / (1024.0 * 1024.0 * 1024.0),
                    };
                }
            }
        }
        Self {
            adapter: None,
            name: "Unknown GPU".into(),
            vram_total_gib: 0.0,
        }
    }

    fn query_vram_used_gib(&self) -> f32 {
        if let Some(adapter3) = &self.adapter {
            unsafe {
                let mut mem_info = DXGI_QUERY_VIDEO_MEMORY_INFO::default();
                if adapter3
                    .QueryVideoMemoryInfo(0, DXGI_MEMORY_SEGMENT_GROUP_LOCAL, &mut mem_info)
                    .is_ok()
                {
                    return mem_info.CurrentUsage as f32 / (1024.0 * 1024.0 * 1024.0);
                }
            }
        }
        0.0
    }
}

/// Real Windows System Cache from GetPerformanceInfo (zero fake estimation!)
fn query_real_system_cache_gib() -> f32 {
    unsafe {
        let mut pi = PERFORMANCE_INFORMATION {
            cb: size_of::<PERFORMANCE_INFORMATION>() as u32,
            ..Default::default()
        };
        if GetPerformanceInfo(&mut pi, size_of::<PERFORMANCE_INFORMATION>() as u32).is_ok() {
            let bytes = (pi.SystemCache as u64).saturating_mul(pi.PageSize as u64);
            return bytes as f32 / (1024.0 * 1024.0 * 1024.0);
        }
    }
    0.0
}

fn detect_local_ip() -> String {
    if let Ok(sock) = UdpSocket::bind("0.0.0.0:0") {
        if sock.connect("8.8.8.8:80").is_ok() {
            if let Ok(addr) = sock.local_addr() {
                return addr.ip().to_string();
            }
        }
    }
    "127.0.0.1".into()
}

unsafe extern "system" fn enum_windows_cb(hwnd: HWND, lparam: LPARAM) -> BOOL {
    if IsWindowVisible(hwnd).as_bool() && GetWindowTextLengthW(hwnd) > 0 {
        let mut cloaked: u32 = 0;
        let _ = DwmGetWindowAttribute(
            hwnd,
            DWMWA_CLOAKED,
            &mut cloaked as *mut u32 as *mut _,
            size_of::<u32>() as u32,
        );
        if cloaked == 0 {
            let mut pid: u32 = 0;
            GetWindowThreadProcessId(hwnd, Some(&mut pid));
            if pid != 0 {
                let set = &mut *(lparam.0 as *mut HashSet<u32>);
                set.insert(pid);
            }
        }
    }
    BOOL(1)
}

fn visible_window_pids() -> HashSet<u32> {
    let mut pids = HashSet::new();
    unsafe {
        let _ = EnumWindows(
            Some(enum_windows_cb),
            LPARAM(&mut pids as *mut HashSet<u32> as isize),
        );
    }
    pids
}

fn friendly_app_name(exe_name: &str) -> String {
    let lower = exe_name.to_ascii_lowercase();
    let trimmed = exe_name
        .strip_suffix(".exe")
        .or_else(|| exe_name.strip_suffix(".EXE"))
        .unwrap_or(exe_name);
    match lower.as_str() {
        "chrome.exe" => "Google Chrome".into(),
        "msedge.exe" => "Microsoft Edge".into(),
        "firefox.exe" => "Firefox".into(),
        "code.exe" => "VS Code".into(),
        "windowsterminal.exe" => "Windows Terminal".into(),
        "explorer.exe" => "File Explorer".into(),
        "wallpaper32.exe" | "wallpaper64.exe" => "Wallpaper Engine".into(),
        "steam.exe" | "steamwebhelper.exe" => "Steam".into(),
        "discord.exe" => "Discord".into(),
        "spotify.exe" => "Spotify".into(),
        "wechat.exe" | "weixin.exe" => "WeChat".into(),
        "qq.exe" => "QQ".into(),
        "cloudmusic.exe" => "NetEase Music".into(),
        _ => trimmed.to_string(),
    }
}

/// Native Windows GetIfTable2 network traffic sampler.
/// Avoids sysinfo 0.33's broken GUID-group filter that silently drops real hardware NICs
/// (e.g. Realtek PCIe Ethernet) when WFP/QoS filter drivers share the same GUID tail.
struct NativeNetSampler {
    prev_octets: HashMap<u64, (u64, u64)>,
    last_time: Instant,
    last_active_luid: Option<u64>,
    last_active_name: String,
}

impl NativeNetSampler {
    fn new() -> Self {
        let mut s = Self {
            prev_octets: HashMap::new(),
            last_time: Instant::now(),
            last_active_luid: None,
            last_active_name: "Ethernet".into(),
        };
        // Seed initial baseline counters
        let _ = s.sample("");
        s
    }

    /// Returns (interface_name, rx_bytes_delta, tx_bytes_delta, down_bps, up_bps)
    fn sample(&mut self, iface_filter: &str) -> (String, u64, u64, f64, f64) {
        let mut table: *mut MIB_IF_TABLE2 = std::ptr::null_mut();
        let ok = unsafe { GetIfTable2(&mut table).is_ok() && !table.is_null() };
        let now = Instant::now();
        let dt = now.duration_since(self.last_time).as_secs_f64();
        self.last_time = now;

        if !ok {
            return (self.last_active_name.clone(), 0, 0, 0.0, 0.0);
        }

        let filter_lower = iface_filter.trim().to_ascii_lowercase();
        let reset_baseline = dt > 5.0 || dt < 0.05;

        // Collect all valid non-filter, non-loopback UP interfaces
        // Prefer hardware NICs in auto mode (prevents VPN/TUN double-counting),
        // with automatic fallback to virtual NICs if running in a VM with zero hardware NICs.
        let mut hw_candidates: Vec<(u64, String, bool, u64, u64)> = Vec::new();
        let mut virt_candidates: Vec<(u64, String, bool, u64, u64)> = Vec::new();
        let mut seen_luids: HashSet<u64> = HashSet::new();

        unsafe {
            let count = (*table).NumEntries as usize;
            let base = (*table).Table.as_ptr();
            for i in 0..count {
                let row = &*base.add(i);
                if row.OperStatus != IfOperStatusUp {
                    continue;
                }
                // Exclude Software Loopback (24) and FilterInterface (bit 1)
                if row.Type == 24 || (row.InterfaceAndOperStatusFlags._bitfield & 0x02) != 0 {
                    continue;
                }
                let is_hw = (row.InterfaceAndOperStatusFlags._bitfield & 0x01) != 0;
                let luid = row.InterfaceLuid.Value;
                seen_luids.insert(luid);

                let alias_len = row
                    .Alias
                    .iter()
                    .position(|&c| c == 0)
                    .unwrap_or(row.Alias.len());
                let alias = String::from_utf16_lossy(&row.Alias[..alias_len])
                    .trim()
                    .to_string();
                if alias.is_empty() {
                    continue;
                }

                let cur_in = row.InOctets;
                let cur_out = row.OutOctets;
                let (rx_delta, tx_delta) = if let Some(&(prev_in, prev_out)) =
                    self.prev_octets.get(&luid)
                {
                    if reset_baseline {
                        (0, 0)
                    } else {
                        (
                            cur_in.saturating_sub(prev_in),
                            cur_out.saturating_sub(prev_out),
                        )
                    }
                } else {
                    (0, 0)
                };
                self.prev_octets.insert(luid, (cur_in, cur_out));

                let al_lower = alias.to_ascii_lowercase();
                if !filter_lower.is_empty() {
                    let desc_len = row
                        .Description
                        .iter()
                        .position(|&c| c == 0)
                        .unwrap_or(row.Description.len());
                    let desc_lower = String::from_utf16_lossy(&row.Description[..desc_len])
                        .to_ascii_lowercase();
                    if !al_lower.contains(&filter_lower) && !desc_lower.contains(&filter_lower) {
                        continue;
                    }
                    hw_candidates.push((luid, alias, is_hw, rx_delta, tx_delta));
                } else if is_hw {
                    hw_candidates.push((luid, alias, is_hw, rx_delta, tx_delta));
                } else {
                    virt_candidates.push((luid, alias, is_hw, rx_delta, tx_delta));
                }
            }
            FreeMibTable(table as *const std::ffi::c_void);
        }

        self.prev_octets.retain(|k, _| seen_luids.contains(k));

        let pool = if !hw_candidates.is_empty() {
            &hw_candidates
        } else {
            &virt_candidates
        };

        // Pick single active primary adapter: highest traffic this tick, else sticky last active, else first HW
        let chosen = pool
            .iter()
            .max_by_key(|(luid, _, is_hw, rx, tx)| {
                let traffic = rx.saturating_add(*tx);
                let sticky = if Some(*luid) == self.last_active_luid {
                    1u8
                } else {
                    0u8
                };
                (traffic > 0, traffic, *is_hw, sticky)
            });

        if let Some(&(luid, ref name, _, rx, tx)) = chosen {
            self.last_active_luid = Some(luid);
            self.last_active_name = name.clone();
            let safe_dt = dt.max(0.1);
            (
                name.clone(),
                rx,
                tx,
                rx as f64 / safe_dt,
                tx as f64 / safe_dt,
            )
        } else {
            (self.last_active_name.clone(), 0, 0, 0.0, 0.0)
        }
    }
}

struct TelemetryCollector {
    sys: System,
    disks: Disks,
    net_sampler: NativeNetSampler,
    gpu_pdh: GpuPdhSampler,
    dxgi: PersistentDxgi,

    // Cached static metadata (queried once!)
    username: String,
    hostname: String,
    os_name: String,
    kernel_ver: String,
    cpu_brand: String,

    cached_ip: String,
    last_ip_check: Instant,

    cpu_history: VecDeque<f32>,
    net_down_history: VecDeque<f32>,
    net_up_history: VecDeque<f32>,

    net_down_total: u64,
    net_up_total: u64,
    last_sample_time: Instant,
    smtc_mgr: Option<GlobalSystemMediaTransportControlsSessionManager>,
    last_media_check: Instant,
    cached_media_title: String,
    cached_media_artist: String,
    cached_media_playing: bool,
}

impl TelemetryCollector {
    fn new() -> Self {
        let mut sys = System::new_all();
        sys.refresh_all();
        let disks = Disks::new_with_refreshed_list();
        let net_sampler = NativeNetSampler::new();
        let gpu_pdh = GpuPdhSampler::new();
        let dxgi = PersistentDxgi::new();

        let username = std::env::var("USERNAME").unwrap_or_else(|_| "User".into());
        let hostname = System::host_name().unwrap_or_else(|| "DESKTOP".into());
        let os_name = System::long_os_version()
            .or_else(System::name)
            .unwrap_or_else(|| "Windows 11".into());
        let kernel_ver = System::kernel_version().unwrap_or_else(|| "10.0".into());
        let cpu_brand = sys
            .cpus()
            .first()
            .map(|c| c.brand().trim().to_string())
            .unwrap_or_else(|| "Unknown CPU".into());

        Self {
            sys,
            disks,
            net_sampler,
            gpu_pdh,
            dxgi,
            username,
            hostname,
            os_name,
            kernel_ver,
            cpu_brand,
            cached_ip: detect_local_ip(),
            last_ip_check: Instant::now(),
            cpu_history: VecDeque::from(vec![0.0; 72]),
            net_down_history: VecDeque::from(vec![0.0; 80]),
            net_up_history: VecDeque::from(vec![0.0; 80]),
            net_down_total: 0,
            net_up_total: 0,
            last_sample_time: Instant::now(),
            smtc_mgr: GlobalSystemMediaTransportControlsSessionManager::RequestAsync()
                .ok()
                .and_then(|op| op.get().ok()),
            last_media_check: Instant::now() - Duration::from_secs(10),
            cached_media_title: String::new(),
            cached_media_artist: String::new(),
            cached_media_playing: false,
        }
    }

    fn sample(&mut self, iface_filter: &str, disk_letter: &str, max_apps: usize) -> TelemetrySnapshot {
        let now = Instant::now();
        self.last_sample_time = now;

        // Refresh LAN IP at most once every 30s
        if self.last_ip_check.elapsed() >= Duration::from_secs(30) {
            self.last_ip_check = now;
            self.cached_ip = detect_local_ip();
        }

        // Refresh Windows SMTC Now-Playing media info at most once every 2s
        if self.last_media_check.elapsed() >= Duration::from_secs(2) {
            self.last_media_check = now;
            if self.smtc_mgr.is_none() {
                self.smtc_mgr = GlobalSystemMediaTransportControlsSessionManager::RequestAsync()
                    .ok()
                    .and_then(|op| op.get().ok());
            }
            if let Some(mgr) = &self.smtc_mgr {
                if let Ok(session) = mgr.GetCurrentSession() {
                    let playing = session
                        .GetPlaybackInfo()
                        .ok()
                        .and_then(|pi| pi.PlaybackStatus().ok())
                        .map(|st| st == GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing)
                        .unwrap_or(false);
                    if let Ok(op) = session.TryGetMediaPropertiesAsync() {
                        if let Ok(props) = op.get() {
                            self.cached_media_title =
                                props.Title().map(|s| s.to_string()).unwrap_or_default();
                            self.cached_media_artist =
                                props.Artist().map(|s| s.to_string()).unwrap_or_default();
                            self.cached_media_playing = playing;
                        }
                    }
                } else {
                    self.cached_media_title.clear();
                    self.cached_media_artist.clear();
                    self.cached_media_playing = false;
                }
            }
        }

        self.sys.refresh_cpu_all();
        self.sys.refresh_memory();
        // Minimal process refresh (CPU + memory only; skips expensive cmdline/env/user lookups!)
        self.sys.refresh_processes_specifics(
            ProcessesToUpdate::All,
            true,
            ProcessRefreshKind::nothing().with_cpu().with_memory(),
        );
        self.disks.refresh(true);

        // CPU
        let cpu_total = self.sys.global_cpu_usage();
        let cpus = self.sys.cpus();
        let cpu_ghz = cpus
            .first()
            .map(|c| c.frequency() as f32 / 1000.0)
            .unwrap_or(0.0);
        let cpu_cores: Vec<f32> = cpus.iter().map(|c| c.cpu_usage()).collect();

        if self.cpu_history.len() >= 72 {
            self.cpu_history.pop_front();
        }
        self.cpu_history.push_back(cpu_total);

        // GPU (reuses persistent DXGI adapter!)
        let gpu_vram_used_gib = self.dxgi.query_vram_used_gib();
        let gpu_usage_pct = self.gpu_pdh.sample_pct();

        // Memory + REAL Windows SystemCache
        let mem_total_gib = self.sys.total_memory() as f32 / (1024.0 * 1024.0 * 1024.0);
        let mem_used_gib = self.sys.used_memory() as f32 / (1024.0 * 1024.0 * 1024.0);
        let mem_avail_gib = self.sys.available_memory() as f32 / (1024.0 * 1024.0 * 1024.0);
        let mem_cached_gib = query_real_system_cache_gib();

        let mut mem_commit_gib = mem_used_gib;
        let mut mem_commit_total_gib = mem_total_gib;
        unsafe {
            let mut ms = MEMORYSTATUSEX {
                dwLength: size_of::<MEMORYSTATUSEX>() as u32,
                ..Default::default()
            };
            if GlobalMemoryStatusEx(&mut ms).is_ok() {
                let total_pf = ms.ullTotalPageFile as f32 / (1024.0 * 1024.0 * 1024.0);
                let avail_pf = ms.ullAvailPageFile as f32 / (1024.0 * 1024.0 * 1024.0);
                mem_commit_total_gib = total_pf;
                mem_commit_gib = (total_pf - avail_pf).max(0.0);
            }
        }

        // Configurable Disk Drive (defaults to C:)
        let target_drive = disk_letter
            .trim()
            .trim_end_matches([':', '\\', '/'])
            .to_ascii_uppercase();
        let target_drive = if target_drive.is_empty() {
            "C".to_string()
        } else {
            target_drive
        };
        let want_mp = format!("{}:\\", target_drive);

        let mut disk_used_gib = 0.0f32;
        let mut disk_total_gib = 0.0f32;
        let mut disk_label = format!("Disk {}:", target_drive);
        for d in self.disks.list() {
            let mp = d.mount_point().to_string_lossy();
            if mp.eq_ignore_ascii_case(&want_mp)
                || mp.eq_ignore_ascii_case(&format!("{}:", target_drive))
            {
                let total = d.total_space() as f32 / (1024.0 * 1024.0 * 1024.0);
                let avail = d.available_space() as f32 / (1024.0 * 1024.0 * 1024.0);
                disk_total_gib = total;
                disk_used_gib = (total - avail).max(0.0);
                break;
            }
        }
        // Fallback to first disk if requested drive doesn't exist
        if disk_total_gib == 0.0 {
            if let Some(d) = self.disks.list().first() {
                let total = d.total_space() as f32 / (1024.0 * 1024.0 * 1024.0);
                let avail = d.available_space() as f32 / (1024.0 * 1024.0 * 1024.0);
                disk_total_gib = total;
                disk_used_gib = (total - avail).max(0.0);
                disk_label = format!("Disk {}", d.mount_point().to_string_lossy().trim_end_matches('\\'));
            }
        }

        // Network (native Windows GetIfTable2 — exact hardware NIC counters, zero double-counting)
        let (best_iface, rx_bytes, tx_bytes, down_bps, up_bps) =
            self.net_sampler.sample(iface_filter);
        self.net_down_total += rx_bytes;
        self.net_up_total += tx_bytes;

        if self.net_down_history.len() >= 80 {
            self.net_down_history.pop_front();
        }
        self.net_down_history.push_back(down_bps as f32);

        if self.net_up_history.len() >= 80 {
            self.net_up_history.pop_front();
        }
        self.net_up_history.push_back(up_bps as f32);

        // Running Desktop Apps ONLY (visible user windows, aggregated by app name)
        let visible_pids = visible_window_pids();
        let mut visible_exe_names: HashSet<String> = HashSet::new();
        for (pid, proc_) in self.sys.processes() {
            if visible_pids.contains(&pid.as_u32()) {
                let exe = proc_.name().to_string_lossy().to_string();
                let lower = exe.to_ascii_lowercase();
                if lower != "sf-btop.exe"
                    && lower != "textinputhost.exe"
                    && lower != "applicationframehost.exe"
                {
                    visible_exe_names.insert(lower);
                }
            }
        }

        let core_count = cpus.len().max(1) as f32;
        let mut grouped: HashMap<String, AppEntry> = HashMap::new();
        for proc_ in self.sys.processes().values() {
            let exe = proc_.name().to_string_lossy().to_string();
            let lower = exe.to_ascii_lowercase();
            if !visible_exe_names.contains(&lower) {
                continue;
            }
            let display = friendly_app_name(&exe);
            let entry = grouped.entry(display.clone()).or_insert(AppEntry {
                name: display,
                proc_count: 0,
                mem_bytes: 0,
                cpu_pct: 0.0,
            });
            entry.proc_count += 1;
            entry.mem_bytes += proc_.memory();
            entry.cpu_pct += proc_.cpu_usage() / core_count;
        }

        let mut running_apps: Vec<AppEntry> = grouped.into_values().collect();
        let total_running_apps = running_apps.len();
        running_apps.sort_by(|a, b| {
            b.cpu_pct
                .partial_cmp(&a.cpu_pct)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then_with(|| b.mem_bytes.cmp(&a.mem_bytes))
        });
        running_apps.truncate(max_apps.max(1));

        TelemetrySnapshot {
            username: self.username.clone(),
            hostname: self.hostname.clone(),
            local_ip: self.cached_ip.clone(),
            uptime_secs: System::uptime(),
            os_name: self.os_name.clone(),
            kernel_ver: self.kernel_ver.clone(),
            cpu_brand: self.cpu_brand.clone(),
            cpu_ghz,
            cpu_total,
            cpu_cores,
            cpu_history: self.cpu_history.iter().copied().collect(),
            gpu_name: self.dxgi.name.clone(),
            gpu_usage_pct,
            gpu_vram_used_gib,
            gpu_vram_total_gib: self.dxgi.vram_total_gib,
            mem_total_gib,
            mem_used_gib,
            mem_avail_gib,
            mem_cached_gib,
            mem_commit_gib,
            mem_commit_total_gib,
            disk_label,
            disk_used_gib,
            disk_total_gib,
            net_iface: best_iface,
            net_down_bps: down_bps,
            net_up_bps: up_bps,
            net_down_total_bytes: self.net_down_total,
            net_up_total_bytes: self.net_up_total,
            net_down_history: self.net_down_history.iter().copied().collect(),
            net_up_history: self.net_up_history.iter().copied().collect(),
            running_apps,
            total_running_apps,
            media_title: self.cached_media_title.clone(),
            media_artist: self.cached_media_artist.clone(),
            media_playing: self.cached_media_playing,
        }
    }
}

pub fn format_bytes_short(bytes: u64) -> String {
    const KIB: f64 = 1024.0;
    const MIB: f64 = KIB * 1024.0;
    const GIB: f64 = MIB * 1024.0;
    let b = bytes as f64;
    if b >= GIB {
        format!("{:.1}G", b / GIB)
    } else if b >= MIB {
        format!("{:.0}M", b / MIB)
    } else {
        format!("{:.0}K", b / KIB)
    }
}

pub fn format_speed(bps: f64) -> String {
    const KIB: f64 = 1024.0;
    const MIB: f64 = KIB * 1024.0;
    if bps >= MIB {
        format!("{:.2} MiB/s", bps / MIB)
    } else if bps >= KIB {
        format!("{:.0} KiB/s", bps / KIB)
    } else {
        format!("{:.0} B/s", bps)
    }
}

pub fn format_uptime(secs: u64) -> String {
    let days = secs / 86400;
    let hrs = (secs % 86400) / 3600;
    let mins = (secs % 3600) / 60;
    if days > 0 {
        format!("{}d {:02}:{:02}", days, hrs, mins)
    } else {
        format!("{:02}:{:02}", hrs, mins)
    }
}
