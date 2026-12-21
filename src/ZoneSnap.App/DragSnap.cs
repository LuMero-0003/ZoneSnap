using ZoneSnap.App.Native;
using ZoneSnap.Core;

namespace ZoneSnap.App;

/// <summary>Turns drag events into overlay updates and, on drop, a snap.</summary>
internal sealed class DragSnap : IDisposable
{
    const double HitTolerancePx = 20;

    readonly ZoneController controller;
    readonly MonitorService monitors;
    readonly WindowMover mover;
    readonly DragWatcher watcher = new();
    readonly List<OverlayWindow> overlays = new();
    OverlayWindow? current;
    IReadOnlyList<int> hit = Array.Empty<int>();

    public DragSnap(ZoneController controller, MonitorService monitors, WindowMover mover)
    {
        this.controller = controller;
        this.monitors = monitors;
        this.mover = mover;
        watcher.Started += OnStarted;
        watcher.Moved += OnMoved;
        watcher.Ended += OnEnded;
        monitors.Changed += RebuildOverlays;
        RebuildOverlays();
    }

    bool Off => controller.Suspended || controller.Settings.Paused;
    /// <summary>Without the snap key the drag is left entirely to Windows.</summary>
    bool Bypassed => Off || !HotkeyService.IsSnapKeyDown(controller.Settings.Hotkeys.SnapKey);

    void RebuildOverlays()
    {
        Clear();
        foreach (var o in overlays) o.Close();
        overlays.Clear();
        foreach (var m in monitors.Monitors) overlays.Add(new OverlayWindow(m));
    }

    void OnStarted(IntPtr hwnd)
    {
        mover.RestoreCorners(hwnd);
        // The window was snapped earlier: dragging it out gives it back its own size.
        // This does not wait for the snap key, which is usually pressed only after the drag is under way.
        if (Off || !mover.TryGetOriginalSize(hwnd, out int w, out int h)) return;
        mover.Forget(hwnd);
        watcher.RestartWithSize(w, h);
    }

    void OnMoved(IntPtr hwnd, int x, int y)
    {
        if (Bypassed) { Clear(); return; }
        var overlay = overlays.FirstOrDefault(o => o.Monitor.Bounds.Contains(x, y));
        if (overlay == null) { Clear(); return; }

        var zones = controller.LayoutFor(overlay.Monitor).Zones;
        if (overlay != current || !overlay.IsShown)
        {
            current?.HideZones();
            current = overlay;
            overlay.ShowZones(zones, hwnd);
        }

        var area = overlay.Monitor.WorkArea;
        double tol = HitTolerancePx * monitors.ScaleOf(overlay.Monitor);
        hit = ZoneQuery.HitTest(zones, (x - area.X) / (double)area.W, (y - area.Y) / (double)area.H, tol / area.W, tol / area.H);
        overlay.Highlight(hit);
    }

    void OnEnded(IntPtr hwnd, bool cancelled)
    {
        var overlay = current;
        var zonesHit = hit;
        Clear();
        if (cancelled || Bypassed || overlay == null || zonesHit.Count == 0) return;

        // The monitor may have been disconnected mid-drag.
        var monitor = monitors.Current(overlay.Monitor);
        if (monitor == null) return;
        var zones = controller.LayoutFor(monitor).Zones;
        if (zonesHit.Any(i => i >= zones.Count)) return;
        mover.Snap(hwnd, ZoneQuery.Union(zones, zonesHit).ToPixels(monitor.WorkArea));
    }

    void Clear()
    {
        current?.HideZones();
        current = null;
        hit = Array.Empty<int>();
    }

    public void Dispose()
    {
        watcher.Dispose();
        foreach (var o in overlays) o.Close();
    }
}
