using System.Drawing;
using System.Windows.Forms;
using ZoneSnap.Core;

namespace ZoneSnap.App;

/// <summary>The notification-area icon and its menu.</summary>
internal sealed class TrayIcon : IDisposable
{
    readonly ZoneController controller;
    readonly MonitorService monitors;
    readonly NotifyIcon icon;
    readonly ContextMenuStrip menu = new();
    readonly TrayMenuStyle style = new();
    Icon? current;

    public TrayIcon(ZoneController controller, MonitorService monitors)
    {
        this.controller = controller;
        this.monitors = monitors;
        icon = new NotifyIcon { Text = "ZoneSnap", ContextMenuStrip = menu, Visible = true };
        icon.MouseDoubleClick += (_, e) => { if (e.Button == MouseButtons.Left) EditRequested?.Invoke(null); };
        menu.Opening += (_, _) =>
        {
            BuildMenu();
            style.Apply(menu);
        };
        RefreshIcon();
    }

    /// <summary>Edit the zones of the given monitor, or of the one under the cursor when null.</summary>
    public event Action<MonitorInfo?>? EditRequested;
    public event Action? SettingsRequested, ExitRequested;

    public void ShowBalloon(string text) => icon.ShowBalloonTip(5000, "ZoneSnap", text, ToolTipIcon.Info);

    public void RefreshIcon()
    {
        var old = current;
        current = AppIcon.ForTray(SystemInformation.SmallIconSize.Width, Theme.TaskbarIsDark(), controller.Settings.Paused);
        icon.Icon = current;
        icon.Text = controller.Settings.Paused ? "ZoneSnap (일시 정지)" : "ZoneSnap";
        old?.Dispose();
    }

    void BuildMenu()
    {
        menu.Items.Clear();
        bool paused = controller.Settings.Paused;
        menu.Items.Add(new TrayMenuStyle.Header { Text = "ZoneSnap", Status = paused ? "일시 정지됨" : "활성화됨", Active = !paused });
        menu.Items.Add(new ToolStripSeparator());
        if (monitors.Monitors.Count == 1) menu.Items.Add("구역 편집", null, (_, _) => EditRequested?.Invoke(monitors.Monitors[0]));
        else
        {
            // The tray sits on the main monitor, so "the monitor under the cursor" would always be that one: ask instead.
            var edit = new ToolStripMenuItem("구역 편집");
            for (int i = 0; i < monitors.Monitors.Count; i++)
            {
                var m = monitors.Monitors[i];
                edit.DropDownItems.Add(MonitorLabel(i, m), null, (_, _) => EditRequested?.Invoke(m));
            }
            menu.Items.Add(edit);
        }

        var layouts = new ToolStripMenuItem("레이아웃");
        if (monitors.Monitors.Count == 1) AddLayoutItems(layouts, monitors.Monitors[0]);
        else
        {
            for (int i = 0; i < monitors.Monitors.Count; i++)
            {
                var m = monitors.Monitors[i];
                var perMonitor = new ToolStripMenuItem(MonitorLabel(i, m));
                AddLayoutItems(perMonitor, m);
                layouts.DropDownItems.Add(perMonitor);
            }
        }
        menu.Items.Add(layouts);
        menu.Items.Add(new ToolStripSeparator());

        menu.Items.Add(new ToolStripMenuItem("일시 정지", null, (_, _) =>
        {
            controller.Settings.Paused = !controller.Settings.Paused;
            controller.Save();
            RefreshIcon();
        }) { Checked = controller.Settings.Paused });
        menu.Items.Add("설정…", null, (_, _) => SettingsRequested?.Invoke());
        menu.Items.Add(new ToolStripMenuItem("Windows 시작 시 실행", null, (_, _) => Autostart.Set(!Autostart.IsEnabled())) { Checked = Autostart.IsEnabled() });
        menu.Items.Add(new ToolStripSeparator());
        menu.Items.Add("종료", null, (_, _) => ExitRequested?.Invoke());
    }

    static string MonitorLabel(int index, MonitorInfo m) => $"모니터 {index + 1} ({m.Bounds.W}×{m.Bounds.H})";

    void AddLayoutItems(ToolStripMenuItem parent, MonitorInfo monitor)
    {
        string active = controller.LayoutFor(monitor).Id;
        foreach (var layout in controller.Settings.Layouts)
        {
            string id = layout.Id;
            parent.DropDownItems.Add(new ToolStripMenuItem(layout.Name, null, (_, _) => controller.SetLayout(monitor, id)) { Checked = id == active });
        }
    }

    public void Dispose()
    {
        icon.Visible = false;
        icon.Dispose();
        menu.Dispose();
        style.Dispose();
        current?.Dispose();
    }
}
