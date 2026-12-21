using System.IO;
using ZoneSnap.App.Native;
using ZoneSnap.Core;

namespace ZoneSnap.App;

/// <summary>Owns the settings and answers "which layout is on this monitor"; carries out the keyboard commands.</summary>
internal sealed class ZoneController
{
    // Loose enough to cover the border Snap pushes outside the zone, even at high DPI.
    const int SnappedTolerancePx = 8;

    readonly string settingsPath;
    readonly MonitorService monitors;
    readonly WindowMover mover;

    public ZoneController(Settings settings, string settingsPath, MonitorService monitors, WindowMover mover)
    {
        Settings = settings;
        this.settingsPath = settingsPath;
        this.monitors = monitors;
        this.mover = mover;
    }

    public Settings Settings { get; }
    /// <summary>Set while the editor is open: drag snapping and keyboard commands stand down.</summary>
    public bool Suspended { get; set; }
    public event Action? LayoutsChanged;
    /// <summary>A message the user should see (shown as a tray balloon).</summary>
    public event Action<string>? Notify;

    public Layout LayoutFor(MonitorInfo m) => Settings.LayoutFor(monitors.ConfigKey, m.Id);

    public void SetLayout(MonitorInfo m, string layoutId)
    {
        Settings.Assign(monitors.ConfigKey, m.Id, layoutId);
        Save();
        LayoutsChanged?.Invoke();
    }

    public void RaiseLayoutsChanged() => LayoutsChanged?.Invoke();

    public void Save()
    {
        try
        {
            SettingsStore.Save(settingsPath, Settings);
        }
        catch (Exception ex) when (ex is IOException or UnauthorizedAccessException)
        {
            Log.Error("saving settings", ex);
            Notify?.Invoke("설정을 저장하지 못했습니다: " + ex.Message);
        }
    }

    /// <summary>True when the foreground window is one the keyboard commands can act on.</summary>
    public bool CanMoveActiveWindow() => !Suspended && !Settings.Paused && WindowMover.IsSnappable(Win32.GetForegroundWindow());

    public void SendActiveWindowToZone(int zoneIndex)
    {
        if (!TryGetActive(out var hwnd, out var monitor)) return;
        var zones = LayoutFor(monitor).Zones;
        if (zoneIndex < 0 || zoneIndex >= zones.Count) return;
        mover.Snap(hwnd, zones[zoneIndex].ToPixels(monitor.WorkArea));
    }

    public void MoveActiveWindow(Direction dir)
    {
        if (!TryGetActive(out var hwnd, out var monitor)) return;
        var zones = LayoutFor(monitor).Zones;
        var visible = mover.VisibleRect(hwnd);
        int current = ZoneQuery.Nearest(zones, RectD.FromPixels(visible, monitor.WorkArea));
        if (current < 0) return;

        // A window that is not sitting in a zone yet is first put into the nearest one.
        var currentRect = zones[current].ToPixels(monitor.WorkArea);
        if (!Close(visible, currentRect)) { mover.Snap(hwnd, currentRect); return; }

        if (ZoneQuery.Neighbor(zones, current, dir) is int next)
        {
            mover.Snap(hwnd, zones[next].ToPixels(monitor.WorkArea));
            return;
        }

        var adjacent = monitors.Adjacent(monitor, dir);
        if (adjacent == null) return;
        var adjacentZones = LayoutFor(adjacent).Zones;
        double along = dir is Direction.Left or Direction.Right ? zones[current].CenterY : zones[current].CenterX;
        int entry = ZoneQuery.EntryZone(adjacentZones, dir, along);
        if (entry >= 0) mover.Snap(hwnd, adjacentZones[entry].ToPixels(adjacent.WorkArea));
    }

    bool TryGetActive(out IntPtr hwnd, out MonitorInfo monitor)
    {
        hwnd = Win32.GetForegroundWindow();
        monitor = null!;
        if (Suspended || Settings.Paused || !WindowMover.IsSnappable(hwnd)) return false;
        var found = monitors.FromWindow(hwnd);
        if (found == null) return false;
        monitor = found;
        return true;
    }

    static bool Close(PixelRect a, PixelRect b) =>
        Math.Abs(a.X - b.X) <= SnappedTolerancePx && Math.Abs(a.Y - b.Y) <= SnappedTolerancePx &&
        Math.Abs(a.Right - b.Right) <= SnappedTolerancePx && Math.Abs(a.Bottom - b.Bottom) <= SnappedTolerancePx;
}
