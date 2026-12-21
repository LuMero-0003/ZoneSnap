using System.Drawing;
using System.Drawing.Drawing2D;
using System.Windows.Forms;
using ZoneSnap.App.Native;

namespace ZoneSnap.App;

/// <summary>
/// Gives the tray menu the look of the rest of the app: themed surface, rounded hover rows, accent check marks.
/// Sizes are in 96-DPI pixels and scaled to the menu's monitor each time it opens.
/// </summary>
internal sealed class TrayMenuStyle : ToolStripRenderer, IDisposable
{
    const int ItemHeight = 34, HeaderHeight = 38, SeparatorHeight = 9, SidePadding = 12;
    /// <summary>Where labels begin: after the check column in a menu that shows a check, otherwise near the edge.</summary>
    const int LabelAfterCheck = 40, LabelPlain = 16;
    const int ArrowSpace = 28;
    /// <summary>The whole menu is drawn at three quarters of the design size.</summary>
    const float Compact = 0.75f;
    const string CheckGlyph = "\uE73E", ChevronGlyph = "\uE76C";
    const TextFormatFlags TextFlags = TextFormatFlags.SingleLine | TextFormatFlags.VerticalCenter | TextFormatFlags.NoPrefix | TextFormatFlags.NoPadding;

    float scale = 1;
    Font? text, headerName, headerStatus, checkFont, chevronFont;

    /// <summary>The status row at the top of the main menu: not clickable, not selectable.</summary>
    public sealed class Header : ToolStripLabel
    {
        public string Status = "";
        public bool Active;
    }

    /// <summary>Applies the style to a menu and all its submenus. Call after the items have been (re)built.</summary>
    public void Apply(ContextMenuStrip menu)
    {
        if (SystemInformation.HighContrast)
        {
            // High contrast has its own colours and selection drawing; leave the menu to Windows.
            menu.RenderMode = ToolStripRenderMode.System;
            return;
        }

        scale = menu.DeviceDpi / 96f * Compact;
        DisposeFonts();
        string family = FirstInstalled("Segoe UI Variable Text", "Segoe UI");
        string glyphs = FirstInstalled("Segoe Fluent Icons", "Segoe MDL2 Assets");
        text = new Font(family, Px(14), FontStyle.Regular, GraphicsUnit.Pixel);
        headerName = new Font(family, Px(14), FontStyle.Bold, GraphicsUnit.Pixel);
        headerStatus = new Font(family, Px(12), FontStyle.Regular, GraphicsUnit.Pixel);
        checkFont = new Font(glyphs, Px(14), FontStyle.Regular, GraphicsUnit.Pixel);
        chevronFont = new Font(glyphs, Px(12), FontStyle.Regular, GraphicsUnit.Pixel);
        menu.DropShadowEnabled = true;
        Layout(menu);
    }

    void Layout(ToolStripDropDownMenu menu)
    {
        menu.Renderer = this;
        menu.ShowImageMargin = false;
        menu.ShowCheckMargin = false;
        menu.Padding = new Padding(0, Px(4), 0, Px(4));
        menu.BackColor = Ui(Theme.Surface);
        menu.Opened -= OnOpened;
        menu.Opened += OnOpened;

        int labelStart = menu.Items.OfType<ToolStripMenuItem>().Any(i => i.Checked) ? LabelAfterCheck : LabelPlain;
        menu.Tag = labelStart;

        // As wide as the widest row needs, no wider.
        int width = 0;
        foreach (ToolStripItem item in menu.Items)
        {
            if (item is Header h)
            {
                width = Math.Max(width, Px(16) + TextRenderer.MeasureText(h.Text, headerName).Width + Px(36)
                    + TextRenderer.MeasureText(h.Status, headerStatus).Width + Px(SidePadding));
            }
            else if (item is ToolStripMenuItem m)
            {
                int tail = m.HasDropDownItems ? Px(ArrowSpace) : Px(SidePadding);
                width = Math.Max(width, Px(labelStart) + TextRenderer.MeasureText(m.Text, text).Width + tail);
            }
        }

        foreach (ToolStripItem item in menu.Items)
        {
            item.AutoSize = false;
            item.Margin = Padding.Empty;
            item.Size = new Size(width, Px(item is Header ? HeaderHeight : item is ToolStripSeparator ? SeparatorHeight : ItemHeight));
            if (item is ToolStripMenuItem { HasDropDownItems: true } parent && parent.DropDown is ToolStripDropDownMenu sub)
            {
                Layout(sub);
                parent.DropDownOpening += PlaceSubmenu;
            }
        }

        // Left to itself the menu reserves extra room beside the items for image and arrow columns that are
        // drawn here inside the rows; pin its width to the rows and keep the height WinForms works out.
        menu.AutoSize = true;
        int height = menu.GetPreferredSize(Size.Empty).Height;
        menu.AutoSize = false;
        menu.Size = new Size(width, height);
    }

    /// <summary>The whole row an item sits in, in the item's own coordinates (a label is laid out slightly indented).</summary>
    static Rectangle Row(ToolStripItem item) => new(-item.Bounds.X, 0, item.Owner?.Width ?? item.Width, item.Height);

    /// <summary>
    /// Opens a submenu beside its parent menu: to the right when it fits on the screen, otherwise to the left.
    /// Left alone, WinForms slides a submenu that does not fit back over its parent.
    /// </summary>
    static void PlaceSubmenu(object? sender, EventArgs e)
    {
        if (sender is not ToolStripMenuItem { Owner: { } owner } parent || parent.DropDownItems.Count == 0) return;
        int needed = parent.DropDown.Width;
        var screen = Screen.FromControl(owner).WorkingArea;
        parent.DropDownDirection = owner.Bounds.Right + needed <= screen.Right ? ToolStripDropDownDirection.Right : ToolStripDropDownDirection.Left;
    }

    /// <summary>Asks Windows 11 to round the popup and tint its border; Windows 10 ignores both.</summary>
    static void OnOpened(object? sender, EventArgs e)
    {
        if (sender is not ToolStripDropDown menu) return;
        int round = Win32.DWMWCP_ROUND;
        Win32.DwmSetWindowAttribute(menu.Handle, Win32.DWMWA_WINDOW_CORNER_PREFERENCE, ref round, sizeof(int));
        var border = Theme.Border;
        int colorRef = border.R | border.G << 8 | border.B << 16;
        Win32.DwmSetWindowAttribute(menu.Handle, Win32.DWMWA_BORDER_COLOR, ref colorRef, sizeof(int));
    }

    protected override void OnRenderToolStripBackground(ToolStripRenderEventArgs e)
    {
        using var brush = new SolidBrush(Ui(Theme.Surface));
        e.Graphics.FillRectangle(brush, e.AffectedBounds);
    }

    protected override void OnRenderToolStripBorder(ToolStripRenderEventArgs e) { }   // the rounded border comes from DWM

    protected override void OnRenderImageMargin(ToolStripRenderEventArgs e) { }

    protected override void OnRenderItemCheck(ToolStripItemImageRenderEventArgs e) { }   // drawn with the text, see below

    protected override void OnRenderArrow(ToolStripArrowRenderEventArgs e) { }

    protected override void OnRenderSeparator(ToolStripSeparatorRenderEventArgs e)
    {
        using var brush = new SolidBrush(Ui(Theme.Border));
        var row = Row(e.Item);
        e.Graphics.FillRectangle(brush, row.X + Px(SidePadding), row.Height / 2, row.Width - Px(SidePadding) * 2, 1);
    }

    protected override void OnRenderMenuItemBackground(ToolStripItemRenderEventArgs e)
    {
        if (e.Item is not ToolStripMenuItem item || !item.Enabled) return;
        bool open = item.HasDropDownItems && item.DropDown.Visible;
        if (!item.Selected && !open) return;

        var color = item.Pressed && !item.HasDropDownItems ? Theme.SurfacePressed : Theme.SurfaceHover;
        var row = Row(item);
        var bounds = new Rectangle(row.X + Px(4), Px(1), row.Width - Px(8), row.Height - Px(2));
        int d = Px(5) * 2;
        using var path = new GraphicsPath();
        path.AddArc(bounds.X, bounds.Y, d, d, 180, 90);
        path.AddArc(bounds.Right - d, bounds.Y, d, d, 270, 90);
        path.AddArc(bounds.Right - d, bounds.Bottom - d, d, d, 0, 90);
        path.AddArc(bounds.X, bounds.Bottom - d, d, d, 90, 90);
        path.CloseFigure();
        e.Graphics.SmoothingMode = SmoothingMode.AntiAlias;
        using var brush = new SolidBrush(Ui(color));
        e.Graphics.FillPath(brush, path);
    }

    protected override void OnRenderItemText(ToolStripItemTextRenderEventArgs e)
    {
        var g = e.Graphics;
        var item = e.Item;
        if (item is Header header)
        {
            DrawHeader(g, header);
            return;
        }

        var color = Ui(item.Enabled ? Theme.TextPrimary : Theme.TextDisabled);
        var row = Row(item);
        int labelStart = Px(item.Owner?.Tag as int? ?? LabelAfterCheck);
        var label = new Rectangle(row.X + labelStart, 0, row.Width - labelStart, row.Height);
        TextRenderer.DrawText(g, item.Text, text, label, color, TextFlags | TextFormatFlags.Left);

        if (item is not ToolStripMenuItem menuItem) return;
        if (menuItem.Checked)
        {
            var box = new Rectangle(row.X + Px(SidePadding), 0, Px(20), row.Height);
            TextRenderer.DrawText(g, CheckGlyph, checkFont, box, Ui(item.Enabled ? Theme.Accent : Theme.TextDisabled), TextFlags | TextFormatFlags.HorizontalCenter);
        }
        if (menuItem.HasDropDownItems)
        {
            var box = new Rectangle(row.Right - Px(ArrowSpace), 0, Px(16), row.Height);
            TextRenderer.DrawText(g, ChevronGlyph, chevronFont, box, Ui(item.Enabled ? Theme.TextSecondary : Theme.TextDisabled), TextFlags | TextFormatFlags.HorizontalCenter);
        }
    }

    void DrawHeader(Graphics g, Header header)
    {
        var row = Row(header);
        var name = new Rectangle(row.X + Px(16), 0, row.Width - Px(16) - Px(SidePadding), row.Height);
        TextRenderer.DrawText(g, header.Text, headerName, name, Ui(Theme.TextPrimary), TextFlags | TextFormatFlags.Left);
        TextRenderer.DrawText(g, header.Status, headerStatus, name, Ui(Theme.TextSecondary), TextFlags | TextFormatFlags.Right);

        int statusWidth = TextRenderer.MeasureText(g, header.Status, headerStatus, name.Size, TextFlags).Width;
        int dot = Px(6);
        g.SmoothingMode = SmoothingMode.AntiAlias;
        using var brush = new SolidBrush(Ui(header.Active ? Theme.Accent : Theme.TextDisabled));
        g.FillEllipse(brush, name.Right - statusWidth - Px(6) - dot, (header.Height - dot) / 2, dot, dot);
    }

    int Px(int value) => (int)Math.Round(value * scale);

    static Color Ui(System.Windows.Media.Color c) => Color.FromArgb(c.A, c.R, c.G, c.B);

    static string FirstInstalled(string preferred, string fallback)
    {
        using var probe = new Font(preferred, 10);
        return string.Equals(probe.Name, preferred, StringComparison.OrdinalIgnoreCase) ? preferred : fallback;
    }

    void DisposeFonts()
    {
        text?.Dispose();
        headerName?.Dispose();
        headerStatus?.Dispose();
        checkFont?.Dispose();
        chevronFont?.Dispose();
    }

    public void Dispose() => DisposeFonts();
}
