using Microsoft.Win32;
using System;
using System.Collections.Generic;
using System.IO;
using System.Text.Json;
using System.Text.Json.Serialization;

namespace SfBtopSettings;

public sealed class AppConfig
{
    [JsonPropertyName("user_host_override")] public string UserHostOverride { get; set; } = "";
    [JsonPropertyName("refresh_ms")] public ulong RefreshMs { get; set; } = 1200;
    [JsonPropertyName("vhs_scanlines")] public bool VhsScanlines { get; set; } = false;
    [JsonPropertyName("show_guide_borders")] public bool ShowGuideBorders { get; set; } = false;
    [JsonPropertyName("screenfetch")] public ScreenFetchConfig Screenfetch { get; set; } = new();
    [JsonPropertyName("clocks")] public ClocksConfig Clocks { get; set; } = new();
    [JsonPropertyName("timers")] public List<TimerItem> Timers { get; set; } = new()
    {
        new() { Label = "NEW YEAR", Date = "01-01", Enabled = true },
        new() { Label = "BIRTHDAY", Date = "04-05", Enabled = true },
    };
    [JsonPropertyName("note_left")] public NoteConfig NoteLeft { get; set; } = new()
    {
        Show = true,
        Title = "note",
        Content = "Focus · Deep Work\n- Custom desktop wallpaper"
    };
    [JsonPropertyName("note_right")] public NoteConfig NoteRight { get; set; } = new()
    {
        Show = true,
        Title = "todo",
        Content = "- Check system stats\n- Stay hydrated\n- Ship project"
    };
    [JsonPropertyName("audio")] public AudioConfig Audio { get; set; } = new();
    [JsonPropertyName("appearance")] public AppearanceConfig Appearance { get; set; } = new();
    [JsonPropertyName("theme")] public ThemeConfig Theme { get; set; } = ThemeConfig.FromPreset("btop");
    [JsonPropertyName("modules")] public ModulesConfig Modules { get; set; } = new();
}

public sealed class ThemeConfig
{
    [JsonPropertyName("preset")] public string Preset { get; set; } = "btop";
    [JsonPropertyName("text")] public byte[] Text { get; set; } = [212, 212, 212];
    [JsonPropertyName("highlight")] public byte[] Highlight { get; set; } = [236, 239, 244];
    [JsonPropertyName("dim")] public byte[] Dim { get; set; } = [90, 98, 110];
    [JsonPropertyName("accent")] public byte[] Accent { get; set; } = [216, 166, 87];
    [JsonPropertyName("cyan")] public byte[] Cyan { get; set; } = [103, 176, 232];
    [JsonPropertyName("primary")] public byte[] Primary { get; set; } = [126, 214, 138];
    [JsonPropertyName("warn")] public byte[] Warn { get; set; } = [184, 233, 134];
    [JsonPropertyName("hot")] public byte[] Hot { get; set; } = [224, 82, 82];
    [JsonPropertyName("net")] public byte[] Net { get; set; } = [156, 122, 224];
    [JsonPropertyName("audio")] public byte[] Audio { get; set; } = [216, 108, 163];

    public static ThemeConfig FromPreset(string preset) => preset switch
    {
        "tokyo" => new()
        {
            Preset = "tokyo",
            Text = [192, 202, 245], Highlight = [235, 240, 255], Dim = [96, 108, 150],
            Accent = [224, 175, 104], Cyan = [125, 207, 255], Primary = [158, 206, 106],
            Warn = [224, 175, 104], Hot = [247, 118, 142], Net = [187, 154, 247], Audio = [247, 118, 142]
        },
        "cyberpunk" => new()
        {
            Preset = "cyberpunk",
            Text = [226, 236, 250], Highlight = [255, 255, 255], Dim = [108, 118, 148],
            Accent = [252, 238, 10], Cyan = [0, 240, 255], Primary = [0, 255, 159],
            Warn = [252, 238, 10], Hot = [255, 42, 109], Net = [179, 98, 255], Audio = [255, 42, 109]
        },
        "gruvbox" => new()
        {
            Preset = "gruvbox",
            Text = [235, 219, 178], Highlight = [251, 241, 199], Dim = [146, 131, 116],
            Accent = [250, 189, 47], Cyan = [131, 165, 152], Primary = [184, 187, 38],
            Warn = [254, 128, 25], Hot = [251, 73, 52], Net = [211, 134, 155], Audio = [254, 128, 25]
        },
        "aperture" => new()
        {
            Preset = "aperture",
            Text = [255, 186, 92], Highlight = [255, 224, 168], Dim = [154, 101, 40],
            Accent = [255, 140, 0], Cyan = [255, 210, 125], Primary = [255, 176, 66],
            Warn = [255, 122, 0], Hot = [255, 59, 31], Net = [255, 160, 51], Audio = [255, 94, 0]
        },
        _ => new()
    };

    public byte[] GetColor(int idx) => idx switch
    {
        0 => Text, 1 => Highlight, 2 => Dim, 3 => Accent, 4 => Cyan,
        5 => Primary, 6 => Warn, 7 => Hot, 8 => Net, _ => Audio
    };

    public void SetColor(int idx, byte[] rgb)
    {
        Preset = "custom";
        switch (idx)
        {
            case 0: Text = rgb; break;
            case 1: Highlight = rgb; break;
            case 2: Dim = rgb; break;
            case 3: Accent = rgb; break;
            case 4: Cyan = rgb; break;
            case 5: Primary = rgb; break;
            case 6: Warn = rgb; break;
            case 7: Hot = rgb; break;
            case 8: Net = rgb; break;
            default: Audio = rgb; break;
        }
    }
}

public sealed class AppearanceConfig
{
    [JsonPropertyName("bg_source")] public string BgSource { get; set; } = "wallpaper_engine";
    [JsonPropertyName("renderer_backend")] public string RendererBackend { get; set; } = "auto";
    [JsonPropertyName("wallpaper_path")] public string WallpaperPath { get; set; } = "";
    [JsonPropertyName("acrylic_enabled")] public bool AcrylicEnabled { get; set; } = true;
    [JsonPropertyName("acrylic_scope")] public string AcrylicScope { get; set; } = "fullscreen";
    [JsonPropertyName("acrylic_blur")] public float AcrylicBlur { get; set; } = 10f;
    [JsonPropertyName("acrylic_tint_alpha")] public float AcrylicTintAlpha { get; set; } = 0.45f;
    [JsonPropertyName("acrylic_noise")] public float AcrylicNoise { get; set; } = 0.04f;
    [JsonPropertyName("fg_opacity")] public float FgOpacity { get; set; } = 0.95f;
    [JsonPropertyName("font_preset")] public string FontPreset { get; set; } = "CascadiaMono";
    [JsonPropertyName("custom_font_path")] public string CustomFontPath { get; set; } = "";
    [JsonPropertyName("console_theme")] public string ConsoleTheme { get; set; } = "system";
}

public sealed class AudioConfig
{
    [JsonPropertyName("show")] public bool Show { get; set; } = true;
    [JsonPropertyName("sensitivity")] public float Sensitivity { get; set; } = 1.0f;
}

public sealed class ScreenFetchConfig
{
    [JsonPropertyName("logo_preset")] public string LogoPreset { get; set; } = "win11";
    [JsonPropertyName("custom_logo")] public string CustomLogo { get; set; } = "";
    [JsonPropertyName("show_os")] public bool ShowOs { get; set; } = true;
    [JsonPropertyName("show_host")] public bool ShowHost { get; set; } = true;
    [JsonPropertyName("show_kernel")] public bool ShowKernel { get; set; } = true;
    [JsonPropertyName("show_cpu")] public bool ShowCpu { get; set; } = true;
    [JsonPropertyName("show_gpu")] public bool ShowGpu { get; set; } = true;
    [JsonPropertyName("show_memory")] public bool ShowMemory { get; set; } = true;
    [JsonPropertyName("show_disk")] public bool ShowDisk { get; set; } = true;
    [JsonPropertyName("disk_letter")] public string DiskLetter { get; set; } = "C";
    [JsonPropertyName("show_shell")] public bool ShowShell { get; set; } = true;
    [JsonPropertyName("os_override")] public string OsOverride { get; set; } = "";
    [JsonPropertyName("host_override")] public string HostOverride { get; set; } = "";
    [JsonPropertyName("kernel_override")] public string KernelOverride { get; set; } = "";
    [JsonPropertyName("cpu_override")] public string CpuOverride { get; set; } = "";
    [JsonPropertyName("gpu_override")] public string GpuOverride { get; set; } = "";
    [JsonPropertyName("shell_override")] public string ShellOverride { get; set; } = "";
}

public sealed class ClocksConfig
{
    [JsonPropertyName("show")] public bool Show { get; set; } = true;
    [JsonPropertyName("use_12h")] public bool Use12h { get; set; } = false;
    [JsonPropertyName("items")] public List<ClockItem> Items { get; set; } = new()
    {
        new() { Label = "SYD", UtcOffsetHours = 11f, Enabled = true },
        new() { Label = "BJS", UtcOffsetHours = 8f, Enabled = true },
        new() { Label = "TYO", UtcOffsetHours = 9f, Enabled = true },
    };
}

public sealed class ClockItem
{
    [JsonPropertyName("label")] public string Label { get; set; } = "UTC";
    [JsonPropertyName("utc_offset_hours")] public float UtcOffsetHours { get; set; } = 0f;
    [JsonPropertyName("enabled")] public bool Enabled { get; set; } = true;
}

public sealed class TimerItem
{
    [JsonPropertyName("label")] public string Label { get; set; } = "EVENT";
    [JsonPropertyName("date")] public string Date { get; set; } = "01-01";
    [JsonPropertyName("enabled")] public bool Enabled { get; set; } = true;
}

public sealed class NoteConfig
{
    [JsonPropertyName("show")] public bool Show { get; set; } = true;
    [JsonPropertyName("title")] public string Title { get; set; } = "note";
    [JsonPropertyName("content")] public string Content { get; set; } = "";
}

public sealed class ModulesConfig
{
    [JsonPropertyName("show_top_bar")] public bool ShowTopBar { get; set; } = true;
    [JsonPropertyName("top_bar_center_mode")] public string TopBarCenterMode { get; set; } = "auto";
    [JsonPropertyName("show_screenfetch")] public bool ShowScreenfetch { get; set; } = true;
    [JsonPropertyName("show_cpu")] public bool ShowCpu { get; set; } = true;
    [JsonPropertyName("show_gpu")] public bool ShowGpu { get; set; } = true;
    [JsonPropertyName("show_mem")] public bool ShowMem { get; set; } = true;
    [JsonPropertyName("show_net")] public bool ShowNet { get; set; } = true;
    [JsonPropertyName("show_apps")] public bool ShowApps { get; set; } = true;
    [JsonPropertyName("max_apps")] public int MaxApps { get; set; } = 5;
    [JsonPropertyName("net_interface_filter")] public string NetInterfaceFilter { get; set; } = "";
}

public static class ConfigStore
{
    private static readonly JsonSerializerOptions JsonOpts = new() { WriteIndented = true };

    public static string GetConfigPath()
    {
        string baseDir = AppContext.BaseDirectory;
        string local = Path.Combine(baseDir, "config.json");
        try
        {
            if (File.Exists(local))
            {
                using var fs = File.Open(local, FileMode.Open, FileAccess.ReadWrite, FileShare.ReadWrite);
                return local;
            }
            string probe = Path.Combine(baseDir, ".sf_btop_write_test");
            File.WriteAllText(probe, "");
            File.Delete(probe);
            return local;
        }
        catch { }

        string appData = Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.ApplicationData), "sf-btop");
        Directory.CreateDirectory(appData);
        return Path.Combine(appData, "config.json");
    }

    public static AppConfig LoadOrCreate()
    {
        string path = GetConfigPath();
        try
        {
            if (File.Exists(path))
            {
                string json = File.ReadAllText(path);
                var cfg = JsonSerializer.Deserialize<AppConfig>(json);
                if (cfg != null) return cfg;
            }
        }
        catch { }
        var def = new AppConfig();
        Save(def);
        return def;
    }

    public static void Save(AppConfig cfg)
    {
        string path = GetConfigPath();
        string json = JsonSerializer.Serialize(cfg, JsonOpts);
        string tmp = path + ".tmp";
        try
        {
            File.WriteAllText(tmp, json);
            File.Move(tmp, path, overwrite: true);
        }
        catch
        {
            File.WriteAllText(path, json);
        }
    }

    public static bool IsStartupEnabled()
    {
        try
        {
            using var key = Registry.CurrentUser.OpenSubKey(@"Software\Microsoft\Windows\CurrentVersion\Run", false);
            return key?.GetValue("sf-btop") != null;
        }
        catch { return false; }
    }

    public static void SetStartupEnabled(bool enable)
    {
        using var key = Registry.CurrentUser.OpenSubKey(@"Software\Microsoft\Windows\CurrentVersion\Run", true);
        if (key == null) return;
        if (enable)
        {
            string exe = Path.Combine(AppContext.BaseDirectory, "sf-btop.exe");
            key.SetValue("sf-btop", $"\"{exe}\"");
        }
        else
        {
            key.DeleteValue("sf-btop", false);
        }
    }
}
