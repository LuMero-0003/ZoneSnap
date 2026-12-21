using System.Runtime.InteropServices;
using System.Windows.Threading;
using ZoneSnap.App.Native;
using ZoneSnap.Core;

namespace ZoneSnap.App;

/// <summary>Intercepts Win+Arrow, which RegisterHotKey cannot claim. The callback only decides and returns; the work runs later on the dispatcher.</summary>
internal sealed class WinArrowHook : IDisposable
{
    readonly Win32.LowLevelKeyboardProc callback;   // kept in a field so the delegate outlives the native hook
    readonly Func<bool> shouldHandle;
    readonly Action<Direction> onArrow;
    readonly Dispatcher dispatcher = Dispatcher.CurrentDispatcher;
    IntPtr hook;

    /// <param name="shouldHandle">Asked on every Win+Arrow; when false the key goes to Windows untouched.</param>
    public WinArrowHook(Func<bool> shouldHandle, Action<Direction> onArrow)
    {
        this.shouldHandle = shouldHandle;
        this.onArrow = onArrow;
        callback = HookProc;
    }

    public bool Enabled
    {
        get => hook != IntPtr.Zero;
        set
        {
            if (value == Enabled) return;
            if (value)
            {
                hook = Win32.SetWindowsHookEx(Win32.WH_KEYBOARD_LL, callback, Win32.GetModuleHandle(null), 0);
                if (hook == IntPtr.Zero) Log.Write($"SetWindowsHookEx failed (error {Marshal.GetLastWin32Error()}); Win+Arrow is left to Windows");
            }
            else
            {
                Win32.UnhookWindowsHookEx(hook);
                hook = IntPtr.Zero;
            }
        }
    }

    IntPtr HookProc(int code, IntPtr wParam, IntPtr lParam)
    {
        if (code >= 0 && (wParam == Win32.WM_KEYDOWN || wParam == Win32.WM_SYSKEYDOWN))
        {
            int vk = Marshal.ReadInt32(lParam);
            Direction? dir = vk switch
            {
                Win32.VK_LEFT => Direction.Left, Win32.VK_RIGHT => Direction.Right,
                Win32.VK_UP => Direction.Up, Win32.VK_DOWN => Direction.Down, _ => null,
            };
            if (dir != null
                && (Win32.IsKeyDown(Win32.VK_LWIN) || Win32.IsKeyDown(Win32.VK_RWIN))
                && !Win32.IsKeyDown(Win32.VK_CONTROL) && !Win32.IsKeyDown(Win32.VK_MENU) && !Win32.IsKeyDown(Win32.VK_SHIFT)
                && shouldHandle())
            {
                // Without another key event between Win down and Win up, releasing Win would open the Start menu.
                var dummy = new[]
                {
                    new Win32.INPUT { type = Win32.INPUT_KEYBOARD, ki = new Win32.KEYBDINPUT { wVk = 0xFF } },
                    new Win32.INPUT { type = Win32.INPUT_KEYBOARD, ki = new Win32.KEYBDINPUT { wVk = 0xFF, dwFlags = Win32.KEYEVENTF_KEYUP } },
                };
                Win32.SendInput((uint)dummy.Length, dummy, Marshal.SizeOf<Win32.INPUT>());
                dispatcher.BeginInvoke(() => onArrow(dir.Value));
                return new IntPtr(1);
            }
        }
        return Win32.CallNextHookEx(hook, code, wParam, lParam);
    }

    public void Dispose() => Enabled = false;
}
