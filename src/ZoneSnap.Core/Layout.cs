namespace ZoneSnap.Core;

public sealed class Layout
{
    public string Id { get; set; } = "";
    public string Name { get; set; } = "";
    public List<RectD> Zones { get; set; } = new();

    public Layout Clone() => new() { Id = Id, Name = Name, Zones = new List<RectD>(Zones) };
}

public static class BuiltInLayouts
{
    public const string IdPrefix = "builtin-";

    public static IReadOnlyList<Layout> All { get; } = new[]
    {
        new Layout { Id = "builtin-2col", Name = "2분할", Zones = Columns(2) },
        new Layout { Id = "builtin-3col", Name = "3분할", Zones = Columns(3) },
        new Layout
        {
            Id = "builtin-wide-left", Name = "좌 넓게 + 우 2단",
            Zones = new() { new(0, 0, 0.6, 1), new(0.6, 0, 0.4, 0.5), new(0.6, 0.5, 0.4, 0.5) },
        },
        new Layout
        {
            Id = "builtin-2x2", Name = "2x2",
            Zones = new() { new(0, 0, 0.5, 0.5), new(0.5, 0, 0.5, 0.5), new(0, 0.5, 0.5, 0.5), new(0.5, 0.5, 0.5, 0.5) },
        },
    };

    static List<RectD> Columns(int n)
    {
        var zones = new List<RectD>();
        for (int i = 0; i < n; i++)
        {
            double left = i / (double)n, right = (i + 1) / (double)n;
            zones.Add(new RectD(left, 0, right - left, 1));
        }
        return zones;
    }
}
