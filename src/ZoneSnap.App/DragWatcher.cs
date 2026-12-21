using System.Windows.Threading;
using ZoneSnap.App.Native;

namespace ZoneSnap.App;

/// <summary>Reports when the user moves (not resizes) a snappable window with the mouse.</summary>
internal sealed class DragWatcher : IDisposable
{
    const int MoveThreshold = 8;

    readonly Win32.WinEventProc callback;   // kept in a field so the delegate outlives the native hook
    readonly IntPtr hook;
    readonly DispatcherTimer timer;
    readonly DispatcherTimer restartTimeout = new() { Interval = TimeSpan.FromMilliseconds(400) };
    IntPtr window;
    Win32.POINT startCursor;
    (int W, int H) startSize;
    (int W, int H)? pendingRestart;
    bool knownMove, active, rejected, resuming;

    public DragWatcher()
    {
        callback = OnWinEvent;
        hook = Win32.SetWinEventHook(Win32.EVENT_SYSTEM_MOVESIZESTART, Win32.EVENT_SYSTEM_MOVESIZEEND, IntPtr.Zero, callback, 0, 0,
            Win32.WINEVENT_OUTOFCONTEXT | Win32.WINEVENT_SKIPOWNPROCESS);
        if (hook == IntPtr.Zero) Log.Write("SetWinEventHook failed; drag snapping is unavailable");
        timer = new DispatcherTimer(DispatcherPriority.Input) { Interval = TimeSpan.FromMilliseconds(16) };
        timer.Tick += (_, _) => Poll();
        restartTimeout.Tick += (_, _) => OnRestartTimeout();
    }

    /// <summary>The move began: the cursor has travelled far enough and the window is being moved, not resized.</summary>
    public event Action<IntPtr>? Started;
    /// <summary>Cursor position in screen pixels, about every 16 ms.</summary>
    public event Action<IntPtr, int, int>? Moved;
    /// <summary>The move finished. The flag is true when it was cancelled with Esc.</summary>
    public event Action<IntPtr, bool>? Ended;

    /// <summary>
    /// Gives the window being dragged a new size. Windows' own move loop remembers the size the window had when the
    /// drag began and re-applies it on every mouse move, so a plain resize would be undone at once. Instead the
    /// current move is cancelled, the window is resized under the cursor, and a fresh move is started with the
    /// button still held.
    /// </summary>
    public void RestartWithSize(int w, int h)
    {
        if (window == IntPtr.Zero || pendingRestart != null || resuming) return;
        pendingRestart = (w, h);
        Win32.PostMessage(window, Win32.WM_CANCELMODE, IntPtr.Zero, IntPtr.Zero);
        restartTimeout.Stop();
        restartTimeout.Start();
    }

    void OnWinEvent(IntPtr _, uint evt, IntPtr hwnd, int idObject, int idChild, uint thread, uint time)
    {
        if (idObject != 0) return;
        if (evt == Win32.EVENT_SYSTEM_MOVESIZESTART) Begin(hwnd);
        else if (hwnd == window)
        {
            if (pendingRestart != null) ContinueRestart();
            else if (!resuming) Finish();
        }
    }

    void Begin(IntPtr hwnd)
    {
        if (resuming && hwnd == window)
        {
            // The move we restarted ourselves: carry on as the same drag.
            resuming = false;
            restartTimeout.Stop();
            if (Win32.GetWindowRect(hwnd, out var r)) startSize = (r.Right - r.Left, r.Bottom - r.Top);
            return;
        }
        if (window != IntPtr.Zero) Finish();
        if (!WindowMover.IsSnappable(hwnd) && !Win32.IsZoomed(hwnd)) return;
        if (!Win32.GetCursorPos(out startCursor) || !Win32.GetWindowRect(hwnd, out var rect)) return;

        // Ask the window what is under the cursor: a caption means a move, an edge means a resize.
        int lParam = (startCursor.Y << 16) | (startCursor.X & 0xFFFF);
        knownMove = false;
        if (Win32.SendMessageTimeout(hwnd, Win32.WM_NCHITTEST, IntPtr.Zero, new IntPtr(lParam), Win32.SMTO_ABORTIFHUNG, 50, out var hit) != IntPtr.Zero)
        {
            int code = hit.ToInt32();
            if (code >= Win32.HTLEFT && code <= Win32.HTBOTTOMRIGHT) return;
            knownMove = code == Win32.HTCAPTION;
        }

        window = hwnd;
        startSize = (rect.Right - rect.Left, rect.Bottom - rect.Top);
        active = rejected = false;
        timer.Start();
    }

    /// <summary>The move loop has ended because we cancelled it: resize under the cursor and start a new move.</summary>
    void ContinueRestart()
    {
        var (w, h) = pendingRestart!.Value;
        pendingRestart = null;
        if (!Win32.IsKeyDown(Win32.VK_LBUTTON) || !Win32.GetCursorPos(out var p) || !Win32.GetWindowRect(window, out var r))
        {
            // The button was released in the meantime: this is simply the end of the drag.
            restartTimeout.Stop();
            Finish();
            return;
        }

        // Keep the cursor at the same relative spot on the title bar it was grabbed at.
        double ratio = Math.Clamp((startCursor.X - r.Left) / (double)Math.Max(1, r.Right - r.Left), 0, 1);
        int x = p.X - (int)Math.Round(ratio * w);
        int y = p.Y - (startCursor.Y - r.Top);
        if (!Win32.SetWindowPos(window, IntPtr.Zero, x, y, w, h, Win32.SWP_NOZORDER | Win32.SWP_NOACTIVATE))
            Log.Write($"could not restore the original size of window 0x{window.ToInt64():X}");

        resuming = true;
        int lParam = (p.Y << 16) | (p.X & 0xFFFF);
        Win32.PostMessage(window, Win32.WM_SYSCOMMAND, new IntPtr(Win32.SC_MOVE | Win32.HTCAPTION), new IntPtr(lParam));
    }

    void OnRestartTimeout()
    {
        restartTimeout.Stop();
        if (pendingRestart != null)
        {
            // The window ignored the cancel request: the drag simply continues at its snapped size.
            pendingRestart = null;
            Log.Write($"window 0x{window.ToInt64():X} did not end its move when asked; original size not restored");
        }
        else if (resuming)
        {
            // The new move never started; the window stays where it was put.
            resuming = false;
            Log.Write($"window 0x{window.ToInt64():X} did not restart its move after being resized");
            Finish(cancelled: true);
        }
    }

    void Poll()
    {
        if (window == IntPtr.Zero || rejected) return;
        if (!Win32.IsWindow(window)) { Finish(); return; }
        if (!Win32.GetCursorPos(out var p)) return;

        if (!active)
        {
            if (Math.Abs(p.X - startCursor.X) < MoveThreshold && Math.Abs(p.Y - startCursor.Y) < MoveThreshold) return;
            // A maximized window is restored by Windows as the drag starts; wait until that has happened.
            if (Win32.IsZoomed(window)) return;
            if (!WindowMover.IsSnappable(window)) { rejected = true; return; }
            if (!knownMove && SizeChanged()) { rejected = true; return; }
            active = true;
            Started?.Invoke(window);
        }
        Moved?.Invoke(window, p.X, p.Y);
    }

    bool SizeChanged() =>
        Win32.GetWindowRect(window, out var r) &&
        (Math.Abs(r.Right - r.Left - startSize.W) > 2 || Math.Abs(r.Bottom - r.Top - startSize.H) > 2);

    void Finish(bool? cancelled = null)
    {
        timer.Stop();
        restartTimeout.Stop();
        IntPtr hwnd = window;
        bool wasActive = active;
        window = IntPtr.Zero;
        active = resuming = false;
        pendingRestart = null;
        if (wasActive) Ended?.Invoke(hwnd, cancelled ?? Win32.IsKeyDown(Win32.VK_ESCAPE));
    }

    public void Dispose()
    {
        timer.Stop();
        restartTimeout.Stop();
        if (hook != IntPtr.Zero) Win32.UnhookWinEvent(hook);
    }
}
