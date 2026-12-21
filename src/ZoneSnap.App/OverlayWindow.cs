using System.Windows;
using System.Windows.Interop;
using System.Windows.Media;
using ZoneSnap.App.Native;
using ZoneSnap.Core;

namespace ZoneSnap.App;

/// <summary>Click-through window covering one monitor's work area that shows its zones while a window is dragged.</summary>
internal sealed class OverlayWindow : Window
{
    readonly ZoneVisual visual = new();
    IntPtr handle;

    public OverlayWindow(MonitorInfo monitor)
    {
        Monitor = monitor;
        WindowStyle = WindowStyle.None;
        AllowsTransparency = true;
        Background = Brushes.Transparent;
        ShowInTaskbar = false;
        ShowActivated = false;
        ResizeMode = ResizeMode.NoResize;
        Focusable = false;
        IsHitTestVisible = false;
        WindowStartupLocation = WindowStartupLocation.Manual;
        Content = visual;

        // Create the native window now, hidden, so the first drag does not pay for it.
        handle = new WindowInteropHelper(this).EnsureHandle();
        long ex = Win32.ExStyle(handle) | Win32.WS_EX_TRANSPARENT | Win32.WS_EX_NOACTIVATE | Win32.WS_EX_TOOLWINDOW;
        Win32.SetWindowLongPtr(handle, Win32.GWL_EXSTYLE, new IntPtr(ex));
    }

    public MonitorInfo Monitor { get; }
    public bool IsShown { get; private set; }

    /// <summary>Shows the zones just beneath <paramref name="below"/> in z-order so the dragged window stays on top.</summary>
    public void ShowZones(IReadOnlyList<RectD> zones, IntPtr below)
    {
        visual.SetZones(zones);
        var a = Monitor.WorkArea;
        // Positioned in physical pixels; WPF's own Left/Top are in DIPs of whichever monitor the window was last on.
        // WPF only renders a window it has shown itself, so it must be Show(), not a bare ShowWindow.
        if (!IsVisible) Show();
        Win32.SetWindowPos(handle, below, a.X, a.Y, a.W, a.H, Win32.SWP_NOACTIVATE);
        // Again: arriving on a monitor with another DPI makes WPF resize the window after the first call.
        Win32.SetWindowPos(handle, below, a.X, a.Y, a.W, a.H, Win32.SWP_NOACTIVATE);
        IsShown = true;
    }

    public void Highlight(IReadOnlyList<int> indices) => visual.SetHighlight(indices);

    public void HideZones()
    {
        if (!IsShown) return;
        Hide();
        IsShown = false;
    }
}
