using ZoneSnap.Core;
using static ZoneSnap.Core.Tests.TestData;

namespace ZoneSnap.Core.Tests;

public class LayoutOpsTests
{
    static readonly List<RectD> One = new() { new(0, 0, 1, 1) };

    [Fact] public void Split_vertical() => AssertRects(new RectD[] { new(0, 0, 0.3, 1), new(0.3, 0, 0.7, 1) }, LayoutOps.Split(One, 0, Orientation.Vertical, 0.3));
    [Fact] public void Split_horizontal() => AssertRects(new RectD[] { new(0, 0, 1, 0.5), new(0, 0.5, 1, 0.5) }, LayoutOps.Split(One, 0, Orientation.Horizontal, 0.5));
    [Fact] public void Split_too_small_is_noop() => AssertRects(One, LayoutOps.Split(One, 0, Orientation.Vertical, 0.02));
    [Fact] public void Split_keeps_other_zones_and_order()
    {
        var r = LayoutOps.Split(WideLeft, 1, Orientation.Vertical, 0.8);
        AssertRects(new RectD[] { new(0, 0, 0.6, 1), new(0.6, 0, 0.2, 0.5), new(0.8, 0, 0.2, 0.5), new(0.6, 0.5, 0.4, 0.5) }, r);
    }
    [Fact] public void Split_bad_index_is_noop() => AssertRects(One, LayoutOps.Split(One, 5, Orientation.Vertical, 0.5));

    [Fact]
    public void FindEdges_2x2_has_two_full_length_edges()
    {
        var e = LayoutOps.FindEdges(Grid2x2);
        Assert.Equal(2, e.Count);
        Assert.Contains(e, x => x.Orientation == Orientation.Vertical && Near(x.Pos, 0.5) && Near(x.Start, 0) && Near(x.End, 1));
        Assert.Contains(e, x => x.Orientation == Orientation.Horizontal && Near(x.Pos, 0.5) && Near(x.Start, 0) && Near(x.End, 1));
    }

    [Fact]
    public void FindEdges_wide_left_has_partial_horizontal_edge()
    {
        var e = LayoutOps.FindEdges(WideLeft);
        Assert.Equal(2, e.Count);
        Assert.Contains(e, x => x.Orientation == Orientation.Horizontal && Near(x.Pos, 0.5) && Near(x.Start, 0.6) && Near(x.End, 1));
    }

    [Fact] public void FindEdges_single_zone_has_none() => Assert.Empty(LayoutOps.FindEdges(One));

    [Fact]
    public void MoveEdge_resizes_all_touching_zones()
    {
        var e = LayoutOps.FindEdges(WideLeft).Single(x => x.Orientation == Orientation.Vertical);
        var r = LayoutOps.MoveEdge(WideLeft, e, 0.5);
        AssertRects(new RectD[] { new(0, 0, 0.5, 1), new(0.5, 0, 0.5, 0.5), new(0.5, 0.5, 0.5, 0.5) }, r);
    }

    [Fact]
    public void MoveEdge_partial_edge_leaves_unrelated_zone()
    {
        var e = LayoutOps.FindEdges(WideLeft).Single(x => x.Orientation == Orientation.Horizontal);
        var r = LayoutOps.MoveEdge(WideLeft, e, 0.3);
        AssertRects(new RectD[] { new(0, 0, 0.6, 1), new(0.6, 0, 0.4, 0.3), new(0.6, 0.3, 0.4, 0.7) }, r);
    }

    [Fact]
    public void MoveEdge_clamps_to_min_size()
    {
        var e = LayoutOps.FindEdges(WideLeft).Single(x => x.Orientation == Orientation.Vertical);
        Assert.Equal(0.95, LayoutOps.MoveEdge(WideLeft, e, 0.999)[0].W, 6);
        Assert.Equal(0.05, LayoutOps.MoveEdge(WideLeft, e, -3)[0].W, 6);
    }

    [Fact]
    public void MergeAt_2x2_top_half()
    {
        var r = LayoutOps.MergeAt(Grid2x2, Orientation.Vertical, 0.5, 0.25)!;
        Assert.Equal(3, r.Count);
        Assert.Contains(r, z => Near(z.W, 1) && Near(z.H, 0.5) && Near(z.Y, 0));
        Assert.Equal(1.0, r.Sum(z => z.W * z.H), 9);
    }

    [Fact] public void MergeAt_non_rectangular_returns_null() => Assert.Null(LayoutOps.MergeAt(WideLeft, Orientation.Vertical, 0.6, 0.25));
    [Fact] public void MergeAt_no_edge_there_returns_null() => Assert.Null(LayoutOps.MergeAt(WideLeft, Orientation.Vertical, 0.3, 0.25));
    [Fact] public void MergeAt_horizontal() => AssertRects(new RectD[] { new(0, 0, 0.6, 1), new(0.6, 0, 0.4, 1) }, LayoutOps.MergeAt(WideLeft, Orientation.Horizontal, 0.5, 0.8)!);
    [Fact] public void MergeAt_last_edge_leaves_single_zone() => Assert.Single(LayoutOps.MergeAt(LayoutOps.Split(One, 0, Orientation.Vertical, 0.5), Orientation.Vertical, 0.5, 0.5)!);

    [Fact]
    public void SnapValue_snaps_within_tol_only()
    {
        Assert.Equal(0.5, LayoutOps.SnapValue(0.507, new[] { 0.5, 0.25 }, 0.01));
        Assert.Equal(0.52, LayoutOps.SnapValue(0.52, new[] { 0.5 }, 0.01));
    }
}
