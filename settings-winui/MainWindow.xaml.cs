using Microsoft.UI;
using Microsoft.UI.Windowing;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Controls.Primitives;
using Microsoft.UI.Xaml.Media;
using System;
using System.Collections.Generic;
using System.Diagnostics;
using Windows.Graphics;
using Windows.Storage.Pickers;
using Windows.UI;
using WinRT.Interop;

namespace SfBtopSettings;

public sealed partial class MainWindow : Window
{
    private AppConfig _cfg;
    private AppWindow _appWindow;
    private bool _ready;
    private bool _iconButtonsBuilt;
    private bool _themeSwatchesBuilt;
    private int _activeColorIdx;
    private Flyout? _sharedColorFlyout;
    private ColorPicker? _sharedColorPicker;
    private readonly DispatcherTimer _debounceTimer;
    private readonly Border?[] _swatchRects = new Border?[10];

    private static readonly string[] ColorLabels =
        ["正文", "高亮", "暗字", "强调", "青色", "主色", "警告", "高载", "网络", "音频"];

    private static readonly string[] CanvasVars =
        ["{OS}", "{HOST}", "{KERNEL}", "{CPU}", "{GPU}", "{MEM}", "{DISK}", "{SHELL}", "{UPTIME}", "{IP}"];

    private static readonly string[] AsciiSymbols =
        ["█", "▓", "▒", "░", "▀", "▄", "▌", "▐", "■", "◆", "●", "★", "◢", "◣", "◤", "◥", "┌", "┐", "└", "┘", "─", "│", "╱", "╲"];

    public MainWindow()
    {
        InitializeComponent();

        // Seamless Windows 11 File Explorer title bar & clean initial size
        ExtendsContentIntoTitleBar = true;
        SetTitleBar(AppTitleBar);
        var hwnd = WindowNative.GetWindowHandle(this);
        var winId = Win32Interop.GetWindowIdFromWindow(hwnd);
        _appWindow = AppWindow.GetFromWindowId(winId);
        _appWindow.Resize(new SizeInt32(980, 680));
        RootGrid.ActualThemeChanged += (_, _) => SyncTitleBarButtonColors();

        _debounceTimer = new DispatcherTimer { Interval = TimeSpan.FromMilliseconds(140) };
        _debounceTimer.Tick += (_, _) =>
        {
            _debounceTimer.Stop();
            if (_ready && LiveSyncToggle.IsOn) ApplyAndSave("已实时应用到桌面");
        };

        _cfg = ConfigStore.LoadOrCreate();
        PopulateUi(_cfg);
    }

    private void EnsureIconButtonsBuilt()
    {
        if (_iconButtonsBuilt) return;
        _iconButtonsBuilt = true;

        // 10 Dynamic Component Variable Pills (2 rows x 5)
        for (int row = 0; row < 2; row++)
        {
            var sp = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 6 };
            for (int col = 0; col < 5; col++)
            {
                string token = CanvasVars[row * 5 + col];
                var btn = new Button
                {
                    Content = token,
                    FontFamily = new FontFamily("Consolas"),
                    FontSize = 12,
                    Padding = new Thickness(10, 4, 10, 4),
                    Foreground = new SolidColorBrush(Color.FromArgb(255, 125, 224, 152))
                };
                btn.Click += (_, _) =>
                {
                    InsertIntoIconEditor(token);
                    SelectComboByTag(LogoCombo, "canvas");
                    SelectComboByTag(IconPresetCombo, "canvas");
                    if (_ready && LiveSyncToggle.IsOn) ApplyAndSave("已插入组件并切至自由画布");
                };
                sp.Children.Add(btn);
            }
            VarButtonsHost.Children.Add(sp);
        }

        // 24 ASCII Symbol Pills (2 rows x 12)
        for (int row = 0; row < 2; row++)
        {
            var sp = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 5 };
            for (int col = 0; col < 12; col++)
            {
                string sym = AsciiSymbols[row * 12 + col];
                var btn = new Button
                {
                    Content = sym,
                    FontFamily = new FontFamily("Consolas"),
                    FontSize = 13,
                    Width = 36,
                    Height = 30,
                    Padding = new Thickness(0),
                    Foreground = new SolidColorBrush(Color.FromArgb(255, 92, 168, 255))
                };
                btn.Click += (_, _) =>
                {
                    InsertIntoIconEditor(sym);
                    string cur = GetComboTag(IconPresetCombo);
                    if (cur != "custom" && cur != "canvas")
                    {
                        SelectComboByTag(LogoCombo, "custom");
                        SelectComboByTag(IconPresetCombo, "custom");
                    }
                    if (_ready && LiveSyncToggle.IsOn) ApplyAndSave("已插入符号并实时更新");
                };
                sp.Children.Add(btn);
            }
            SymbolButtonsHost.Children.Add(sp);
        }
    }

    private void EnsureThemeSwatchesBuilt()
    {
        if (_themeSwatchesBuilt) return;
        _themeSwatchesBuilt = true;

        // 10 Theme Color Swatch Buttons sharing ONE lazily-created WinUI 3 ColorPicker Flyout
        for (int r = 0; r < 2; r++) ColorSwatchesGrid.RowDefinitions.Add(new RowDefinition());
        for (int c = 0; c < 5; c++) ColorSwatchesGrid.ColumnDefinitions.Add(new ColumnDefinition());

        for (int i = 0; i < 10; i++)
        {
            int idx = i;
            var sw = new Border
            {
                Width = 20,
                Height = 20,
                CornerRadius = new CornerRadius(4),
                BorderBrush = new SolidColorBrush(Color.FromArgb(90, 255, 255, 255)),
                BorderThickness = new Thickness(1)
            };
            _swatchRects[idx] = sw;

            var content = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 8 };
            content.Children.Add(sw);
            content.Children.Add(new TextBlock { Text = ColorLabels[idx], VerticalAlignment = VerticalAlignment.Center, FontSize = 12 });

            var btn = new Button
            {
                Content = content,
                HorizontalAlignment = HorizontalAlignment.Stretch,
                HorizontalContentAlignment = HorizontalAlignment.Left,
                Padding = new Thickness(10, 6, 10, 6)
            };
            btn.Click += (s, _) =>
            {
                if (_sharedColorFlyout == null || _sharedColorPicker == null)
                {
                    _sharedColorPicker = new ColorPicker
                    {
                        ColorSpectrumShape = ColorSpectrumShape.Ring,
                        IsMoreButtonVisible = false,
                        IsColorSliderVisible = true,
                        IsColorChannelTextInputVisible = true,
                        IsHexInputVisible = true,
                        IsAlphaEnabled = false
                    };
                    _sharedColorPicker.ColorChanged += (_, args) =>
                    {
                        if (!_ready) return;
                        byte[] rgb = [args.NewColor.R, args.NewColor.G, args.NewColor.B];
                        _cfg.Theme.SetColor(_activeColorIdx, rgb);
                        if (_swatchRects[_activeColorIdx] is Border targetSw)
                            targetSw.Background = new SolidColorBrush(args.NewColor);
                        _ready = false;
                        SelectComboByTag(ThemeCombo, "custom");
                        _ready = true;
                        if (LiveSyncToggle.IsOn) ScheduleSave();
                    };
                    _sharedColorFlyout = new Flyout { Content = _sharedColorPicker };
                }

                _activeColorIdx = idx;
                var c = _cfg.Theme.GetColor(idx);
                _ready = false;
                _sharedColorPicker.Color = Color.FromArgb(255, c[0], c[1], c[2]);
                _ready = true;
                if (s is FrameworkElement fe) _sharedColorFlyout.ShowAt(fe);
            };

            Grid.SetRow(btn, idx / 5);
            Grid.SetColumn(btn, idx % 5);
            ColorSwatchesGrid.Children.Add(btn);
        }
        RefreshColorSwatches();
    }

    private void InsertIntoIconEditor(string text)
    {
        int start = IconEditBox.SelectionStart;
        string cur = IconEditBox.Text ?? "";
        if (start < 0 || start > cur.Length) start = cur.Length;
        IconEditBox.Text = cur.Insert(start, text);
        IconEditBox.SelectionStart = start + text.Length;
        IconEditBox.Focus(FocusState.Programmatic);
    }

    private void NavView_SelectionChanged(NavigationView sender, NavigationViewSelectionChangedEventArgs args)
    {
        if (args.SelectedItem is not NavigationViewItem item) return;
        string tag = item.Tag?.ToString() ?? "appearance";
        if (tag == "icon") EnsureIconButtonsBuilt();
        if (tag == "theme") EnsureThemeSwatchesBuilt();
        PageAppearance.Visibility = tag == "appearance" ? Visibility.Visible : Visibility.Collapsed;
        PageScreenFetch.Visibility = tag == "screenfetch" ? Visibility.Visible : Visibility.Collapsed;
        PageIcon.Visibility = tag == "icon" ? Visibility.Visible : Visibility.Collapsed;
        PageClocks.Visibility = tag == "clocks" ? Visibility.Visible : Visibility.Collapsed;
        PageModules.Visibility = tag == "modules" ? Visibility.Visible : Visibility.Collapsed;
        PageTheme.Visibility = tag == "theme" ? Visibility.Visible : Visibility.Collapsed;
    }

    private static void SelectComboByTag(ComboBox cb, string tag)
    {
        for (int i = 0; i < cb.Items.Count; i++)
        {
            if (cb.Items[i] is ComboBoxItem item && string.Equals(item.Tag?.ToString(), tag, StringComparison.OrdinalIgnoreCase))
            {
                cb.SelectedIndex = i;
                return;
            }
        }
        if (cb.Items.Count > 0) cb.SelectedIndex = 0;
    }

    private static string GetComboTag(ComboBox cb) =>
        cb.SelectedItem is ComboBoxItem item ? (item.Tag?.ToString() ?? "") : "";

    private void RefreshColorSwatches()
    {
        for (int i = 0; i < 10; i++)
        {
            if (_swatchRects[i] is Border sw)
            {
                var c = _cfg.Theme.GetColor(i);
                sw.Background = new SolidColorBrush(Color.FromArgb(255, c[0], c[1], c[2]));
            }
        }
    }

    private void PopulateUi(AppConfig cfg)
    {
        _ready = false;

        // Page 0
        SelectComboByTag(BgSourceCombo, cfg.Appearance.BgSource);
        WallpaperPathBox.Text = cfg.Appearance.WallpaperPath;
        AcrylicToggle.IsOn = cfg.Appearance.AcrylicEnabled;
        SelectComboByTag(AcrylicScopeCombo, cfg.Appearance.AcrylicScope);
        TintSlider.Value = Math.Clamp(Math.Round(cfg.Appearance.AcrylicTintAlpha * 100), 0, 95);
        TintValText.Text = $"{TintSlider.Value:0}%";
        BlurSlider.Value = Math.Clamp(Math.Round(cfg.Appearance.AcrylicBlur), 0, 24);
        BlurValText.Text = $"{BlurSlider.Value:0} px";
        FgOpacitySlider.Value = Math.Clamp(Math.Round(cfg.Appearance.FgOpacity * 100), 20, 100);
        FgOpacityValText.Text = $"{FgOpacitySlider.Value:0}%";
        SelectComboByTag(FontCombo, cfg.Appearance.FontPreset);
        VhsToggle.IsOn = cfg.VhsScanlines;

        // Page 1 & 2
        SelectComboByTag(LogoCombo, cfg.Screenfetch.LogoPreset);
        SelectComboByTag(IconPresetCombo, cfg.Screenfetch.LogoPreset);
        IconEditBox.Text = cfg.Screenfetch.CustomLogo;
        DiskLetterBox.Text = cfg.Screenfetch.DiskLetter;
        SfOsToggle.IsOn = cfg.Screenfetch.ShowOs;
        SfHostToggle.IsOn = cfg.Screenfetch.ShowHost;
        SfKernToggle.IsOn = cfg.Screenfetch.ShowKernel;
        SfCpuToggle.IsOn = cfg.Screenfetch.ShowCpu;
        SfGpuToggle.IsOn = cfg.Screenfetch.ShowGpu;
        SfMemToggle.IsOn = cfg.Screenfetch.ShowMemory;
        SfDiskToggle.IsOn = cfg.Screenfetch.ShowDisk;
        SfShellToggle.IsOn = cfg.Screenfetch.ShowShell;
        UserHostOvrBox.Text = cfg.UserHostOverride;
        OsOvrBox.Text = cfg.Screenfetch.OsOverride;
        HostOvrBox.Text = cfg.Screenfetch.HostOverride;
        CpuOvrBox.Text = cfg.Screenfetch.CpuOverride;
        GpuOvrBox.Text = cfg.Screenfetch.GpuOverride;

        // Page 3
        ClockShowToggle.IsOn = cfg.Clocks.Show;
        Clock12hToggle.IsOn = cfg.Clocks.Use12h;
        var clkRows = new (CheckBox, TextBox, TextBox)[]
        {
            (Clk0Chk, Clk0Lbl, Clk0Off), (Clk1Chk, Clk1Lbl, Clk1Off), (Clk2Chk, Clk2Lbl, Clk2Off)
        };
        for (int i = 0; i < 3; i++)
        {
            if (i < cfg.Clocks.Items.Count)
            {
                clkRows[i].Item1.IsChecked = cfg.Clocks.Items[i].Enabled;
                clkRows[i].Item2.Text = cfg.Clocks.Items[i].Label;
                clkRows[i].Item3.Text = cfg.Clocks.Items[i].UtcOffsetHours.ToString();
            }
        }
        var tmrRows = new (CheckBox, TextBox, TextBox)[]
        {
            (Tmr0Chk, Tmr0Lbl, Tmr0Date), (Tmr1Chk, Tmr1Lbl, Tmr1Date)
        };
        for (int i = 0; i < 2; i++)
        {
            if (i < cfg.Timers.Count)
            {
                tmrRows[i].Item1.IsChecked = cfg.Timers[i].Enabled;
                tmrRows[i].Item2.Text = cfg.Timers[i].Label;
                tmrRows[i].Item3.Text = cfg.Timers[i].Date;
            }
        }
        AudioShowToggle.IsOn = cfg.Audio.Show;
        AudioSensSlider.Value = Math.Clamp(Math.Round(cfg.Audio.Sensitivity * 100), 30, 300);
        AudioSensValText.Text = $"{AudioSensSlider.Value / 100.0:0.00}x";

        // Page 4
        ModTopBarToggle.IsOn = cfg.Modules.ShowTopBar;
        ModSfToggle.IsOn = cfg.Modules.ShowScreenfetch;
        ModClkToggle.IsOn = cfg.Clocks.Show;
        ModAudToggle.IsOn = cfg.Audio.Show;
        ModCpuToggle.IsOn = cfg.Modules.ShowCpu;
        ModGpuToggle.IsOn = cfg.Modules.ShowGpu;
        ModAppsToggle.IsOn = cfg.Modules.ShowApps;
        ModMemToggle.IsOn = cfg.Modules.ShowMem;
        ModNetToggle.IsOn = cfg.Modules.ShowNet;
        ModNlToggle.IsOn = cfg.NoteLeft.Show;
        ModNrToggle.IsOn = cfg.NoteRight.Show;
        SelectComboByTag(TopBarCenterCombo, cfg.Modules.TopBarCenterMode);
        MaxAppsBox.Text = cfg.Modules.MaxApps.ToString();
        NetFilterBox.Text = cfg.Modules.NetInterfaceFilter;
        NlTitleBox.Text = cfg.NoteLeft.Title;
        NlContentBox.Text = cfg.NoteLeft.Content;
        NrTitleBox.Text = cfg.NoteRight.Title;
        NrContentBox.Text = cfg.NoteRight.Content;

        // Page 5
        SelectComboByTag(ThemeCombo, cfg.Theme.Preset);
        RefreshColorSwatches();
        SelectComboByTag(ConsoleThemeCombo, cfg.Appearance.ConsoleTheme);
        ApplyConsoleTheme(cfg.Appearance.ConsoleTheme);
        RefreshSlider.Value = Math.Clamp(cfg.RefreshMs, 500, 3000);
        RefreshValText.Text = $"{RefreshSlider.Value:0} ms";
        StartupToggle.IsOn = ConfigStore.IsStartupEnabled();

        _ready = true;
    }

    private void ApplyAndSave(string reason)
    {
        _cfg.Appearance.BgSource = GetComboTag(BgSourceCombo);
        _cfg.Appearance.WallpaperPath = WallpaperPathBox.Text.Trim();
        _cfg.Appearance.AcrylicEnabled = AcrylicToggle.IsOn;
        _cfg.Appearance.AcrylicScope = GetComboTag(AcrylicScopeCombo);
        _cfg.Appearance.AcrylicTintAlpha = (float)(TintSlider.Value / 100.0);
        _cfg.Appearance.AcrylicBlur = (float)BlurSlider.Value;
        _cfg.Appearance.FgOpacity = (float)(FgOpacitySlider.Value / 100.0);
        _cfg.Appearance.FontPreset = GetComboTag(FontCombo);
        _cfg.VhsScanlines = VhsToggle.IsOn;

        _cfg.Screenfetch.LogoPreset = GetComboTag(LogoCombo);
        _cfg.Screenfetch.CustomLogo = IconEditBox.Text.Replace("\r\n", "\n").Replace("\r", "\n");
        if (!string.IsNullOrWhiteSpace(DiskLetterBox.Text))
            _cfg.Screenfetch.DiskLetter = DiskLetterBox.Text.Trim();
        _cfg.Screenfetch.ShowOs = SfOsToggle.IsOn;
        _cfg.Screenfetch.ShowHost = SfHostToggle.IsOn;
        _cfg.Screenfetch.ShowKernel = SfKernToggle.IsOn;
        _cfg.Screenfetch.ShowCpu = SfCpuToggle.IsOn;
        _cfg.Screenfetch.ShowGpu = SfGpuToggle.IsOn;
        _cfg.Screenfetch.ShowMemory = SfMemToggle.IsOn;
        _cfg.Screenfetch.ShowDisk = SfDiskToggle.IsOn;
        _cfg.Screenfetch.ShowShell = SfShellToggle.IsOn;
        _cfg.UserHostOverride = UserHostOvrBox.Text.Trim();
        _cfg.Screenfetch.OsOverride = OsOvrBox.Text.Trim();
        _cfg.Screenfetch.HostOverride = HostOvrBox.Text.Trim();
        _cfg.Screenfetch.CpuOverride = CpuOvrBox.Text.Trim();
        _cfg.Screenfetch.GpuOverride = GpuOvrBox.Text.Trim();

        _cfg.Clocks.Show = ClockShowToggle.IsOn;
        _cfg.Clocks.Use12h = Clock12hToggle.IsOn;
        var clkRows = new (CheckBox, TextBox, TextBox)[]
        {
            (Clk0Chk, Clk0Lbl, Clk0Off), (Clk1Chk, Clk1Lbl, Clk1Off), (Clk2Chk, Clk2Lbl, Clk2Off)
        };
        var clks = new List<ClockItem>();
        foreach (var (chk, lbl, off) in clkRows)
        {
            if (!string.IsNullOrWhiteSpace(lbl.Text))
            {
                float.TryParse(off.Text.Trim(), out float h);
                clks.Add(new ClockItem { Enabled = chk.IsChecked == true, Label = lbl.Text.Trim(), UtcOffsetHours = Math.Clamp(h, -12f, 14f) });
            }
        }
        if (clks.Count > 0) _cfg.Clocks.Items = clks;

        var tmrRows = new (CheckBox, TextBox, TextBox)[]
        {
            (Tmr0Chk, Tmr0Lbl, Tmr0Date), (Tmr1Chk, Tmr1Lbl, Tmr1Date)
        };
        var tmrs = new List<TimerItem>();
        foreach (var (chk, lbl, dt) in tmrRows)
        {
            if (!string.IsNullOrWhiteSpace(lbl.Text) && !string.IsNullOrWhiteSpace(dt.Text))
                tmrs.Add(new TimerItem { Enabled = chk.IsChecked == true, Label = lbl.Text.Trim(), Date = dt.Text.Trim() });
        }
        _cfg.Timers = tmrs;

        _cfg.Audio.Show = AudioShowToggle.IsOn;
        _cfg.Audio.Sensitivity = (float)(AudioSensSlider.Value / 100.0);

        _cfg.Modules.ShowTopBar = ModTopBarToggle.IsOn;
        _cfg.Modules.ShowScreenfetch = ModSfToggle.IsOn;
        _cfg.Modules.ShowCpu = ModCpuToggle.IsOn;
        _cfg.Modules.ShowGpu = ModGpuToggle.IsOn;
        _cfg.Modules.ShowApps = ModAppsToggle.IsOn;
        _cfg.Modules.ShowMem = ModMemToggle.IsOn;
        _cfg.Modules.ShowNet = ModNetToggle.IsOn;
        _cfg.Modules.TopBarCenterMode = GetComboTag(TopBarCenterCombo);
        if (int.TryParse(MaxAppsBox.Text.Trim(), out int ma)) _cfg.Modules.MaxApps = Math.Clamp(ma, 1, 10);
        _cfg.Modules.NetInterfaceFilter = NetFilterBox.Text.Trim();
        _cfg.NoteLeft.Show = ModNlToggle.IsOn;
        if (!string.IsNullOrWhiteSpace(NlTitleBox.Text)) _cfg.NoteLeft.Title = NlTitleBox.Text.Trim();
        _cfg.NoteLeft.Content = NlContentBox.Text.Replace("\r\n", "\n").Replace("\r", "\n");
        _cfg.NoteRight.Show = ModNrToggle.IsOn;
        if (!string.IsNullOrWhiteSpace(NrTitleBox.Text)) _cfg.NoteRight.Title = NrTitleBox.Text.Trim();
        _cfg.NoteRight.Content = NrContentBox.Text.Replace("\r\n", "\n").Replace("\r", "\n");

        _cfg.RefreshMs = (ulong)(Math.Round(RefreshSlider.Value / 50.0) * 50);
        _cfg.Appearance.ConsoleTheme = GetComboTag(ConsoleThemeCombo);

        try
        {
            ConfigStore.Save(_cfg);
            StatusText.Text = $"✓ {reason} ({DateTime.Now:HH:mm:ss})";
        }
        catch (Exception ex)
        {
            StatusText.Text = $"× 保存失败: {ex.Message}";
        }
    }

    private void ScheduleSave()
    {
        _debounceTimer.Stop();
        _debounceTimer.Start();
    }

    private void AnyControl_Changed(object sender, RoutedEventArgs e)
    {
        if (!_ready || !LiveSyncToggle.IsOn) return;
        ApplyAndSave("已实时应用到桌面");
    }

    private void AnyText_Changed(object sender, TextChangedEventArgs e)
    {
        if (!_ready || !LiveSyncToggle.IsOn) return;
        ScheduleSave();
    }

    private void Slider_Changed(object sender, RangeBaseValueChangedEventArgs e)
    {
        if (!_ready) return;
        TintValText.Text = $"{TintSlider.Value:0}%";
        BlurValText.Text = $"{BlurSlider.Value:0} px";
        FgOpacityValText.Text = $"{FgOpacitySlider.Value:0}%";
        AudioSensValText.Text = $"{AudioSensSlider.Value / 100.0:0.00}x";
        RefreshValText.Text = $"{Math.Round(RefreshSlider.Value / 50.0) * 50:0} ms";
        if (LiveSyncToggle.IsOn) ScheduleSave();
    }

    private void LogoCombo_Changed(object sender, SelectionChangedEventArgs e)
    {
        if (!_ready) return;
        _ready = false;
        SelectComboByTag(IconPresetCombo, GetComboTag(LogoCombo));
        _ready = true;
        if (LiveSyncToggle.IsOn) ApplyAndSave("图标模式已实时应用");
    }

    private void IconPresetCombo_Changed(object sender, SelectionChangedEventArgs e)
    {
        if (!_ready) return;
        _ready = false;
        SelectComboByTag(LogoCombo, GetComboTag(IconPresetCombo));
        _ready = true;
        if (LiveSyncToggle.IsOn) ApplyAndSave("图标模式已实时应用");
    }

    private void IconEditBox_TextChanged(object sender, TextChangedEventArgs e)
    {
        if (!_ready) return;
        string cur = GetComboTag(LogoCombo);
        if (cur != "custom" && cur != "canvas")
        {
            _ready = false;
            SelectComboByTag(LogoCombo, "custom");
            SelectComboByTag(IconPresetCombo, "custom");
            _ready = true;
        }
        if (LiveSyncToggle.IsOn) ScheduleSave();
    }

    private void ClockShowToggle_Toggled(object sender, RoutedEventArgs e)
    {
        if (!_ready) return;
        _ready = false; ModClkToggle.IsOn = ClockShowToggle.IsOn; _ready = true;
        if (LiveSyncToggle.IsOn) ApplyAndSave("已实时应用到桌面");
    }

    private void ModClkToggle_Toggled(object sender, RoutedEventArgs e)
    {
        if (!_ready) return;
        _ready = false; ClockShowToggle.IsOn = ModClkToggle.IsOn; _ready = true;
        if (LiveSyncToggle.IsOn) ApplyAndSave("已实时应用到桌面");
    }

    private void AudioShowToggle_Toggled(object sender, RoutedEventArgs e)
    {
        if (!_ready) return;
        _ready = false; ModAudToggle.IsOn = AudioShowToggle.IsOn; _ready = true;
        if (LiveSyncToggle.IsOn) ApplyAndSave("已实时应用到桌面");
    }

    private void ModAudToggle_Toggled(object sender, RoutedEventArgs e)
    {
        if (!_ready) return;
        _ready = false; AudioShowToggle.IsOn = ModAudToggle.IsOn; _ready = true;
        if (LiveSyncToggle.IsOn) ApplyAndSave("已实时应用到桌面");
    }

    private void ApplyConsoleTheme(string mode)
    {
        RootGrid.RequestedTheme = mode switch
        {
            "dark" => ElementTheme.Dark,
            "light" => ElementTheme.Light,
            _ => ElementTheme.Default
        };
        SyncTitleBarButtonColors();
    }

    private void SyncTitleBarButtonColors()
    {
        if (!AppWindowTitleBar.IsCustomizationSupported()) return;
        var tb = _appWindow.TitleBar;
        bool isDark = RootGrid.ActualTheme == ElementTheme.Dark;
        tb.ButtonForegroundColor = isDark ? Colors.White : Colors.Black;
        tb.ButtonInactiveForegroundColor = isDark
            ? Color.FromArgb(255, 160, 160, 160)
            : Color.FromArgb(255, 110, 110, 110);
        tb.ButtonHoverForegroundColor = isDark ? Colors.White : Colors.Black;
        tb.ButtonHoverBackgroundColor = isDark
            ? Color.FromArgb(24, 255, 255, 255)
            : Color.FromArgb(20, 0, 0, 0);
        tb.ButtonPressedBackgroundColor = isDark
            ? Color.FromArgb(40, 255, 255, 255)
            : Color.FromArgb(35, 0, 0, 0);
        tb.ButtonBackgroundColor = Colors.Transparent;
        tb.ButtonInactiveBackgroundColor = Colors.Transparent;
    }

    private void ConsoleThemeCombo_Changed(object sender, SelectionChangedEventArgs e)
    {
        if (!_ready) return;
        string mode = GetComboTag(ConsoleThemeCombo);
        ApplyConsoleTheme(mode);
        if (LiveSyncToggle.IsOn) ApplyAndSave("控制台主题已切换");
    }

    private void ThemeCombo_Changed(object sender, SelectionChangedEventArgs e)
    {
        if (!_ready) return;
        string preset = GetComboTag(ThemeCombo);
        if (preset != "custom")
        {
            _cfg.Theme = ThemeConfig.FromPreset(preset);
            RefreshColorSwatches();
        }
        if (LiveSyncToggle.IsOn) ApplyAndSave("配色主题已实时应用");
    }

    private void StartupToggle_Toggled(object sender, RoutedEventArgs e)
    {
        if (!_ready) return;
        ConfigStore.SetStartupEnabled(StartupToggle.IsOn);
        StatusText.Text = StartupToggle.IsOn ? "✓ 已开启开机自动启动" : "✓ 已关闭开机自动启动";
    }

    private void LiveSyncToggle_Toggled(object sender, RoutedEventArgs e)
    {
        if (!_ready) return;
        if (LiveSyncToggle.IsOn) ApplyAndSave("实时预览已开启并同步");
        else StatusText.Text = "实时同步已暂停（点击下方按钮保存）";
    }

    private void SaveNowBtn_Click(object sender, RoutedEventArgs e)
    {
        _debounceTimer.Stop();
        ApplyAndSave("配置已保存并应用");
    }

    private async void BrowseWallpaper_Click(object sender, RoutedEventArgs e)
    {
        var picker = new FileOpenPicker();
        picker.FileTypeFilter.Add(".png");
        picker.FileTypeFilter.Add(".jpg");
        picker.FileTypeFilter.Add(".jpeg");
        picker.FileTypeFilter.Add(".webp");
        InitializeWithWindow.Initialize(picker, WindowNative.GetWindowHandle(this));
        var file = await picker.PickSingleFileAsync();
        if (file != null)
        {
            WallpaperPathBox.Text = file.Path;
            if (LiveSyncToggle.IsOn) ApplyAndSave("静态壁纸已实时应用");
        }
    }

    private void ClearWallpaper_Click(object sender, RoutedEventArgs e)
    {
        WallpaperPathBox.Text = "";
        if (LiveSyncToggle.IsOn) ApplyAndSave("已恢复读取系统默认壁纸");
    }

    private void ExampleGrad_Click(object sender, RoutedEventArgs e) =>
        ApplyIconPreset("custom", "@grad #00F0FF #FF2A6D\n██████  ██████\n██████  ██████\n██████  ██████\n\n██████  ██████\n██████  ██████\n██████  ██████", "竖渐变示例已应用");

    private void ExampleMulti_Click(object sender, RoutedEventArgs e) =>
        ApplyIconPreset("custom", "{#F25022}██████  {#7FBA00}██████\n{#F25022}██████  {#7FBA00}██████\n{#F25022}██████  {#7FBA00}██████\n\n{#00A4EF}██████  {#FFB900}██████\n{#00A4EF}██████  {#FFB900}██████\n{#00A4EF}██████  {#FFB900}██████", "微软四色示例已应用");

    private void ExampleRainbow_Click(object sender, RoutedEventArgs e) =>
        ApplyIconPreset("custom", "@rainbow\n      ◢██◣\n    ◢██████◣\n  ◢██◤    ◥██◣\n ▐██▌  ★   ▐██▌\n  ◥██◣    ◢██◤\n    ◥██████◤\n      ◥██◤", "彩虹星图示例已应用");

    private void ExampleCanvas_Click(object sender, RoutedEventArgs e) =>
        ApplyIconPreset("canvas", "{#00F0FF->#FF2A6D}┌──────────────────┐  {#FFB900}OS:{/}     {#E6EDF7}{OS:34}\n{#00F0FF->#FF2A6D}│    ◢██████◣      │  {#FFB900}Host:{/}   {#E6EDF7}{HOST:34}\n{#00F0FF->#FF2A6D}│  ◢██◤    ◥██◣    │  {#FFB900}Kernel:{/} {#E6EDF7}{KERNEL:34}\n{#00F0FF->#FF2A6D}│ ▐██▌  ★   ▐██▌   │  {#7DE098}CPU:{/}    {#E6EDF7}{CPU:34}\n{#00F0FF->#FF2A6D}│  ◥██◣    ◢██◤    │  {#7DE098}GPU:{/}    {#E6EDF7}{GPU:34}\n{#00F0FF->#FF2A6D}│    ◥██████◤      │  {#5CA8FF}MEM:{/}    {#E6EDF7}{MEM:34}\n{#00F0FF->#FF2A6D}│   > SF × BTOP    │  {#5CA8FF}Disk:{/}   {#E6EDF7}{DISK:34}\n{#00F0FF->#FF2A6D}└──────────────────┘  {#94A3B8}UP:{/} {#E6EDF7}{UPTIME}  {#94A3B8}IP:{/} {#E6EDF7}{IP}", "全框自由画布示例已应用");

    private void ApplyIconPreset(string presetTag, string content, string msg)
    {
        _ready = false;
        IconEditBox.Text = content;
        SelectComboByTag(LogoCombo, presetTag);
        SelectComboByTag(IconPresetCombo, presetTag);
        _ready = true;
        if (LiveSyncToggle.IsOn) ApplyAndSave(msg);
    }

    private void ClearIcon_Click(object sender, RoutedEventArgs e)
    {
        IconEditBox.Text = "";
        if (LiveSyncToggle.IsOn) ApplyAndSave("已清空自定义图标");
    }

    private void ResetDefaults_Click(object sender, RoutedEventArgs e)
    {
        _cfg = new AppConfig();
        PopulateUi(_cfg);
        ApplyAndSave("已恢复默认配置");
    }

    private void OpenConfigJson_Click(object sender, RoutedEventArgs e)
    {
        Process.Start(new ProcessStartInfo("notepad.exe", $"\"{ConfigStore.GetConfigPath()}\"") { UseShellExecute = true });
    }
}
