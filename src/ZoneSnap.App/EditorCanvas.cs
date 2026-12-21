using System.Globalization;
using System.Windows;
using System.Windows.Input;
using System.Windows.Media;
using System.Windows.Threading;
using ZoneSnap.Core;

namespace ZoneSnap.App;

/// <summary>The editing surface: draws the zones of one layout and turns mouse gestures into LayoutOps calls.</summary>
internal sealed class EditorCanvas : FrameworkElement
{
    const double EdgeGrab = 6, SnapDistance = 8, Eps = 1e-6;

    readonly Stack<List<RectD>> undo = new();
    readonly DispatcherTimer rejectTimer = new() { Interval = TimeSpan.FromMilliseconds(270) };
    List<RectD> zones = new();
    Point? mouse;
    Edge? dragEdge, rejectedEdge;
    double dragPos;
    List<RectD>? dragStart;

    public EditorCanvas()
    {
        Focusable = true;
        FocusVisualStyle = null;
        rejectTimer.Tick += (_, _) =>
        {
            rejectTimer.Stop();
            rejectedEdge = null;
            InvalidateVisual();
        };
    }

    /// <summary>Work area in physical pixels, for the size shown on each zone.</summary>
    public PixelRect WorkArea { get; set; }
    public IReadOnlyList<RectD> Zones => zones;
    public bool CanUndo => undo.Count > 0;

    /// <summary>The user clicked a zone's info plate: (zone index, plate rectangle in this element's coordinates).</summary>
    public event Action<int, Rect>? PlateClicked;
    /// <summary>A merge was refused because the two zones would not form a rectangle.</summary>
    public event Action? MergeRejected;

    /// <summary>Replaces the zones being edited and forgets the undo history.</summary>
    public void Load(IEnumerable<RectD> value)
    {
        zones = value.ToList();
        undo.Clear();
        dragEdge = null;
        InvalidateVisual();
    }

    public void Undo()
    {
        if (undo.Count == 0 || dragEdge != null) return;
        zones = undo.Pop();
        InvalidateVisual();
    }

    /// <summary>Sets a zone's width and/or height (fractions of the work area) by moving its right/bottom edge, or the left/top one when it touches the far side. Returns false when there is no edge to move.</summary>
    public bool ResizeZone(int index, double? width, double? height)
    {
        if (index < 0 || index >= zones.Count) return false;
        var result = zones;
        bool changed = false;
        if (width is double w) changed |= Resize(ref result, index, Orientation.Vertical, w);
        if (height is double h) changed |= Resize(ref result, index, Orientation.Horizontal, h);
        if (!changed) return false;
        Commit(result);
        return true;
    }

    static bool Resize(ref List<RectD> list, int index, Orientation o, double size)
    {
        var z = list[index];
        bool v = o == Orientation.Vertical;
        double near = v ? z.X : z.Y, far = v ? z.Right : z.Bottom, start = v ? z.Y : z.X, end = v ? z.Bottom : z.Right;
        foreach (var e in LayoutOps.FindEdges(list))
        {
            if (e.Orientation != o || e.Start > start + Eps || e.End < end - Eps) continue;
            if (Math.Abs(e.Pos - far) <= Eps) { list = LayoutOps.MoveEdge(list, e, near + size); return true; }
        }
        foreach (var e in LayoutOps.FindEdges(list))
        {
            if (e.Orientation != o || e.Start > start + Eps || e.End < end - Eps) continue;
            if (Math.Abs(e.Pos - near) <= Eps) { list = LayoutOps.MoveEdge(list, e, far - size); return true; }
        }
        return false;
    }

    void Commit(List<RectD> next)
    {
        if (next.SequenceEqual(zones)) return;
        undo.Push(zones);
        zones = next;
        InvalidateVisual();
    }

    // ---- hit testing ----

    static bool ShiftDown => Keyboard.Modifiers.HasFlag(ModifierKeys.Shift);
    static bool CtrlDown => Keyboard.Modifiers.HasFlag(ModifierKeys.Control);

    Edge? EdgeAt(Point p)
    {
        double w = ActualWidth, h = ActualHeight;
        foreach (var e in LayoutOps.FindEdges(zones))
        {
            bool v = e.Orientation == Orientation.Vertical;
            double across = v ? p.X - e.Pos * w : p.Y - e.Pos * h;
            double along = v ? p.Y / h : p.X / w;
            if (Math.Abs(across) <= EdgeGrab && along >= e.Start && along <= e.End) return e;
        }
        return null;
    }

    int ZoneAt(Point p)
    {
        double x = p.X / ActualWidth, y = p.Y / ActualHeight;
        for (int i = 0; i < zones.Count; i++)
            if (x >= zones[i].X && x < zones[i].Right && y >= zones[i].Y && y < zones[i].Bottom) return i;
        return -1;
    }

    int PlateAt(Point p, out Rect plate)
    {
        for (int i = 0; i < zones.Count; i++)
        {
            plate = PlateFor(i, out _);
            if (plate.Contains(p)) return i;
        }
        plate = Rect.Empty;
        return -1;
    }

    /// <summary>Where the split line would go for the zone under the cursor, snapped to nearby lines unless Ctrl is held.</summary>
    double SplitPosition(Point p, int zone, Orientation o)
    {
        bool v = o == Orientation.Vertical;
        double raw = v ? p.X / ActualWidth : p.Y / ActualHeight;
        if (CtrlDown) return raw;
        var z = zones[zone];
        var candidates = new List<double> { 0.5, v ? z.CenterX : z.CenterY };
        foreach (var other in zones) { candidates.Add(v ? other.X : other.Y); candidates.Add(v ? other.Right : other.Bottom); }
        return LayoutOps.SnapValue(raw, candidates, SnapDistance / (v ? ActualWidth : ActualHeight));
    }

    // ---- mouse ----

    protected override void OnMouseMove(MouseEventArgs e)
    {
        var p = e.GetPosition(this);
        mouse = p;
        if (dragEdge is Edge edge && dragStart != null)
        {
            bool v = edge.Orientation == Orientation.Vertical;
            double raw = v ? p.X / ActualWidth : p.Y / ActualHeight;
            if (!CtrlDown)
            {
                var candidates = new List<double> { 0.5, 1 / 3.0, 2 / 3.0, 0.25, 0.75 };
                foreach (var z in dragStart) { candidates.Add(v ? z.X : z.Y); candidates.Add(v ? z.Right : z.Bottom); }
                candidates.RemoveAll(c => Math.Abs(c - edge.Pos) <= Eps);
                raw = LayoutOps.SnapValue(raw, candidates, SnapDistance / (v ? ActualWidth : ActualHeight));
            }
            zones = LayoutOps.MoveEdge(dragStart, edge, raw);
            dragPos = CurrentPosition(edge);
        }
        else
        {
            Cursor = PlateAt(p, out _) >= 0 ? Cursors.Hand
                : EdgeAt(p) is Edge hover ? (hover.Orientation == Orientation.Vertical ? Cursors.SizeWE : Cursors.SizeNS)
                : Cursors.Cross;
        }
        InvalidateVisual();
    }

    protected override void OnMouseLeave(MouseEventArgs e)
    {
        mouse = null;
        InvalidateVisual();
    }

    protected override void OnMouseLeftButtonDown(MouseButtonEventArgs e)
    {
        Focus();
        var p = e.GetPosition(this);
        int plateZone = PlateAt(p, out var plate);
        if (plateZone >= 0)
        {
            PlateClicked?.Invoke(plateZone, plate);
        }
        else if (EdgeAt(p) is Edge edge)
        {
            dragEdge = edge;
            dragStart = zones;
            dragPos = edge.Pos;
            CaptureMouse();
        }
        else
        {
            int zone = ZoneAt(p);
            if (zone >= 0)
            {
                var o = ShiftDown ? Orientation.Horizontal : Orientation.Vertical;
                Commit(LayoutOps.Split(zones, zone, o, SplitPosition(p, zone, o)));
            }
        }
        e.Handled = true;
    }

    protected override void OnMouseLeftButtonUp(MouseButtonEventArgs e)
    {
        if (dragEdge == null || dragStart == null) return;
        var result = zones;
        zones = dragStart;
        dragEdge = null;
        dragStart = null;
        ReleaseMouseCapture();
        Commit(result);
        InvalidateVisual();
    }

    protected override void OnMouseRightButtonDown(MouseButtonEventArgs e)
    {
        var p = e.GetPosition(this);
        if (dragEdge != null || EdgeAt(p) is not Edge edge) return;
        bool v = edge.Orientation == Orientation.Vertical;
        var merged = LayoutOps.MergeAt(zones, edge.Orientation, edge.Pos, v ? p.Y / ActualHeight : p.X / ActualWidth);
        if (merged != null) Commit(merged);
        else
        {
            rejectedEdge = edge;
            rejectTimer.Stop();
            rejectTimer.Start();
            MergeRejected?.Invoke();
            InvalidateVisual();
        }
        e.Handled = true;
    }

    // ---- drawing ----

    protected override void OnRender(DrawingContext dc)
    {
        double w = ActualWidth, h = ActualHeight;
        if (w <= 0 || h <= 0) return;
        // The backdrop also makes the whole surface hit-testable.
        dc.DrawRectangle(Theme.Brush(Theme.EditorBackdrop), null, new Rect(0, 0, w, h));

        bool idle = dragEdge == null && mouse != null;
        Edge? hoverEdge = idle ? EdgeAt(mouse!.Value) : null;
        int hoverPlate = idle ? PlateAt(mouse!.Value, out _) : -1;
        int hoverZone = idle && hoverEdge == null && hoverPlate < 0 ? ZoneAt(mouse!.Value) : -1;

        for (int i = 0; i < zones.Count; i++)
        {
            var z = zones[i];
            var r = new Rect(z.X * w + 2, z.Y * h + 2, Math.Max(1, z.W * w - 4), Math.Max(1, z.H * h - 4));
            bool hover = i == hoverZone;
            dc.DrawRoundedRectangle(Theme.Brush(hover ? Theme.EditorZoneHoverFill : Theme.EditorZoneFill),
                Theme.Pen(hover ? Theme.EditorZoneHoverBorder : Theme.EditorZoneBorder, 1), r, 6, 6);
        }

        foreach (var e in LayoutOps.FindEdges(zones))
        {
            bool dragging = IsDragged(e);
            bool hover = hoverEdge is Edge he && he == e;
            bool rejected = rejectedEdge is Edge re && re == e;
            Color line = rejected ? Theme.EditorReject : dragging ? Theme.EditorEdgeDrag : hover ? Theme.EditorEdgeHover : Theme.EditorEdge;
            Color backing = dragging ? Theme.EditorEdgeDragBacking : Theme.EditorEdgeBacking;
            double thickness = rejected ? 4 : dragging || hover ? 3 : 2;
            DrawLine(dc, e.Orientation, e.Pos, e.Start, e.End, Theme.Pen(backing, thickness + (dragging ? 3 : 2)), Theme.Pen(line, thickness), w, h);
        }

        if (hoverZone >= 0)
        {
            var o = ShiftDown ? Orientation.Horizontal : Orientation.Vertical;
            var z = zones[hoverZone];
            double pos = SplitPosition(mouse!.Value, hoverZone, o);
            bool v = o == Orientation.Vertical;
            bool allowed = v ? pos - z.X >= LayoutOps.MinSize && z.Right - pos >= LayoutOps.MinSize
                             : pos - z.Y >= LayoutOps.MinSize && z.Bottom - pos >= LayoutOps.MinSize;
            if (allowed)
            {
                var dashed = new Pen(Theme.Brush(Theme.EditorPreview), 2) { DashStyle = new DashStyle(new[] { 3.0, 2.0 }, 0) };
                dashed.Freeze();
                DrawLine(dc, o, pos, v ? z.Y : z.X, v ? z.Bottom : z.Right, Theme.Pen(Theme.EditorPreviewBacking, 4), dashed, w, h);
            }
        }

        for (int i = 0; i < zones.Count; i++) DrawPlate(dc, i, i == hoverPlate);
    }

    /// <summary>Where the dragged edge is now: read back from a zone that ends at it, since MoveEdge may have clamped the request.</summary>
    double CurrentPosition(Edge edge)
    {
        bool v = edge.Orientation == Orientation.Vertical;
        for (int i = 0; i < dragStart!.Count; i++)
        {
            var z = dragStart[i];
            double start = v ? z.Y : z.X, end = v ? z.Bottom : z.Right;
            if (start < edge.Start - Eps || end > edge.End + Eps) continue;
            if (Math.Abs((v ? z.Right : z.Bottom) - edge.Pos) <= Eps) return v ? zones[i].Right : zones[i].Bottom;
        }
        return edge.Pos;
    }

    bool IsDragged(Edge e) =>
        dragEdge is Edge d && e.Orientation == d.Orientation && Math.Abs(e.Pos - dragPos) <= Eps
        && e.Start <= d.Start + Eps && e.End >= d.End - Eps;

    static void DrawLine(DrawingContext dc, Orientation o, double pos, double start, double end, Pen backing, Pen line, double w, double h)
    {
        Point a, b;
        if (o == Orientation.Vertical)
        {
            double x = Math.Round(pos * w);
            a = new Point(x, start * h + 3);
            b = new Point(x, end * h - 3);
        }
        else
        {
            double y = Math.Round(pos * h);
            a = new Point(start * w + 3, y);
            b = new Point(end * w - 3, y);
        }
        dc.DrawLine(backing, a, b);
        dc.DrawLine(line, a, b);
    }

    /// <summary>The info plate of a zone: full text when it fits, otherwise just the number.</summary>
    Rect PlateFor(int index, out FormattedText text)
    {
        var z = zones[index];
        double zw = z.W * ActualWidth, zh = z.H * ActualHeight;
        var px = z.ToPixels(WorkArea);
        string number = (index + 1).ToString(CultureInfo.InvariantCulture);
        string full = string.Create(CultureInfo.InvariantCulture, $"{number}  ·  {z.W * 100:0.#}% × {z.H * 100:0.#}%  ·  {px.W} × {px.H} px");

        text = Format(full, 14);
        if (text.Width + 24 > zw - 16) text = Format(number, 18);
        double pw = Math.Max(40, text.Width + 24), ph = 40;
        if (pw > zw - 8 || ph > zh - 8) return Rect.Empty;
        return new Rect(z.X * ActualWidth + (zw - pw) / 2, z.Y * ActualHeight + (zh - ph) / 2, pw, ph);
    }

    FormattedText Format(string s, double size) =>
        new(s, CultureInfo.InvariantCulture, FlowDirection.LeftToRight,
            new Typeface(Theme.Font, FontStyles.Normal, FontWeights.SemiBold, FontStretches.Normal), size,
            Theme.Brush(Theme.PlateText), VisualTreeHelper.GetDpi(this).PixelsPerDip);

    void DrawPlate(DrawingContext dc, int index, bool hover)
    {
        var r = PlateFor(index, out var text);
        if (r.IsEmpty) return;
        dc.DrawRoundedRectangle(Theme.Brush(hover ? Theme.PlateHoverFill : Theme.PlateFill),
            Theme.Pen(hover ? Theme.ZoneHighlightOutline : Theme.PlateBorder, 1), r, 8, 8);
        dc.DrawText(text, new Point(r.X + (r.Width - text.Width) / 2, r.Y + (r.Height - text.Height) / 2));
    }
}
