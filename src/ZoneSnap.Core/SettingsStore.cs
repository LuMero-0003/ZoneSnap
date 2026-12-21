using System.Text.Json;

namespace ZoneSnap.Core;

public sealed record LoadResult(Settings Settings, string? Warning);

public static class SettingsStore
{
    static readonly JsonSerializerOptions Options = new()
    {
        WriteIndented = true,
        Encoder = System.Text.Encodings.Web.JavaScriptEncoder.UnsafeRelaxedJsonEscaping,
    };

    /// <summary>Loads settings. A missing file gives defaults; an unreadable one is kept as "*.bad-timestamp" and defaults are returned with a warning.</summary>
    public static LoadResult Load(string path)
    {
        if (!File.Exists(path)) return new LoadResult(Settings.CreateDefault(), null);

        string? problem = null;
        try
        {
            var s = JsonSerializer.Deserialize<Settings>(File.ReadAllText(path), Options);
            if (s == null) problem = "설정 파일이 비어 있습니다";
            else
            {
                Normalize(s);
                if (s.Layouts.Count > 0) return new LoadResult(s, null);
                problem = "설정 파일에 사용할 수 있는 레이아웃이 없습니다";
            }
        }
        catch (JsonException ex)
        {
            problem = "설정 파일을 읽을 수 없습니다: " + ex.Message;
        }

        string backup = path + ".bad-" + DateTime.Now.ToString("yyyyMMddHHmmss");
        File.Move(path, backup, overwrite: true);
        return new LoadResult(Settings.CreateDefault(), $"{problem}. 기본 설정으로 시작합니다. 이전 파일: {Path.GetFileName(backup)}");
    }

    /// <summary>Writes atomically: a temp file in the same folder, then a replace.</summary>
    public static void Save(string path, Settings s)
    {
        string dir = Path.GetDirectoryName(Path.GetFullPath(path))!;
        Directory.CreateDirectory(dir);
        string tmp = path + ".tmp";
        File.WriteAllText(tmp, JsonSerializer.Serialize(s, Options));
        File.Move(tmp, path, overwrite: true);
    }

    static void Normalize(Settings s)
    {
        s.Layouts ??= new();
        s.Assignments ??= new();
        s.Hotkeys ??= new();
        s.Layouts.RemoveAll(l => l == null);
        foreach (var l in s.Layouts)
        {
            l.Zones ??= new();
            l.Zones.RemoveAll(z => !IsValid(z));
            l.Id ??= "";
            l.Name ??= "";
        }
        s.Layouts.RemoveAll(l => l.Zones.Count == 0 || l.Id.Length == 0);
    }

    static bool IsValid(RectD z)
    {
        const double eps = 1e-6;
        return double.IsFinite(z.X) && double.IsFinite(z.Y) && double.IsFinite(z.W) && double.IsFinite(z.H)
            && z.W >= LayoutOps.MinSize - eps && z.H >= LayoutOps.MinSize - eps
            && z.X >= -eps && z.Y >= -eps && z.Right <= 1 + eps && z.Bottom <= 1 + eps;
    }
}
