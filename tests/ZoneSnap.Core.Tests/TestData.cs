using ZoneSnap.Core;

namespace ZoneSnap.Core.Tests;

internal static class TestData
{
    public static IReadOnlyList<RectD> WideLeft => BuiltInLayouts.All[2].Zones;
    public static IReadOnlyList<RectD> Grid2x2 => BuiltInLayouts.All[3].Zones;

    public static bool Near(double a, double b) => Math.Abs(a - b) < 1e-6;

    public static void AssertRect(RectD expected, RectD actual)
    {
        Assert.True(Near(expected.X, actual.X) && Near(expected.Y, actual.Y) && Near(expected.W, actual.W) && Near(expected.H, actual.H),
            $"expected {expected} but got {actual}");
    }

    public static void AssertRects(IReadOnlyList<RectD> expected, IReadOnlyList<RectD> actual)
    {
        Assert.Equal(expected.Count, actual.Count);
        for (int i = 0; i < expected.Count; i++) AssertRect(expected[i], actual[i]);
    }
}
