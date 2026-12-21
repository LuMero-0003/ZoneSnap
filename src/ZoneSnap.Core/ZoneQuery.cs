namespace ZoneSnap.Core;

public static class ZoneQuery
{
    const double Eps = 1e-6;

    /// <summary>Indices (ascending) of every zone that contains (x,y) once inflated by the tolerance.</summary>
    public static IReadOnlyList<int> HitTest(IReadOnlyList<RectD> zones, double x, double y, double tolX, double tolY)
    {
        var hits = new List<int>();
        for (int i = 0; i < zones.Count; i++)
        {
            var z = zones[i];
            if (x >= z.X - tolX && x <= z.Right + tolX && y >= z.Y - tolY && y <= z.Bottom + tolY) hits.Add(i);
        }
        return hits;
    }

    public static RectD Union(IReadOnlyList<RectD> zones, IReadOnlyList<int> indices)
    {
        double left = double.MaxValue, top = double.MaxValue, right = double.MinValue, bottom = double.MinValue;
        foreach (int i in indices)
        {
            var z = zones[i];
            left = Math.Min(left, z.X); top = Math.Min(top, z.Y);
            right = Math.Max(right, z.Right); bottom = Math.Max(bottom, z.Bottom);
        }
        return new RectD(left, top, right - left, bottom - top);
    }

    /// <summary>Closest zone lying in <paramref name="dir"/> that overlaps on the perpendicular axis; ties go to the larger overlap, then the lower index.</summary>
    public static int? Neighbor(IReadOnlyList<RectD> zones, int current, Direction dir)
    {
        if (current < 0 || current >= zones.Count) return null;
        var c = zones[current];
        int? best = null;
        double bestDist = double.MaxValue, bestOverlap = 0;
        for (int i = 0; i < zones.Count; i++)
        {
            if (i == current) continue;
            var z = zones[i];
            double dist = dir switch
            {
                Direction.Right => z.X - c.Right,
                Direction.Left => c.X - z.Right,
                Direction.Down => z.Y - c.Bottom,
                _ => c.Y - z.Bottom,
            };
            if (dist < -Eps) continue;
            double overlap = dir is Direction.Left or Direction.Right
                ? Math.Min(c.Bottom, z.Bottom) - Math.Max(c.Y, z.Y)
                : Math.Min(c.Right, z.Right) - Math.Max(c.X, z.X);
            if (overlap <= Eps) continue;
            if (dist < bestDist - Eps || (Math.Abs(dist - bestDist) <= Eps && overlap > bestOverlap + Eps))
            {
                best = i; bestDist = dist; bestOverlap = overlap;
            }
        }
        return best;
    }

    /// <summary>Zone with the largest overlap with <paramref name="window"/>; without overlap, the closest centre. -1 when there are no zones.</summary>
    public static int Nearest(IReadOnlyList<RectD> zones, RectD window)
    {
        int best = -1;
        double bestArea = 0;
        for (int i = 0; i < zones.Count; i++)
        {
            var z = zones[i];
            double w = Math.Min(z.Right, window.Right) - Math.Max(z.X, window.X);
            double h = Math.Min(z.Bottom, window.Bottom) - Math.Max(z.Y, window.Y);
            if (w > 0 && h > 0 && w * h > bestArea + Eps) { best = i; bestArea = w * h; }
        }
        if (best >= 0) return best;

        double bestDist = double.MaxValue;
        for (int i = 0; i < zones.Count; i++)
        {
            double dx = zones[i].CenterX - window.CenterX, dy = zones[i].CenterY - window.CenterY;
            double d = dx * dx + dy * dy;
            if (d < bestDist - Eps) { best = i; bestDist = d; }
        }
        return best;
    }

    /// <summary>Zone a window lands in when it enters this monitor travelling in <paramref name="dir"/>: one touching the edge it comes through, closest to <paramref name="along"/> (0..1 on the perpendicular axis). -1 when there are no zones.</summary>
    public static int EntryZone(IReadOnlyList<RectD> zones, Direction dir, double along)
    {
        int best = -1;
        double bestEdge = double.MaxValue, bestAlong = double.MaxValue;
        for (int i = 0; i < zones.Count; i++)
        {
            var z = zones[i];
            double edge = dir switch
            {
                Direction.Right => z.X,
                Direction.Left => 1 - z.Right,
                Direction.Down => z.Y,
                _ => 1 - z.Bottom,
            };
            bool horizontal = dir is Direction.Left or Direction.Right;
            double lo = horizontal ? z.Y : z.X, hi = horizontal ? z.Bottom : z.Right;
            double off = along < lo ? lo - along : along > hi ? along - hi : 0;
            if (edge < bestEdge - Eps || (Math.Abs(edge - bestEdge) <= Eps && off < bestAlong - Eps))
            {
                best = i; bestEdge = edge; bestAlong = off;
            }
        }
        return best;
    }
}
