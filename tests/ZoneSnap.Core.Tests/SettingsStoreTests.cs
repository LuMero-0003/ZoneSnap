using ZoneSnap.Core;

namespace ZoneSnap.Core.Tests;

public class SettingsStoreTests : IDisposable
{
    readonly string dir = Path.Combine(Path.GetTempPath(), "zonesnap-tests-" + Guid.NewGuid().ToString("N"));
    readonly string p;
    static readonly MonitorInfo A = new(@"\\.\DISPLAY1", new(0, 0, 1920, 1080), new(0, 0, 1920, 1040));
    static readonly MonitorInfo B = new(@"\\.\DISPLAY2", new(-1920, 0, 1920, 1080), new(-1920, 0, 1920, 1040));

    public SettingsStoreTests()
    {
        Directory.CreateDirectory(dir);
        p = Path.Combine(dir, "settings.json");
    }

    public void Dispose() => Directory.Delete(dir, true);

    [Fact]
    public void Load_missing_returns_defaults_without_warning()
    {
        var r = SettingsStore.Load(Path.Combine(dir, "none.json"));
        Assert.Null(r.Warning);
        Assert.Equal(4, r.Settings.Layouts.Count);
    }

    [Fact]
    public void Save_then_Load_roundtrips()
    {
        var s = Settings.CreateDefault();
        s.Assign("cfg", A.Id, "builtin-2x2");
        s.Hotkeys.Editor = "Ctrl+Shift+Z";
        s.Paused = true;
        SettingsStore.Save(p, s);
        var r = SettingsStore.Load(p);
        Assert.Null(r.Warning);
        Assert.Equal("builtin-2x2", r.Settings.LayoutFor("cfg", A.Id).Id);
        Assert.Equal("Ctrl+Shift+Z", r.Settings.Hotkeys.Editor);
        Assert.True(r.Settings.Paused);
        Assert.Equal(4, r.Settings.Layouts[3].Zones.Count);
        TestData.AssertRect(new RectD(0.6, 0.5, 0.4, 0.5), r.Settings.Layouts[2].Zones[2]);
    }

    [Fact]
    public void Save_creates_missing_directory()
    {
        var nested = Path.Combine(dir, "a", "b", "settings.json");
        SettingsStore.Save(nested, Settings.CreateDefault());
        Assert.True(File.Exists(nested));
    }

    [Fact]
    public void Load_corrupt_backs_up_and_warns()
    {
        File.WriteAllText(p, "{ not json");
        var r = SettingsStore.Load(p);
        Assert.NotNull(r.Warning);
        Assert.Equal(4, r.Settings.Layouts.Count);
        Assert.Single(Directory.GetFiles(dir, "*.bad-*"));
        Assert.False(File.Exists(p));
    }

    [Fact]
    public void Load_drops_invalid_zones_and_empty_layouts()
    {
        File.WriteAllText(p, """
        {"Version":1,"Layouts":[
          {"Id":"a","Name":"a","Zones":[{"X":0,"Y":0,"W":0.01,"H":1},{"X":0.5,"Y":0,"W":0.9,"H":1}]},
          {"Id":"b","Name":"b","Zones":[{"X":0,"Y":0,"W":0.5,"H":1},{"X":0.5,"Y":0,"W":0.5,"H":1}]}]}
        """);
        var r = SettingsStore.Load(p);
        Assert.Null(r.Warning);
        Assert.Equal("b", Assert.Single(r.Settings.Layouts).Id);
        Assert.Equal("Ctrl+Alt+E", r.Settings.Hotkeys.Editor);
    }

    [Fact]
    public void Load_with_no_usable_layouts_backs_up_and_warns()
    {
        File.WriteAllText(p, """{"Version":1,"Layouts":[]}""");
        var r = SettingsStore.Load(p);
        Assert.NotNull(r.Warning);
        Assert.Equal(4, r.Settings.Layouts.Count);
    }

    [Fact]
    public void Load_null_sections_get_defaults()
    {
        File.WriteAllText(p, """{"Layouts":[{"Id":"b","Name":"b","Zones":[{"X":0,"Y":0,"W":1,"H":1}]}],"Hotkeys":null,"Assignments":null}""");
        var s = SettingsStore.Load(p).Settings;
        Assert.NotNull(s.Hotkeys);
        Assert.Equal("b", s.LayoutFor("x", "y").Id);
    }

    [Fact]
    public void Snapping_needs_alt_by_default_and_the_shortcut_is_not_yet_made()
    {
        var s = Settings.CreateDefault();
        Assert.Equal("Alt", s.Hotkeys.SnapKey);
        Assert.False(s.StartMenuShortcutCreated);
    }

    [Fact]
    public void A_file_from_before_the_snap_key_existed_loads_with_alt()
    {
        string p = Path.Combine(Directory.CreateTempSubdirectory().FullName, "settings.json");
        File.WriteAllText(p, """{"Layouts":[{"Id":"b","Name":"b","Zones":[{"X":0,"Y":0,"W":1,"H":1}]}],"Hotkeys":{"BypassKey":"Ctrl"}}""");
        Assert.Equal("Alt", SettingsStore.Load(p).Settings.Hotkeys.SnapKey);
    }

    [Fact] public void LayoutFor_unknown_falls_back_to_first() => Assert.Equal("builtin-2col", Settings.CreateDefault().LayoutFor("x", "y").Id);

    [Fact]
    public void LayoutFor_deleted_layout_falls_back_to_first()
    {
        var s = Settings.CreateDefault();
        s.Assign("cfg", A.Id, "gone");
        Assert.Equal("builtin-2col", s.LayoutFor("cfg", A.Id).Id);
    }

    [Fact]
    public void CreateDefault_layouts_are_independent_copies()
    {
        var s = Settings.CreateDefault();
        s.Layouts[0].Zones.Clear();
        Assert.Equal(2, Settings.CreateDefault().Layouts[0].Zones.Count);
        Assert.Equal(2, BuiltInLayouts.All[0].Zones.Count);
    }

    [Fact] public void MonitorConfig_Key_is_order_independent() => Assert.Equal(MonitorConfig.Key(new[] { A, B }), MonitorConfig.Key(new[] { B, A }));
    [Fact] public void MonitorConfig_Key_changes_with_resolution() => Assert.NotEqual(MonitorConfig.Key(new[] { A }), MonitorConfig.Key(new[] { A with { Bounds = new(0, 0, 2560, 1440) } }));
    [Fact] public void MonitorConfig_Key_changes_with_monitor_count() => Assert.NotEqual(MonitorConfig.Key(new[] { A }), MonitorConfig.Key(new[] { A, B }));
}
