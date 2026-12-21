using System.IO;
using System.Windows;
using ZoneSnap.App.Native;
using ZoneSnap.Core;

namespace ZoneSnap.App;

internal static class Program
{
    [STAThread]
    static void Main(string[] args)
    {
        // Build tooling: regenerates Assets/app.ico, the icon embedded in the exe, from the drawing code.
        if (args.Length == 2 && args[0] == "--write-icon")
        {
            AppIcon.WriteIco(args[1]);
            return;
        }

        using var mutex = new Mutex(initiallyOwned: true, "ZoneSnap.SingleInstance", out bool first);
        if (!first) return;

        var app = new Application { ShutdownMode = ShutdownMode.OnExplicitShutdown };
        Theme.Apply(app);
        app.Resources.MergedDictionaries.Add(new ResourceDictionary { Source = new Uri("/ZoneSnap;component/Styles.xaml", UriKind.Relative) });
        using var host = new AppHost(app);
        app.Run();
    }
}

/// <summary>Creates the services, wires them together and owns the windows.</summary>
internal sealed class AppHost : IDisposable
{
    readonly Application app;
    readonly MonitorService monitors = new();
    readonly WindowMover mover = new();
    readonly HotkeyService hotkeys = new();
    readonly ZoneController controller;
    readonly DragSnap dragSnap;
    readonly WinArrowHook arrowHook;
    readonly TrayIcon tray;
    EditorWindow? editor;
    PickerWindow? picker;
    SettingsWindow? settingsWindow;

    public AppHost(Application app)
    {
        this.app = app;
        string settingsPath = Path.Combine(Log.Directory, "settings.json");
        var loaded = SettingsStore.Load(settingsPath);

        controller = new ZoneController(loaded.Settings, settingsPath, monitors, mover);
        tray = new TrayIcon(controller, monitors);
        dragSnap = new DragSnap(controller, monitors, mover);
        arrowHook = new WinArrowHook(controller.CanMoveActiveWindow, controller.MoveActiveWindow);

        controller.Notify += tray.ShowBalloon;
        tray.EditRequested += OpenEditor;
        tray.SettingsRequested += OpenSettings;
        tray.ExitRequested += app.Shutdown;
        app.DispatcherUnhandledException += (_, e) =>
        {
            Log.Error("unhandled", e.Exception);
            tray.ShowBalloon("오류가 발생했습니다. 자세한 내용은 zonesnap.log를 확인하세요.");
            e.Handled = true;
        };

        if (!controller.Settings.StartMenuShortcutCreated && StartMenuShortcut.Create())
        {
            controller.Settings.StartMenuShortcutCreated = true;
            controller.Save();
        }

        var failed = RegisterHotkeys(controller.Settings.Hotkeys);
        if (loaded.Warning != null) tray.ShowBalloon(loaded.Warning);
        else if (failed.Count > 0) tray.ShowBalloon("다른 프로그램이 사용 중이라 등록하지 못한 단축키: " + string.Join(", ", failed));
    }

    /// <summary>Registers every hotkey from <paramref name="h"/>. Returns the names of those that could not be registered.</summary>
    List<string> RegisterHotkeys(HotkeySettings h)
    {
        hotkeys.UnregisterAll();
        var failed = new List<string>();
        if (!hotkeys.Register(h.Editor, () => OpenEditor(null))) failed.Add("구역 편집");
        if (!hotkeys.Register(h.Picker, OpenPicker)) failed.Add("레이아웃 선택");
        if (HotkeyService.TryParseModifiers(h.ZoneNumberModifiers, out uint modifiers))
        {
            for (int n = 1; n <= 9; n++)
            {
                int zone = n - 1;
                if (!hotkeys.Register(modifiers, (uint)('0' + n), () => controller.SendActiveWindowToZone(zone)))
                {
                    failed.Add($"구역 {n}");
                }
            }
        }
        else failed.Add("구역 번호");
        arrowHook.Enabled = h.OverrideWinArrows;
        return failed;
    }

    /// <summary>Tries new hotkeys; when any fails, the previous set is put back and the failures are returned.</summary>
    IReadOnlyList<string> ApplyHotkeys(HotkeySettings candidate)
    {
        var failed = RegisterHotkeys(candidate);
        if (failed.Count > 0)
        {
            RegisterHotkeys(controller.Settings.Hotkeys);
            return failed;
        }
        var h = controller.Settings.Hotkeys;
        h.Editor = candidate.Editor;
        h.Picker = candidate.Picker;
        h.ZoneNumberModifiers = candidate.ZoneNumberModifiers;
        h.OverrideWinArrows = candidate.OverrideWinArrows;
        h.SnapKey = candidate.SnapKey;
        controller.Save();
        return failed;
    }

    MonitorInfo? MonitorUnderCursor()
    {
        if (Win32.GetCursorPos(out var p) && monitors.FromPoint(p.X, p.Y) is { } m) return m;
        return monitors.Monitors.FirstOrDefault();
    }

    void OpenEditor(MonitorInfo? target)
    {
        if (editor != null) { editor.Activate(); return; }
        var monitor = (target != null ? monitors.Current(target) : null) ?? MonitorUnderCursor();
        if (monitor == null) return;
        picker?.Close();
        controller.Suspended = true;
        editor = new EditorWindow(controller, monitors, monitor);
        editor.Closed += (_, _) =>
        {
            editor = null;
            controller.Suspended = false;
        };
        editor.Show();
    }

    void OpenPicker()
    {
        if (editor != null) return;
        if (picker != null) { picker.Close(); return; }
        var monitor = MonitorUnderCursor();
        if (monitor == null) return;
        picker = new PickerWindow(controller, monitor);
        picker.Closed += (_, _) => picker = null;
        picker.Show();
    }

    void OpenSettings()
    {
        if (settingsWindow != null) { settingsWindow.Activate(); return; }
        settingsWindow = new SettingsWindow(controller.Settings.Hotkeys, ApplyHotkeys);
        settingsWindow.Closed += (_, _) => settingsWindow = null;
        settingsWindow.Show();
    }

    public void Dispose()
    {
        arrowHook.Dispose();
        dragSnap.Dispose();
        mover.RestoreAllCorners();
        hotkeys.Dispose();
        tray.Dispose();
        monitors.Dispose();
    }
}
