using System.Runtime.InteropServices;
using ZoneSnap.App.Native;
using ZoneSnap.Core;

namespace ZoneSnap.App;

/// <summary>Decides which windows may be snapped, places them, and remembers their pre-snap size.</summary>
internal sealed class WindowMover
{
    static readonly uint OwnPid = (uint)Environment.ProcessId;
    readonly Dictionary<IntPtr, (int W, int H)> originalSizes = new();
    readonly HashSet<IntPtr> squared = new();

    public static bool IsSnappable(IntPtr hwnd)
    {
        if (hwnd == IntPtr.Zero || !Win32.IsWindowVisible(hwnd) || Win32.IsIconic(hwnd)) return false;
        if (Win32.GetAncestor(hwnd, Win32.GA_ROOT) != hwnd) return false;
        long style = Win32.Style(hwnd), ex = Win32.ExStyle(hwnd);
        if ((style & Win32.WS_CHILD) != 0 || (style & Win32.WS_THICKFRAME) == 0 || (ex & Win32.WS_EX_TOOLWINDOW) != 0) return false;
        if (Win32.DwmGetWindowAttribute(hwnd, Win32.DWMWA_CLOAKED, out int cloaked, sizeof(int)) == 0 && cloaked != 0) return false;
        Win32.GetWindowThreadProcessId(hwnd, out uint pid);
        if (pid == OwnPid) return false;
        return !IsFullScreen(hwnd, style);
    }

    static bool IsFullScreen(IntPtr hwnd, long style)
    {
        if ((style & Win32.WS_CAPTION) == Win32.WS_CAPTION) return false;
        IntPtr monitor = Win32.MonitorFromWindow(hwnd, Win32.MONITOR_DEFAULTTONULL);
        if (monitor == IntPtr.Zero || !Win32.GetWindowRect(hwnd, out var rect)) return false;
        var info = new Win32.MONITORINFOEX { cbSize = Marshal.SizeOf<Win32.MONITORINFOEX>() };
        if (!Win32.GetMonitorInfo(monitor, ref info)) return false;
        return rect.ToPixelRect() == info.rcMonitor.ToPixelRect();
    }

    /// <summary>The rectangle the user sees (without the invisible resize borders).</summary>
    public PixelRect VisibleRect(IntPtr hwnd)
    {
        if (Win32.DwmGetWindowAttribute(hwnd, Win32.DWMWA_EXTENDED_FRAME_BOUNDS, out Win32.RECT frame, Marshal.SizeOf<Win32.RECT>()) == 0)
            return frame.ToPixelRect();
        return Win32.GetWindowRect(hwnd, out var rect) ? rect.ToPixelRect() : default;
    }

    /// <summary>Places the window so its visible frame fills <paramref name="target"/>. Returns false (and logs) when the window refuses.</summary>
    public bool Snap(IntPtr hwnd, PixelRect target)
    {
        Prune();
        if (Win32.IsZoomed(hwnd)) Win32.ShowWindow(hwnd, Win32.SW_RESTORE);
        if (!Win32.GetWindowRect(hwnd, out var before)) return Fail(hwnd, "GetWindowRect");
        originalSizes.TryAdd(hwnd, (before.Right - before.Left, before.Bottom - before.Top));

        // Windows 11 draws a thin translucent border just inside the frame of a window that is not maximized or
        // snapped by Windows itself; the desktop shows through it. Push that border outside the zone so the
        // window's content, not the border, is flush with the zone and the screen edge.
        int border = BorderThickness(hwnd);
        target = new PixelRect(target.X - border, target.Y - border, target.W + border * 2, target.H + border * 2);

        // Twice: crossing to a monitor with a different DPI changes the invisible border sizes after the first move.
        for (int pass = 0; pass < 2; pass++)
        {
            if (!Win32.GetWindowRect(hwnd, out var rect)) return Fail(hwnd, "GetWindowRect");
            var frame = VisibleRect(hwnd);
            int left = frame.X - rect.Left, top = frame.Y - rect.Top;
            int right = rect.Right - frame.Right, bottom = rect.Bottom - frame.Bottom;
            if (!Win32.SetWindowPos(hwnd, IntPtr.Zero, target.X - left, target.Y - top, target.W + left + right, target.H + top + bottom,
                    Win32.SWP_NOZORDER | Win32.SWP_NOACTIVATE))
            {
                originalSizes.Remove(hwnd);
                return Fail(hwnd, "SetWindowPos");
            }
            if (VisibleRect(hwnd) == target) break;
        }

        // Windows squares the corners of windows it snaps itself; a window that was merely resized keeps rounded
        // corners, which leaves the desktop showing at the four corners of the zone. Ask DWM for square corners
        // while the window sits in a zone (Windows 11; the call fails harmlessly on Windows 10, which has none).
        if (SetCorners(hwnd, Win32.DWMWCP_DONOTROUND)) squared.Add(hwnd);
        return true;
    }

    /// <summary>Gives a window its normal corners back once it leaves its zone.</summary>
    public void RestoreCorners(IntPtr hwnd)
    {
        if (squared.Remove(hwnd)) SetCorners(hwnd, Win32.DWMWCP_DEFAULT);
    }

    /// <summary>Called on exit so no window keeps square corners after ZoneSnap is gone.</summary>
    public void RestoreAllCorners()
    {
        foreach (var hwnd in squared) SetCorners(hwnd, Win32.DWMWCP_DEFAULT);
        squared.Clear();
    }

    static bool SetCorners(IntPtr hwnd, int preference) =>
        Win32.DwmSetWindowAttribute(hwnd, Win32.DWMWA_WINDOW_CORNER_PREFERENCE, ref preference, sizeof(int)) == 0;

    /// <summary>
    /// Width in pixels of the translucent border inside the window's visible frame. DWM reports a nominal value, but
    /// some programs (Discord, for one) leave a wider strip undrawn, so the distance from the frame to the client
    /// area on the left, right and bottom is measured too and the largest value wins.
    /// </summary>
    int BorderThickness(IntPtr hwnd)
    {
        const int Max = 8;   // anything larger is not a border but real non-client area such as a side panel
        int border = Win32.DwmGetWindowAttribute(hwnd, Win32.DWMWA_VISIBLE_FRAME_BORDER_THICKNESS, out int px, sizeof(int)) == 0 && px is > 0 and <= Max ? px : 0;

        var origin = new Win32.POINT();
        if (Win32.GetClientRect(hwnd, out var client) && Win32.ClientToScreen(hwnd, ref origin))
        {
            var frame = VisibleRect(hwnd);
            foreach (int inset in new[] { origin.X - frame.X, frame.Right - (origin.X + client.Right), frame.Bottom - (origin.Y + client.Bottom) })
                if (inset > border && inset <= Max) border = inset;
        }
        return border;
    }

    public bool TryGetOriginalSize(IntPtr hwnd, out int w, out int h)
    {
        bool found = originalSizes.TryGetValue(hwnd, out var size);
        (w, h) = size;
        return found;
    }

    public void Forget(IntPtr hwnd) => originalSizes.Remove(hwnd);

    void Prune()
    {
        foreach (var dead in originalSizes.Keys.Where(h => !Win32.IsWindow(h)).ToList()) originalSizes.Remove(dead);
        squared.RemoveWhere(h => !Win32.IsWindow(h));
    }

    static bool Fail(IntPtr hwnd, string call)
    {
        Log.Write($"{call} failed for window 0x{hwnd.ToInt64():X} (error {Marshal.GetLastWin32Error()}); the window may belong to an elevated process");
        return false;
    }
}
