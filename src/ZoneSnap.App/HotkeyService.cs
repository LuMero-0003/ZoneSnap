using System.Windows.Input;
using System.Windows.Interop;
using ZoneSnap.App.Native;

namespace ZoneSnap.App;

/// <summary>Global hotkeys through RegisterHotKey.</summary>
internal sealed class HotkeyService : IDisposable
{
    static readonly IntPtr HwndMessage = new(-3);
    readonly HwndSource source;
    readonly Dictionary<int, Action> handlers = new();
    int nextId = 1;

    public HotkeyService()
    {
        source = new HwndSource(new HwndSourceParameters("ZoneSnap.Hotkeys") { ParentWindow = HwndMessage });
        source.AddHook(WndProc);
    }

    /// <summary>Parses text such as "Ctrl+Alt+E" or "Ctrl+Shift+F1".</summary>
    public static bool TryParse(string? text, out uint modifiers, out uint vk)
    {
        modifiers = vk = 0;
        if (string.IsNullOrWhiteSpace(text)) return false;
        var parts = text.Split('+', StringSplitOptions.RemoveEmptyEntries | StringSplitOptions.TrimEntries);
        if (parts.Length < 2 || !TryParseModifiers(string.Join("+", parts[..^1]), out modifiers)) return false;

        string keyName = parts[^1];
        if (keyName.Length == 1 && char.IsDigit(keyName[0])) keyName = "D" + keyName;
        if (!Enum.TryParse(keyName, ignoreCase: true, out Key key) || key == Key.None) return false;
        vk = (uint)KeyInterop.VirtualKeyFromKey(key);
        return vk != 0;
    }

    /// <summary>Parses a non-empty modifier list such as "Ctrl+Alt".</summary>
    public static bool TryParseModifiers(string? text, out uint modifiers)
    {
        modifiers = 0;
        if (string.IsNullOrWhiteSpace(text)) return false;
        foreach (var part in text.Split('+', StringSplitOptions.RemoveEmptyEntries | StringSplitOptions.TrimEntries))
        {
            uint m = part.ToLowerInvariant() switch
            {
                "ctrl" => Win32.MOD_CONTROL, "alt" => Win32.MOD_ALT, "shift" => Win32.MOD_SHIFT, "win" => Win32.MOD_WIN, _ => 0,
            };
            if (m == 0) return false;
            modifiers |= m;
        }
        return true;
    }

    public static string FormatModifiers(ModifierKeys m)
    {
        var parts = new List<string>();
        if (m.HasFlag(ModifierKeys.Control)) parts.Add("Ctrl");
        if (m.HasFlag(ModifierKeys.Alt)) parts.Add("Alt");
        if (m.HasFlag(ModifierKeys.Shift)) parts.Add("Shift");
        if (m.HasFlag(ModifierKeys.Windows)) parts.Add("Win");
        return string.Join("+", parts);
    }

    public static string Format(ModifierKeys m, Key key)
    {
        string name = key is >= Key.D0 and <= Key.D9 ? ((int)(key - Key.D0)).ToString() : key.ToString();
        return FormatModifiers(m) + "+" + name;
    }

    /// <summary>Whether the key that switches drag snapping on is held. With no key configured, snapping is always on.</summary>
    public static bool IsSnapKeyDown(string? name) => name?.ToLowerInvariant() switch
    {
        "alt" => Win32.IsKeyDown(Win32.VK_MENU),
        "ctrl" => Win32.IsKeyDown(Win32.VK_CONTROL),
        "shift" => Win32.IsKeyDown(Win32.VK_SHIFT),
        "win" => Win32.IsKeyDown(Win32.VK_LWIN) || Win32.IsKeyDown(Win32.VK_RWIN),
        _ => true,
    };

    /// <summary>Returns false when the text cannot be parsed or another program already owns the hotkey.</summary>
    public bool Register(string hotkey, Action handler) =>
        TryParse(hotkey, out uint modifiers, out uint vk) && Register(modifiers, vk, handler);

    public bool Register(uint modifiers, uint vk, Action handler)
    {
        int id = nextId++;
        if (!Win32.RegisterHotKey(source.Handle, id, modifiers | Win32.MOD_NOREPEAT, vk)) return false;
        handlers[id] = handler;
        return true;
    }

    public void UnregisterAll()
    {
        foreach (int id in handlers.Keys) Win32.UnregisterHotKey(source.Handle, id);
        handlers.Clear();
    }

    IntPtr WndProc(IntPtr hwnd, int msg, IntPtr wParam, IntPtr lParam, ref bool handled)
    {
        if (msg == Win32.WM_HOTKEY && handlers.TryGetValue(wParam.ToInt32(), out var handler))
        {
            handled = true;
            handler();
        }
        return IntPtr.Zero;
    }

    public void Dispose()
    {
        UnregisterAll();
        source.Dispose();
    }
}
