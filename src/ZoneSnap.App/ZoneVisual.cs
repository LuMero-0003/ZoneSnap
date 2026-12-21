using System.Globalization;
using System.Windows;
using System.Windows.Media;
using ZoneSnap.Core;

namespace ZoneSnap.App;

/// <summary>Draws a set of zones filling its own area: the drag overlay, or (in thumbnail mode) a layout miniature.</summary>
internal sealed class ZoneVisual : FrameworkElement
{
    IReadOnlyList<RectD> zones = Array.Empty<RectD>();
    IReadOnlyList<int> highlighted = Array.Empty<int>();
    bool selected;

    /// <summary>Small flat rendering without number plates, in theme colours.</summary>
    public bool Thumbnail { get; init; }

    public bool Selected
    {
        get => selected;
        set { selected = value; InvalidateVisual(); }
    }

    public void SetZones(IReadOnlyList<RectD> value)
    {
        zones = value;
        highlighted = Array.Empty<int>();
        InvalidateVisual();
    }

    public void SetHighlight(IReadOnlyList<int> indices)
    {
        if (indices.SequenceEqual(highlighted)) return;
        highlighted = indices.ToArray();
        InvalidateVisual();
    }

    protected override void OnRender(DrawingContext dc)
    {
        double w = ActualWidth, h = ActualHeight;
        if (w <= 0 || h <= 0) return;
        if (Thumbnail) { RenderThumbnail(dc, w, h); return; }

        var fill = Theme.Brush(Theme.ZoneFill);
        var backing = Theme.Pen(Theme.ZoneBacking, 3);
        var outline = Theme.Pen(Theme.ZoneOutline, 1);
        for (int i = 0; i < zones.Count; i++)
        {
            if (highlighted.Contains(i)) continue;
            var r = Inset(zones[i], w, h, 4);
            DrawZone(dc, r, fill, backing, outline, 3);
            DrawPlate(dc, (i + 1).ToString(CultureInfo.InvariantCulture), r, false);
        }

        if (highlighted.Count > 0)
        {
            // Several highlighted zones are drawn as the one merged area the window will take.
            var r = Inset(ZoneQuery.Union(zones, highlighted), w, h, 4);
            DrawZone(dc, r, Theme.Brush(Theme.ZoneHighlightFill), Theme.Pen(Theme.ZoneHighlightBacking, 4), Theme.Pen(Theme.ZoneHighlightOutline, 2), 4);
            DrawPlate(dc, string.Join(" + ", highlighted.Select(i => i + 1)), r, true);
        }
    }

    void RenderThumbnail(DrawingContext dc, double w, double h)
    {
        var fill = Theme.Brush(Selected ? Theme.ThumbZoneSelectedFill : Theme.ThumbZoneFill);
        var pen = Theme.Pen(Selected ? Theme.Accent : Theme.ThumbZoneStroke, 1);
        foreach (var z in zones) dc.DrawRoundedRectangle(fill, pen, Inset(z, w, h, 1), 2, 2);
    }

    static void DrawZone(DrawingContext dc, Rect r, Brush fill, Pen backing, Pen outline, double backingWidth)
    {
        // The whole stroke stack sits inside the inset rectangle.
        double half = backingWidth / 2;
        var stroke = new Rect(r.X + half, r.Y + half, Math.Max(1, r.Width - backingWidth), Math.Max(1, r.Height - backingWidth));
        double radius = Math.Min(8, Math.Min(stroke.Width, stroke.Height) / 2);
        dc.DrawRoundedRectangle(fill, backing, stroke, radius, radius);
        dc.DrawRoundedRectangle(null, outline, stroke, radius, radius);
    }

    void DrawPlate(DrawingContext dc, string label, Rect zone, bool highlight)
    {
        if (zone.Width < 36 || zone.Height < 36) return;
        bool small = zone.Width < 64 || zone.Height < 64;
        bool multi = label.Length > 2;
        double fontSize = small ? 16 : multi ? 18 : 22, plate = small ? 28 : 40, radius = small ? 6 : 8;

        var text = new FormattedText(label, CultureInfo.InvariantCulture, FlowDirection.LeftToRight,
            new Typeface(Theme.DisplayFont, FontStyles.Normal, FontWeights.SemiBold, FontStretches.Normal), fontSize,
            Theme.Brush(Theme.PlateText), VisualTreeHelper.GetDpi(this).PixelsPerDip);
        double pw = Math.Max(multi ? 56 : plate, text.Width + (multi ? 24 : 16)), ph = multi ? 36 : plate;
        if (pw > zone.Width - 8) return;

        var r = new Rect(zone.X + (zone.Width - pw) / 2, zone.Y + (zone.Height - ph) / 2, pw, ph);
        dc.DrawRoundedRectangle(Theme.Brush(highlight ? Theme.PlateHighlightFill : Theme.PlateFill),
            Theme.Pen(highlight ? Theme.PlateHighlightBorder : Theme.PlateBorder, 1), r, radius, radius);
        dc.DrawText(text, new Point(r.X + (pw - text.Width) / 2, r.Y + (ph - text.Height) / 2));
    }

    static Rect Inset(RectD z, double w, double h, double inset) =>
        new(z.X * w + inset, z.Y * h + inset, Math.Max(1, z.W * w - inset * 2), Math.Max(1, z.H * h - inset * 2));
}
