using ZoneSnap.Core;
using static ZoneSnap.Core.Tests.TestData;

namespace ZoneSnap.Core.Tests;

public class ZoneQueryTests
{
    static IReadOnlyList<RectD> W => WideLeft;

    [Fact] public void HitTest_center_returns_single() => Assert.Equal(new[] { 0 }, ZoneQuery.HitTest(W, 0.3, 0.5, 0.02, 0.02));
    [Fact] public void HitTest_near_vertical_border_returns_both() => Assert.Equal(new[] { 0, 1 }, ZoneQuery.HitTest(W, 0.59, 0.2, 0.02, 0.02));
    [Fact] public void HitTest_near_triple_point_returns_three() => Assert.Equal(new[] { 0, 1, 2 }, ZoneQuery.HitTest(W, 0.6, 0.5, 0.02, 0.02));
    [Fact] public void HitTest_outside_returns_empty() => Assert.Empty(ZoneQuery.HitTest(W, 1.5, 0.5, 0.02, 0.02));
    [Fact] public void Union_of_right_column() => AssertRect(new RectD(0.6, 0, 0.4, 1), ZoneQuery.Union(W, new[] { 1, 2 }));
    [Fact] public void Neighbor_right_of_left_ties_go_to_lower_index() => Assert.Equal(1, ZoneQuery.Neighbor(W, 0, Direction.Right));
    [Fact] public void Neighbor_down_from_top_right() => Assert.Equal(2, ZoneQuery.Neighbor(W, 1, Direction.Down));
    [Fact] public void Neighbor_left_from_bottom_right() => Assert.Equal(0, ZoneQuery.Neighbor(W, 2, Direction.Left));
    [Fact] public void Neighbor_none_at_edge() => Assert.Null(ZoneQuery.Neighbor(W, 0, Direction.Left));
    [Fact] public void Neighbor_requires_perpendicular_overlap() => Assert.Equal(2, ZoneQuery.Neighbor(Grid2x2, 0, Direction.Down));
    [Fact] public void Neighbor_prefers_closest()
    {
        var three = BuiltInLayouts.All[1].Zones;
        Assert.Equal(1, ZoneQuery.Neighbor(three, 0, Direction.Right));
        Assert.Equal(1, ZoneQuery.Neighbor(three, 2, Direction.Left));
    }
    [Fact] public void Nearest_picks_max_overlap() => Assert.Equal(2, ZoneQuery.Nearest(W, new RectD(0.55, 0.6, 0.4, 0.3)));
    [Fact] public void Nearest_without_overlap_picks_closest_center() => Assert.Equal(1, ZoneQuery.Nearest(W, new RectD(1.2, 0.1, 0.2, 0.2)));
    [Fact] public void Nearest_empty_is_minus_one() => Assert.Equal(-1, ZoneQuery.Nearest(Array.Empty<RectD>(), new RectD(0, 0, 1, 1)));
    [Fact] public void EntryZone_moving_right_enters_leftmost() => Assert.Equal(0, ZoneQuery.EntryZone(W, Direction.Right, 0.9));
    [Fact] public void EntryZone_moving_left_enters_right_column_by_along() => Assert.Equal(2, ZoneQuery.EntryZone(W, Direction.Left, 0.9));
    [Fact] public void EntryZone_moving_down_enters_top_row_by_along() => Assert.Equal(1, ZoneQuery.EntryZone(Grid2x2, Direction.Down, 0.8));
}
