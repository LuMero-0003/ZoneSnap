using System.Windows;
using System.Windows.Media;
using Microsoft.Win32;

namespace ZoneSnap.App;

/// <summary>Every colour and font used by the windows, in one place. Values follow the visual design spec.</summary>
internal static class Theme
{
    public static bool IsDark { get; private set; }

    static Color Pick(string light, string dark) => C(IsDark ? dark : light);

    // The accent is a fixed blue, not the system accent, so contrast over arbitrary wallpapers stays predictable.
    public static Color Accent => Pick("#FF0067C0", "#FF60CDFF");
    public static Color AccentHover => Pick("#FF005DAE", "#FF76D6FF");
    public static Color AccentPressed => Pick("#FF004F96", "#FF4BB9EB");
    public static Color OnAccent => Pick("#FFFFFFFF", "#FF00344D");
    public static Color AccentSubtle => Pick("#FFE5F1FB", "#FF163B50");
    public static Color WindowSurface => Pick("#FFF3F3F3", "#FF202020");
    public static Color Surface => Pick("#FFFFFFFF", "#FF2B2B2B");
    public static Color SurfaceHover => Pick("#FFF5F5F5", "#FF363636");
    public static Color SurfacePressed => Pick("#FFEBEBEB", "#FF404040");
    public static Color InputSurface => Pick("#FFFFFFFF", "#FF323232");
    public static Color TextPrimary => Pick("#FF1A1A1A", "#FFF5F5F5");
    public static Color TextSecondary => Pick("#FF5C5C5C", "#FFC4C4C4");
    public static Color TextDisabled => Pick("#FF888888", "#FF929292");
    public static Color Border => Pick("#FFD6D6D6", "#FF484848");
    public static Color BorderStrong => Pick("#FF909090", "#FF858585");
    public static Color Danger => Pick("#FFC42B1C", "#FFFF99A4");
    public static Color DangerSubtle => Pick("#FFFDE7E9", "#FF44262B");
    public static double ShadowOpacity => IsDark ? 0.40 : 0.20;

    public static Color ThumbFrame => Pick("#FFE9EDF2", "#FF191F26");
    public static Color ThumbZoneFill => Pick("#FFBDD7ED", "#FF365B76");
    public static Color ThumbZoneStroke => Pick("#FF668DAE", "#FF719AB8");
    public static Color ThumbZoneSelectedFill => Pick("#FF74B8EF", "#FF377DA2");

    // Drawn over arbitrary screen content, so identical in light and dark.
    public static readonly Color ZoneFill = C("#241683D8");
    public static readonly Color ZoneOutline = C("#FFE1F3FF");
    public static readonly Color ZoneBacking = C("#CC102338");
    public static readonly Color ZoneHighlightFill = C("#661683D8");
    public static readonly Color ZoneHighlightOutline = C("#FF83D3FF");
    public static readonly Color ZoneHighlightBacking = C("#E6102338");
    public static readonly Color PlateFill = C("#F21B2633");
    public static readonly Color PlateBorder = C("#806F91AB");
    public static readonly Color PlateHoverFill = C("#FF24394D");
    public static readonly Color PlateText = C("#FFFFFFFF");
    public static readonly Color PlateTextSecondary = C("#FFD0DEEB");
    public static readonly Color PlateHighlightFill = C("#FF0067C0");
    public static readonly Color PlateHighlightBorder = C("#FFB9E6FF");

    public static readonly Color EditorBackdrop = C("#800B1420");
    public static readonly Color EditorZoneFill = C("#301683D8");
    public static readonly Color EditorZoneBorder = C("#B3D8EEFF");
    public static readonly Color EditorZoneHoverFill = C("#501683D8");
    public static readonly Color EditorZoneHoverBorder = C("#FFB9E6FF");
    public static readonly Color EditorEdge = C("#FFB9D8ED");
    public static readonly Color EditorEdgeBacking = C("#CC102338");
    public static readonly Color EditorEdgeHover = C("#FF83D3FF");
    public static readonly Color EditorEdgeDrag = C("#FFFFFFFF");
    public static readonly Color EditorEdgeDragBacking = C("#FF0067C0");
    public static readonly Color EditorPreview = C("#FFFFFFFF");
    public static readonly Color EditorPreviewBacking = C("#B3102338");
    public static readonly Color EditorReject = C("#FFFF8995");

    public static readonly FontFamily Font = new("Segoe UI Variable Text, Segoe UI, Malgun Gothic");
    public static readonly FontFamily DisplayFont = new("Segoe UI Variable Display, Segoe UI, Malgun Gothic");
    public static readonly FontFamily IconFont = new("Segoe Fluent Icons, Segoe MDL2 Assets");

    public static SolidColorBrush Brush(Color c)
    {
        var b = new SolidColorBrush(c);
        b.Freeze();
        return b;
    }

    public static Pen Pen(Color c, double thickness)
    {
        var p = new Pen(Brush(c), thickness);
        p.Freeze();
        return p;
    }

    public static Color C(string hex) => (Color)ColorConverter.ConvertFromString(hex);

    /// <summary>Reads the system light/dark setting and publishes the palette as application resources for Styles.xaml.</summary>
    public static void Apply(Application app)
    {
        IsDark = ReadDword("AppsUseLightTheme", 1) == 0;
        var r = app.Resources;
        r["Accent"] = Brush(Accent); r["AccentHover"] = Brush(AccentHover); r["AccentPressed"] = Brush(AccentPressed);
        r["OnAccent"] = Brush(OnAccent); r["AccentSubtle"] = Brush(AccentSubtle);
        r["WindowSurface"] = Brush(WindowSurface); r["Surface"] = Brush(Surface);
        r["SurfaceHover"] = Brush(SurfaceHover); r["SurfacePressed"] = Brush(SurfacePressed); r["InputSurface"] = Brush(InputSurface);
        r["TextPrimary"] = Brush(TextPrimary); r["TextSecondary"] = Brush(TextSecondary); r["TextDisabled"] = Brush(TextDisabled);
        r["Border"] = Brush(Border); r["BorderStrong"] = Brush(BorderStrong);
        r["Danger"] = Brush(Danger); r["DangerSubtle"] = Brush(DangerSubtle);
        r["UiFont"] = Font; r["IconFont"] = IconFont;
    }

    public static bool TaskbarIsDark() => ReadDword("SystemUsesLightTheme", 0) == 0;

    static int ReadDword(string name, int fallback)
    {
        using var k = Registry.CurrentUser.OpenSubKey(@"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize");
        return k?.GetValue(name) is int v ? v : fallback;
    }
}
