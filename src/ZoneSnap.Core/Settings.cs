namespace ZoneSnap.Core;

/// <param name="Id">Display device name, e.g. \\.\DISPLAY1.</param>
public sealed record MonitorInfo(string Id, PixelRect Bounds, PixelRect WorkArea);

public static class MonitorConfig
{
    /// <summary>Identifies a set of connected monitors with their resolution and position.</summary>
    public static string Key(IEnumerable<MonitorInfo> monitors) =>
        string.Join("|", monitors.OrderBy(m => m.Id, StringComparer.Ordinal)
            .Select(m => $"{m.Id}:{m.Bounds.W}x{m.Bounds.H}@{m.Bounds.X},{m.Bounds.Y}"));
}

public sealed class HotkeySettings
{
    public string Editor { get; set; } = "Ctrl+Alt+E";
    public string Picker { get; set; } = "Ctrl+Alt+L";
    public string ZoneNumberModifiers { get; set; } = "Ctrl+Alt";
    public bool OverrideWinArrows { get; set; } = true;
    /// <summary>Held while dragging to snap into zones: Alt, Ctrl, Shift or Win. "None" snaps on every drag.</summary>
    public string SnapKey { get; set; } = "Alt";
}

public sealed class Settings
{
    public int Version { get; set; } = 1;
    public List<Layout> Layouts { get; set; } = new();
    /// <summary>Monitor configuration key → monitor id → layout id.</summary>
    public Dictionary<string, Dictionary<string, string>> Assignments { get; set; } = new();
    public HotkeySettings Hotkeys { get; set; } = new();
    public bool Paused { get; set; }
    /// <summary>Set once the Start menu shortcut has been made, so deleting it by hand is respected.</summary>
    public bool StartMenuShortcutCreated { get; set; }

    public static Settings CreateDefault() =>
        new() { Layouts = BuiltInLayouts.All.Select(l => l.Clone()).ToList() };

    /// <summary>The layout assigned to a monitor; the first layout when nothing is assigned or the assigned one no longer exists.</summary>
    public Layout LayoutFor(string configKey, string monitorId)
    {
        if (Assignments.TryGetValue(configKey, out var perMonitor) && perMonitor.TryGetValue(monitorId, out var id))
        {
            var found = Layouts.FirstOrDefault(l => l.Id == id);
            if (found != null) return found;
        }
        return Layouts[0];
    }

    public void Assign(string configKey, string monitorId, string layoutId)
    {
        if (!Assignments.TryGetValue(configKey, out var perMonitor))
            Assignments[configKey] = perMonitor = new Dictionary<string, string>();
        perMonitor[monitorId] = layoutId;
    }
}
