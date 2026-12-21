using System.Text.Json.Serialization;

namespace ZoneSnap.Core;

/// <summary>A rectangle in fractions (0..1) of a monitor's work area.</summary>
public readonly record struct RectD(double X, double Y, double W, double H)
{
    [JsonIgnore] public double Right => X + W;
    [JsonIgnore] public double Bottom => Y + H;
    [JsonIgnore] public double CenterX => X + W / 2;
    [JsonIgnore] public double CenterY => Y + H / 2;

    /// <summary>Edges are rounded independently so adjacent zones share a pixel edge with no gap or overlap.</summary>
    public PixelRect ToPixels(PixelRect area)
    {
        int left = area.X + Round(X * area.W);
        int top = area.Y + Round(Y * area.H);
        int right = area.X + Round(Right * area.W);
        int bottom = area.Y + Round(Bottom * area.H);
        return new PixelRect(left, top, right - left, bottom - top);
    }

    public static RectD FromPixels(PixelRect r, PixelRect area) =>
        new((r.X - area.X) / (double)area.W, (r.Y - area.Y) / (double)area.H, r.W / (double)area.W, r.H / (double)area.H);

    static int Round(double v) => (int)Math.Round(v, MidpointRounding.AwayFromZero);
}

public readonly record struct PixelRect(int X, int Y, int W, int H)
{
    public int Right => X + W;
    public int Bottom => Y + H;
    public bool Contains(int x, int y) => x >= X && x < Right && y >= Y && y < Bottom;
}

/// <summary>Direction of a dividing line. Vertical = a vertical line (splits left/right).</summary>
public enum Orientation { Vertical, Horizontal }

public enum Direction { Left, Right, Up, Down }
