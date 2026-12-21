using ZoneSnap.Core;

namespace ZoneSnap.Core.Tests;

public class BuiltInLayoutsTests
{
    [Fact]
    public void All_layouts_tile_unit_square()
    {
        foreach (var l in BuiltInLayouts.All)
        {
            Assert.Equal(1.0, l.Zones.Sum(z => z.W * z.H), 9);
            Assert.All(l.Zones, z => Assert.True(z.X >= 0 && z.Y >= 0 && z.Right <= 1 + 1e-9 && z.Bottom <= 1 + 1e-9));
        }
    }

    [Fact]
    public void Has_four_builtins_with_expected_zone_counts() =>
        Assert.Equal(new[] { 2, 3, 3, 4 }, BuiltInLayouts.All.Select(l => l.Zones.Count));

    [Fact]
    public void Builtin_ids_are_stable() =>
        Assert.Equal(new[] { "builtin-2col", "builtin-3col", "builtin-wide-left", "builtin-2x2" }, BuiltInLayouts.All.Select(l => l.Id));

    [Fact]
    public void ToPixels_adjacent_zones_share_edge_on_odd_width()
    {
        var area = new PixelRect(-1921, 0, 1921, 1040);
        var a = new RectD(0, 0, 0.5, 1).ToPixels(area);
        var b = new RectD(0.5, 0, 0.5, 1).ToPixels(area);
        Assert.Equal(a.Right, b.X);
        Assert.Equal(area.X, a.X);
        Assert.Equal(area.Right, b.Right);
        Assert.Equal(1040, a.H);
    }
}
