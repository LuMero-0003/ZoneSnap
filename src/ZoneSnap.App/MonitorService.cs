using System.Runtime.InteropServices;
using System.Windows.Interop;
using ZoneSnap.App.Native;
using ZoneSnap.Core;

namespace ZoneSnap.App;

/// <summary>Enumerates monitors and reports when the display configuration or a work area changes.</summary>
internal sealed class MonitorService : IDisposable
{
    readonly HwndSource source;
    readonly Dictionary<string, IntPtr> handles = new();
    List<MonitorInfo> monitors = new();

    public MonitorService()
    {
        // WM_DISPLAYCHANGE is only broadcast to top-level windows, so this cannot be a message-only window.
        source = new HwndSource(new HwndSourceParameters("ZoneSnap.MonitorWatcher")
        {
            Width = 0, Height = 0, WindowStyle = unchecked((int)Win32.WS_POPUP), ExtendedWindowStyle = (int)Win32.WS_EX_TOOLWINDOW,
        });
        source.AddHook(WndProc);
        Refresh();
    }

    public IReadOnlyList<MonitorInfo> Monitors => monitors;
    public string ConfigKey { get; private set; } = "";
    public event Action? Changed;

    public void Refresh()
    {
        var list = new List<MonitorInfo>();
        handles.Clear();
        Win32.MonitorEnumProc proc = (hMonitor, _, _, _) =>
        {
            var info = new Win32.MONITORINFOEX { cbSize = Marshal.SizeOf<Win32.MONITORINFOEX>() };
            if (Win32.GetMonitorInfo(hMonitor, ref info))
            {
                list.Add(new MonitorInfo(info.szDevice, info.rcMonitor.ToPixelRect(), info.rcWork.ToPixelRect()));
                handles[info.szDevice] = hMonitor;
            }
            return true;
        };
        Win32.EnumDisplayMonitors(IntPtr.Zero, IntPtr.Zero, proc, IntPtr.Zero);
        GC.KeepAlive(proc);
        list.Sort((a, b) => a.Bounds.X != b.Bounds.X ? a.Bounds.X.CompareTo(b.Bounds.X) : a.Bounds.Y.CompareTo(b.Bounds.Y));
        monitors = list;
        ConfigKey = MonitorConfig.Key(list);
    }

    public MonitorInfo? FromPoint(int x, int y) => monitors.FirstOrDefault(m => m.Bounds.Contains(x, y));

    public MonitorInfo? FromWindow(IntPtr hwnd)
    {
        IntPtr h = Win32.MonitorFromWindow(hwnd, Win32.MONITOR_DEFAULTTONEAREST);
        foreach (var pair in handles)
            if (pair.Value == h) return monitors.FirstOrDefault(m => m.Id == pair.Key);
        return null;
    }

    public MonitorInfo? Current(MonitorInfo stale) => monitors.FirstOrDefault(m => m.Id == stale.Id);

    /// <summary>DPI scale of a monitor (1.0 = 96 dpi).</summary>
    public double ScaleOf(MonitorInfo m)
    {
        if (handles.TryGetValue(m.Id, out var h) && Win32.GetDpiForMonitor(h, 0, out uint dpiX, out _) == 0 && dpiX > 0)
            return dpiX / 96.0;
        return 1.0;
    }

    /// <summary>The closest monitor lying in the given direction that overlaps on the perpendicular axis.</summary>
    public MonitorInfo? Adjacent(MonitorInfo from, Direction dir)
    {
        MonitorInfo? best = null;
        int bestDist = int.MaxValue;
        var f = from.Bounds;
        foreach (var m in monitors)
        {
            if (m.Id == from.Id) continue;
            var b = m.Bounds;
            int dist = dir switch
            {
                Direction.Right => b.X - f.Right,
                Direction.Left => f.X - b.Right,
                Direction.Down => b.Y - f.Bottom,
                _ => f.Y - b.Bottom,
            };
            if (dist < 0) continue;
            int overlap = dir is Direction.Left or Direction.Right
                ? Math.Min(f.Bottom, b.Bottom) - Math.Max(f.Y, b.Y)
                : Math.Min(f.Right, b.Right) - Math.Max(f.X, b.X);
            if (overlap <= 0) continue;
            if (dist < bestDist) { best = m; bestDist = dist; }
        }
        return best;
    }

    IntPtr WndProc(IntPtr hwnd, int msg, IntPtr wParam, IntPtr lParam, ref bool handled)
    {
        if (msg == Win32.WM_DISPLAYCHANGE || (msg == Win32.WM_SETTINGCHANGE && wParam.ToInt64() == Win32.SPI_SETWORKAREA))
        {
            Refresh();
            Changed?.Invoke();
        }
        return IntPtr.Zero;
    }

    public void Dispose() => source.Dispose();
}
