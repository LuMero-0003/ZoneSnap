namespace ZoneSnap.Core;

/// <summary>An internal dividing line: at <see cref="Pos"/> on its own axis, running from Start to End on the other.</summary>
public readonly record struct Edge(Orientation Orientation, double Pos, double Start, double End);

public static class LayoutOps
{
    public const double MinSize = 0.05;
    const double Eps = 1e-6;

    static bool Near(double a, double b) => Math.Abs(a - b) <= Eps;

    /// <summary>Splits zones[index] at absolute coordinate <paramref name="at"/>. Returns an unchanged copy when a piece would be smaller than MinSize.</summary>
    public static List<RectD> Split(IReadOnlyList<RectD> zones, int index, Orientation o, double at)
    {
        var result = new List<RectD>(zones);
        if (index < 0 || index >= zones.Count) return result;
        var z = zones[index];
        if (o == Orientation.Vertical)
        {
            if (at - z.X < MinSize - Eps || z.Right - at < MinSize - Eps) return result;
            result[index] = new RectD(z.X, z.Y, at - z.X, z.H);
            result.Insert(index + 1, new RectD(at, z.Y, z.Right - at, z.H));
        }
        else
        {
            if (at - z.Y < MinSize - Eps || z.Bottom - at < MinSize - Eps) return result;
            result[index] = new RectD(z.X, z.Y, z.W, at - z.Y);
            result.Insert(index + 1, new RectD(z.X, at, z.W, z.Bottom - at));
        }
        return result;
    }

    /// <summary>Internal dividing lines, with collinear touching pieces merged into maximal segments.</summary>
    public static IReadOnlyList<Edge> FindEdges(IReadOnlyList<RectD> zones)
    {
        var edges = new List<Edge>();
        foreach (var o in new[] { Orientation.Vertical, Orientation.Horizontal })
        {
            var pieces = new List<(double Pos, double Start, double End)>();
            foreach (var z in zones)
            {
                bool v = o == Orientation.Vertical;
                double near = v ? z.X : z.Y, far = v ? z.Right : z.Bottom;
                double start = v ? z.Y : z.X, end = v ? z.Bottom : z.Right;
                if (near > Eps) pieces.Add((near, start, end));
                if (far < 1 - Eps) pieces.Add((far, start, end));
            }
            pieces.Sort((a, b) => Near(a.Pos, b.Pos) ? a.Start.CompareTo(b.Start) : a.Pos.CompareTo(b.Pos));
            int i = 0;
            while (i < pieces.Count)
            {
                double pos = pieces[i].Pos, start = pieces[i].Start, end = pieces[i].End;
                int j = i + 1;
                while (j < pieces.Count && Near(pieces[j].Pos, pos) && pieces[j].Start <= end + Eps)
                {
                    end = Math.Max(end, pieces[j].End);
                    j++;
                }
                edges.Add(new Edge(o, pos, start, end));
                i = j;
            }
        }
        return edges;
    }

    /// <summary>Moves an edge, resizing every zone that touches it. The position is clamped so no zone drops below MinSize.</summary>
    public static List<RectD> MoveEdge(IReadOnlyList<RectD> zones, Edge e, double newPos)
    {
        bool v = e.Orientation == Orientation.Vertical;
        var before = new List<int>();   // zones ending at the edge (left of / above it)
        var after = new List<int>();    // zones starting at the edge
        for (int i = 0; i < zones.Count; i++)
        {
            var z = zones[i];
            double start = v ? z.Y : z.X, end = v ? z.Bottom : z.Right;
            if (start < e.Start - Eps || end > e.End + Eps) continue;
            if (Near(v ? z.Right : z.Bottom, e.Pos)) before.Add(i);
            else if (Near(v ? z.X : z.Y, e.Pos)) after.Add(i);
        }

        double min = double.MinValue, max = double.MaxValue;
        foreach (int i in before) min = Math.Max(min, (v ? zones[i].X : zones[i].Y) + MinSize);
        foreach (int i in after) max = Math.Min(max, (v ? zones[i].Right : zones[i].Bottom) - MinSize);
        var result = new List<RectD>(zones);
        if (min > max) return result;
        newPos = Math.Clamp(newPos, min, max);

        foreach (int i in before)
        {
            var z = zones[i];
            result[i] = v ? new RectD(z.X, z.Y, newPos - z.X, z.H) : new RectD(z.X, z.Y, z.W, newPos - z.Y);
        }
        foreach (int i in after)
        {
            var z = zones[i];
            result[i] = v ? new RectD(newPos, z.Y, z.Right - newPos, z.H) : new RectD(z.X, newPos, z.W, z.Bottom - newPos);
        }
        return result;
    }

    /// <summary>Merges the two zones meeting at the given point of a dividing line, if together they form a rectangle; otherwise null.</summary>
    public static List<RectD>? MergeAt(IReadOnlyList<RectD> zones, Orientation o, double pos, double along)
    {
        bool v = o == Orientation.Vertical;
        int a = -1, b = -1;
        for (int i = 0; i < zones.Count; i++)
        {
            var z = zones[i];
            double start = v ? z.Y : z.X, end = v ? z.Bottom : z.Right;
            if (along < start - Eps || along > end + Eps) continue;
            if (a < 0 && Near(v ? z.Right : z.Bottom, pos)) a = i;
            else if (b < 0 && Near(v ? z.X : z.Y, pos)) b = i;
        }
        if (a < 0 || b < 0) return null;
        var za = zones[a];
        var zb = zones[b];
        bool sameSpan = v ? Near(za.Y, zb.Y) && Near(za.H, zb.H) : Near(za.X, zb.X) && Near(za.W, zb.W);
        if (!sameSpan) return null;

        var result = new List<RectD>(zones);
        result[a] = v ? new RectD(za.X, za.Y, zb.Right - za.X, za.H) : new RectD(za.X, za.Y, za.W, zb.Bottom - za.Y);
        result.RemoveAt(b);
        return result;
    }

    /// <summary>The candidate closest to <paramref name="v"/> within <paramref name="tol"/>, or v itself.</summary>
    public static double SnapValue(double v, IEnumerable<double> candidates, double tol)
    {
        double best = v, bestDist = tol;
        foreach (double c in candidates)
        {
            double d = Math.Abs(c - v);
            if (d <= bestDist) { best = c; bestDist = d; }
        }
        return best;
    }
}
