using System.Drawing;
using System.Drawing.Drawing2D;
using System.Drawing.Imaging;
using System.IO;
using ZoneSnap.App.Native;

namespace ZoneSnap.App;

/// <summary>
/// The ZoneSnap mark: a dark workspace with two pale zones and a blue window snapping into its upper-right corner.
/// Every size is drawn from geometry, never resampled; 16, 20 and 24 px use hand-placed pixel grids.
/// </summary>
internal static class AppIcon
{
    static readonly int[] FileSizes = { 16, 20, 24, 32, 48, 64, 256 };

    readonly record struct Box(int X, int Y, int W, int H, int R);

    readonly record struct Palette(Color Workspace, Color Zone, Color WindowBacking, Color Window, Color TitleBar);

    static readonly Palette OnLight = new(Rgb(0x102338), Rgb(0xBDD7ED), Rgb(0x102338), Rgb(0x0067C0), Rgb(0xFFFFFF));
    static readonly Palette OnDark = new(Rgb(0xD9EAF7), Rgb(0x365B76), Rgb(0xE1F3FF), Rgb(0x60CDFF), Rgb(0x00344D));
    static readonly Color Rim = Rgb(0x719AB8), GradientTop = Rgb(0x1683D8), GradientBottom = Rgb(0x005DAE);
    static readonly Color PausedWindow = Rgb(0x526D85), PausedSymbol = Rgb(0xFFFFFF);

    // Workspace, left zone, lower-right zone, window backing, window surface, title bar.
    static readonly Dictionary<int, Box[]> SmallGrids = new()
    {
        [16] = new Box[] { new(1, 3, 13, 12, 2), new(2, 4, 4, 10, 0), new(7, 10, 6, 4, 0), new(6, 1, 9, 9, 2), new(7, 2, 7, 7, 1), new(8, 3, 5, 1, 0) },
        [20] = new Box[] { new(1, 4, 17, 15, 3), new(2, 5, 5, 13, 1), new(9, 13, 8, 5, 1), new(8, 1, 11, 12, 2), new(9, 2, 9, 10, 1), new(10, 3, 7, 1, 0) },
        [24] = new Box[] { new(1, 5, 20, 18, 3), new(3, 6, 6, 15, 1), new(11, 15, 8, 6, 1), new(9, 1, 14, 14, 3), new(10, 2, 12, 12, 2), new(11, 4, 10, 2, 1) },
    };

    static readonly Dictionary<int, (Box Left, Box Right)> PauseBars = new()
    {
        [16] = (new(8, 4, 2, 3, 0), new(11, 4, 2, 3, 0)),
        [20] = (new(11, 5, 2, 4, 0), new(14, 5, 2, 4, 0)),
        [24] = (new(13, 5, 2, 6, 0), new(17, 5, 2, 6, 0)),
        [32] = (new(17, 7, 3, 8, 0), new(23, 7, 3, 8, 0)),
    };

    /// <summary>The notification-area icon, in the palette that suits the taskbar. The caller disposes it.</summary>
    public static Icon ForTray(int size, bool darkTaskbar, bool paused)
    {
        // Sizes without a hand-placed grid use the nearest one below; Windows scales the difference.
        int drawn = size >= 32 ? 32 : size >= 24 ? 24 : size >= 20 ? 20 : 16;
        using var bitmap = Render(drawn, darkTaskbar ? OnDark : OnLight, full: false, paused);
        IntPtr handle = bitmap.GetHicon();
        try
        {
            // Clone so the icon owns its own copy and the GDI handle can be released right away.
            using var temp = Icon.FromHandle(handle);
            return (Icon)temp.Clone();
        }
        finally
        {
            Win32.DestroyIcon(handle);
        }
    }

    /// <summary>Writes the multi-size .ico that is embedded in the exe. Build tooling: see <c>--write-icon</c>.</summary>
    public static void WriteIco(string path)
    {
        var images = new List<byte[]>();
        foreach (int size in FileSizes)
        {
            using var bitmap = Render(size, OnLight, full: true, paused: false);
            using var png = new MemoryStream();
            bitmap.Save(png, ImageFormat.Png);
            images.Add(png.ToArray());
        }

        using var file = new BinaryWriter(File.Create(path));
        file.Write((short)0);
        file.Write((short)1);
        file.Write((short)images.Count);
        int offset = 6 + 16 * images.Count;
        for (int i = 0; i < images.Count; i++)
        {
            file.Write((byte)(FileSizes[i] == 256 ? 0 : FileSizes[i]));   // width, 0 meaning 256
            file.Write((byte)(FileSizes[i] == 256 ? 0 : FileSizes[i]));   // height
            file.Write((byte)0);       // palette size
            file.Write((byte)0);       // reserved
            file.Write((short)1);      // colour planes
            file.Write((short)32);     // bits per pixel
            file.Write(images[i].Length);
            file.Write(offset);
            offset += images[i].Length;
        }
        foreach (var image in images) file.Write(image);
    }

    /// <param name="full">The exe icon, which gains a rim, a gradient and a title-bar control at the sizes that can show them.</param>
    static Bitmap Render(int size, Palette p, bool full, bool paused)
    {
        var bitmap = new Bitmap(size, size, PixelFormat.Format32bppArgb);
        using var g = Graphics.FromImage(bitmap);
        g.Clear(Color.Transparent);
        g.PixelOffsetMode = PixelOffsetMode.Half;

        Box workspace, left, lower, backing, surface, title;
        if (SmallGrids.TryGetValue(size, out var grid))
        {
            (workspace, left, lower, backing, surface, title) = (grid[0], grid[1], grid[2], grid[3], grid[4], grid[5]);
        }
        else
        {
            Box S(int x, int y, int w, int h, int r) => Scale(size, x, y, w, h, r);
            bool rim = full && size >= 48;
            if (rim) Fill(g, S(16, 48, 208, 192, 36), Rim);
            workspace = rim ? S(20, 52, 200, 184, 32) : S(16, 48, 208, 192, 36);
            left = S(32, 64, 64, 160, 12);
            lower = S(112, 160, 96, 64, 12);
            backing = S(96, 16, 144, 144, 28);
            surface = S(104, 24, 128, 128, 20);
            title = S(120, 40, 96, 16, 8);
        }

        Fill(g, workspace, p.Workspace);
        Fill(g, left, p.Zone);
        Fill(g, lower, p.Zone);
        Fill(g, backing, p.WindowBacking);

        if (paused) Fill(g, surface, PausedWindow);
        else if (full && size >= 48)
        {
            using var gradient = new LinearGradientBrush(new Rectangle(surface.X, surface.Y, surface.W, surface.H), GradientTop, GradientBottom, LinearGradientMode.Vertical);
            Fill(g, surface, gradient);
        }
        else Fill(g, surface, p.Window);

        if (paused)
        {
            var bars = PauseBars.TryGetValue(size, out var known) ? known : ScaleBars(size);
            Fill(g, bars.Left, PausedSymbol);
            Fill(g, bars.Right, PausedSymbol);
        }
        else
        {
            Fill(g, title, p.TitleBar);
            if (full && size >= 128) Fill(g, Scale(size, 192, 44, 16, 8, 4), p.Window);
        }
        return bitmap;
    }

    static (Box Left, Box Right) ScaleBars(int size)
    {
        var (l, r) = PauseBars[32];
        Box S(Box b) => Scale(size, b.X * 8, b.Y * 8, b.W * 8, b.H * 8, 0);
        return (S(l), S(r));
    }

    /// <summary>Scales master (256 px) coordinates, rounding each edge on its own so neighbours stay aligned.</summary>
    static Box Scale(int size, int x, int y, int w, int h, int r)
    {
        double k = size / 256.0;
        int Snap(double v) => (int)Math.Round(v * k, MidpointRounding.AwayFromZero);
        int left = Snap(x), top = Snap(y);
        return new Box(left, top, Math.Max(1, Snap(x + w) - left), Math.Max(1, Snap(y + h) - top), Snap(r));
    }

    static void Fill(Graphics g, Box b, Color color)
    {
        using var brush = new SolidBrush(color);
        Fill(g, b, brush);
    }

    static void Fill(Graphics g, Box b, Brush brush)
    {
        int radius = Math.Min(b.R, Math.Min(b.W, b.H) / 2);
        if (radius <= 0)
        {
            // Square shapes stay crisp: no antialiasing.
            g.SmoothingMode = SmoothingMode.None;
            g.FillRectangle(brush, b.X, b.Y, b.W, b.H);
            return;
        }

        g.SmoothingMode = SmoothingMode.AntiAlias;
        int d = radius * 2;
        using var path = new GraphicsPath();
        path.AddArc(b.X, b.Y, d, d, 180, 90);
        path.AddArc(b.X + b.W - d, b.Y, d, d, 270, 90);
        path.AddArc(b.X + b.W - d, b.Y + b.H - d, d, d, 0, 90);
        path.AddArc(b.X, b.Y + b.H - d, d, d, 90, 90);
        path.CloseFigure();
        g.FillPath(brush, path);
    }

    static Color Rgb(int rgb) => Color.FromArgb(unchecked((int)0xFF000000) | rgb);
}
