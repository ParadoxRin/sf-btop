using Microsoft.UI.Xaml;
using System.Threading;

namespace SfBtopSettings;

public partial class App : Application
{
    private Window? _window;
    private static Mutex? _singleInstanceMutex;

    public App()
    {
        InitializeComponent();
    }

    protected override void OnLaunched(LaunchActivatedEventArgs args)
    {
        _singleInstanceMutex = new Mutex(true, "Local\\SfBtopSettingsWinUISingleton", out bool createdNew);
        if (!createdNew)
        {
            Exit();
            return;
        }

        _window = new MainWindow();
        _window.Activate();
    }
}
