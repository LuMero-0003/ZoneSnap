# ZoneSnap 1단계 Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** 화면을 구역으로 나눠두고 창을 드래그/단축키로 구역에 맞춰 넣는 Windows 트레이 프로그램의 1단계(핵심 기능)를 만든다.

**Architecture:** 순수 계산(구역 기하, 레이아웃 연산, 설정 직렬화)은 UI·OS 의존이 없는 `ZoneSnap.Core`에 두고 단위 테스트한다. `ZoneSnap.App`(WPF)은 Win32 훅/창 제어/오버레이/편집기를 맡고 Core를 호출만 한다.

**Tech Stack:** .NET 11 (`net11.0` / `net11.0-windows`), C#, WPF + WinForms `NotifyIcon`, Win32 P/Invoke, xUnit.

**Spec:** `docs/superpowers/specs/2026-12-22-zonesnap-design.md`

## Global Constraints

- 앱 프로젝트에는 외부 NuGet 패키지를 넣지 않는다 (테스트 프로젝트의 xUnit만 예외).
- 구역 좌표는 모니터 작업 영역 대비 비율(0~1) `RectD`로 저장한다. 픽셀 변환은 배치 직전에만 한다.
- Per-Monitor V2 DPI 인식 (`app.manifest`).
- 저수준 **마우스** 훅은 쓰지 않는다. 저수준 키보드 훅은 `Win+방향키` 전용이며 콜백에서 즉시 반환한다(작업은 Dispatcher로 넘김).
- 빈 `catch` 금지. 실패는 로그(`%APPDATA%\ZoneSnap\zonesnap.log`)에 남기거나 호출자에 반환한다.
- 설정 파일: `%APPDATA%\ZoneSnap\settings.json`.
- 기본 단축키: 편집기 `Ctrl+Alt+E`, 레이아웃 선택 `Ctrl+Alt+L`, 구역 직행 `Ctrl+Alt+1~9`, 이동 `Win+←/→/↑/↓`, 스냅 우회 `Alt`.
- 구역 최소 크기: 가로·세로 각각 비율 `0.05`.
- 각 Task 끝에 로컬 git commit (원격 push 없음).

## Review Focus

1. **최대화/전체 화면 창을 드래그** → 최대화 창은 Windows가 먼저 복원한 뒤 이동시킨다. 스냅 시 `ShowWindow(SW_RESTORE)` 후 배치해야 하며, 전체 화면(테두리 없는 모니터 크기) 창은 건드리지 않는다. (Task 6)
2. **크기 조절이 안 되는 창(대화상자 등)** → `WS_THICKFRAME` 없는 창은 스냅 대상에서 제외, 오버레이도 띄우지 않는다. (Task 6, 7)
3. **관리자 권한 창** → `SetWindowPos` 실패 시 예외 없이 `false` 반환 + 로그 1줄. (Task 6)
4. **깨진/구버전 settings.json** → 파일을 `.bad-<timestamp>`로 보존하고 기본값으로 시작, 트레이 풍선으로 알림. (Task 4, 5)
5. **음수 좌표 모니터·혼합 DPI·드래그 중 모니터 분리** → 좌표 변환은 `PixelRect` 기준 정수 연산, 모니터 목록은 드래그 시작 시와 `WM_DISPLAYCHANGE` 때 갱신. 대상 모니터가 사라지면 스냅 취소. (Task 2, 5, 7)

---

## File Structure

```
ZoneSnap.sln
src/ZoneSnap.Core/
  Geometry.cs        RectD, PixelRect, Orientation, Direction
  Layout.cs          Layout, BuiltInLayouts
  ZoneQuery.cs       HitTest, Union, Neighbor, Nearest
  LayoutOps.cs       Split, FindEdges, MoveEdge, MergeAt, SnapValue
  Settings.cs        Settings, HotkeySettings, MonitorInfo, MonitorConfig
  SettingsStore.cs   Load/Save
src/ZoneSnap.App/
  app.manifest, App.xaml(.cs)
  Native/Win32.cs          P/Invoke 선언만
  Log.cs
  MonitorService.cs        모니터 열거, 변경 알림
  WindowMover.cs           창 필터, 배치, 원래 크기 기억
  DragWatcher.cs           WinEvent 훅 + 폴링
  OverlayWindow.xaml(.cs)  드래그 중 구역 표시
  HotkeyService.cs         RegisterHotKey
  WinArrowHook.cs          저수준 키보드 훅
  ZoneController.cs        위 부품들을 잇는 중심 (현재 레이아웃 조회, 스냅/이동 명령)
  TrayIcon.cs
  PickerWindow.xaml(.cs)   레이아웃 빠른 선택
  EditorWindow.xaml(.cs)   구역 편집기
  SettingsWindow.xaml(.cs)
  Autostart.cs
tests/ZoneSnap.Core.Tests/
  ZoneQueryTests.cs, LayoutOpsTests.cs, SettingsStoreTests.cs, BuiltInLayoutsTests.cs
```

---

### Task 1: 솔루션 뼈대 + 기하 타입 + 기본 레이아웃

**Files:**
- Create: `ZoneSnap.sln`, `src/ZoneSnap.Core/ZoneSnap.Core.csproj`, `src/ZoneSnap.Core/Geometry.cs`, `src/ZoneSnap.Core/Layout.cs`, `tests/ZoneSnap.Core.Tests/ZoneSnap.Core.Tests.csproj`, `tests/ZoneSnap.Core.Tests/BuiltInLayoutsTests.cs`, `.gitignore`

**Interfaces — Produces:**
```csharp
namespace ZoneSnap.Core;
public readonly record struct RectD(double X, double Y, double W, double H) {
    public double Right { get; }  public double Bottom { get; }
    public double CenterX { get; } public double CenterY { get; }
    public PixelRect ToPixels(PixelRect area);   // 반올림, 인접 구역 사이 틈/겹침이 없도록 Left/Right를 각각 반올림한 뒤 폭 계산
}
public readonly record struct PixelRect(int X, int Y, int W, int H) { public int Right {get;} public int Bottom {get;} public bool Contains(int x,int y); }
public enum Orientation { Vertical, Horizontal }   // 선의 방향. Vertical = 세로선(좌우로 나눔)
public enum Direction { Left, Right, Up, Down }
public sealed class Layout { public string Id {get;set;} public string Name {get;set;} public List<RectD> Zones {get;set;} }
public static class BuiltInLayouts { public static IReadOnlyList<Layout> All { get; } }
```
기본 레이아웃 Id/이름: `builtin-2col`/"2분할", `builtin-3col`/"3분할", `builtin-wide-left`/"좌 넓게 + 우 2단"(좌 0.6, 우 0.4를 위아래 반), `builtin-2x2`/"2x2".

- [ ] **Step 1:** `git init`, `dotnet new sln -n ZoneSnap`, `dotnet new classlib`(Core, `net11.0`, Nullable enable), `dotnet new xunit`(Tests), 참조 연결, `dotnet new gitignore`.
- [ ] **Step 2: 실패하는 테스트 작성**
```csharp
[Fact] public void All_layouts_tile_unit_square() {
    foreach (var l in BuiltInLayouts.All) {
        Assert.Equal(1.0, l.Zones.Sum(z => z.W * z.H), 9);
        Assert.All(l.Zones, z => Assert.True(z.X >= 0 && z.Y >= 0 && z.Right <= 1 + 1e-9 && z.Bottom <= 1 + 1e-9));
    }
}
[Fact] public void Has_four_builtins_with_expected_zone_counts() =>
    Assert.Equal(new[]{2,3,3,4}, BuiltInLayouts.All.Select(l => l.Zones.Count));
[Fact] public void ToPixels_adjacent_zones_share_edge_on_odd_width() {
    var area = new PixelRect(-1921, 0, 1921, 1040);
    var a = new RectD(0,0,0.5,1).ToPixels(area); var b = new RectD(0.5,0,0.5,1).ToPixels(area);
    Assert.Equal(a.Right, b.X); Assert.Equal(area.X, a.X); Assert.Equal(area.Right, b.Right);
}
```
- [ ] **Step 3:** `dotnet test` → 컴파일 실패 확인.
- [ ] **Step 4:** `Geometry.cs`, `Layout.cs` 구현.
- [ ] **Step 5:** `dotnet test` → PASS 3.
- [ ] **Step 6:** Commit `scaffold solution, geometry types, built-in layouts`.

### Task 2: ZoneQuery (좌표→구역, 이웃 찾기)

**Files:** Create `src/ZoneSnap.Core/ZoneQuery.cs`, `tests/ZoneSnap.Core.Tests/ZoneQueryTests.cs`

**Interfaces — Produces:**
```csharp
public static class ZoneQuery {
    // (x,y)를 tol만큼 부풀린 구역들 중 포함하는 것 전부의 인덱스(오름차순). 아무것도 없으면 빈 목록.
    public static IReadOnlyList<int> HitTest(IReadOnlyList<RectD> zones, double x, double y, double tolX, double tolY);
    public static RectD Union(IReadOnlyList<RectD> zones, IReadOnlyList<int> indices);   // 경계 상자
    // dir 방향에 있고 수직축으로 겹치는 구역 중 가장 가까운 것. 동률이면 겹침이 큰 쪽. 없으면 null.
    public static int? Neighbor(IReadOnlyList<RectD> zones, int current, Direction dir);
    // window와 겹치는 면적이 가장 큰 구역. 겹침이 없으면 중심 거리가 가장 가까운 구역. zones가 비면 -1.
    public static int Nearest(IReadOnlyList<RectD> zones, RectD window);
    // 모니터 가장자리에서 dir 방향으로 들어올 때의 진입 구역: 반대쪽 가장자리에 붙은 구역 중 along(0~1)에 가장 가까운 것.
    public static int EntryZone(IReadOnlyList<RectD> zones, Direction dir, double along);
}
```

- [ ] **Step 1: 실패하는 테스트** (`W = builtin-wide-left` 구역: 0=좌, 1=우상, 2=우하)
```csharp
[Fact] public void HitTest_center_returns_single() => Assert.Equal(new[]{0}, ZoneQuery.HitTest(W, 0.3, 0.5, 0.02, 0.02));
[Fact] public void HitTest_near_vertical_border_returns_both() => Assert.Equal(new[]{0,1}, ZoneQuery.HitTest(W, 0.59, 0.2, 0.02, 0.02));
[Fact] public void HitTest_near_triple_point_returns_three() => Assert.Equal(new[]{0,1,2}, ZoneQuery.HitTest(W, 0.6, 0.5, 0.02, 0.02));
[Fact] public void HitTest_outside_returns_empty() => Assert.Empty(ZoneQuery.HitTest(W, 1.5, 0.5, 0.02, 0.02));
[Fact] public void Union_of_right_column() => Assert.Equal(new RectD(0.6,0,0.4,1), ZoneQuery.Union(W, new[]{1,2}));  // 정밀도 1e-9 비교 헬퍼 사용
[Fact] public void Neighbor_right_of_left_prefers_larger_overlap_then_lower_index() => Assert.Equal(1, ZoneQuery.Neighbor(W, 0, Direction.Right));
[Fact] public void Neighbor_down_from_top_right() => Assert.Equal(2, ZoneQuery.Neighbor(W, 1, Direction.Down));
[Fact] public void Neighbor_none_at_edge() => Assert.Null(ZoneQuery.Neighbor(W, 0, Direction.Left));
[Fact] public void Neighbor_requires_perpendicular_overlap() { // 2x2: 좌상(0)에서 Down은 좌하이지 우하가 아님
    var g = BuiltInLayouts.All[3].Zones; Assert.Equal(2, ZoneQuery.Neighbor(g, 0, Direction.Down)); }
[Fact] public void Nearest_picks_max_overlap() => Assert.Equal(2, ZoneQuery.Nearest(W, new RectD(0.55,0.6,0.4,0.3)));
[Fact] public void Nearest_empty_is_minus_one() => Assert.Equal(-1, ZoneQuery.Nearest(Array.Empty<RectD>(), new RectD(0,0,1,1)));
[Fact] public void EntryZone_moving_right_enters_leftmost() => Assert.Equal(0, ZoneQuery.EntryZone(W, Direction.Right, 0.9));
[Fact] public void EntryZone_moving_left_enters_right_column_by_along() => Assert.Equal(2, ZoneQuery.EntryZone(W, Direction.Left, 0.9));
```
- [ ] **Step 2:** 실패 확인 → **Step 3:** 구현 → **Step 4:** `dotnet test` PASS → **Step 5:** Commit `add ZoneQuery`.

### Task 3: LayoutOps (분할·경계 이동·병합)

**Files:** Create `src/ZoneSnap.Core/LayoutOps.cs`, `tests/ZoneSnap.Core.Tests/LayoutOpsTests.cs`

**Interfaces — Produces:**
```csharp
public readonly record struct Edge(Orientation Orientation, double Pos, double Start, double End);
public static class LayoutOps {
    public const double MinSize = 0.05;
    // zones[index]를 선 방향 o, 절대 좌표 at에서 둘로. 조각이 MinSize 미만이면 원본과 같은 내용의 새 목록 반환. 앞 조각이 index 자리에, 뒤 조각이 index+1에.
    public static List<RectD> Split(IReadOnlyList<RectD> zones, int index, Orientation o, double at);
    // 내부 경계선들. 같은 직선 위에서 이어지는 조각은 하나의 최대 선분으로 합친다. 화면 바깥 테두리는 제외.
    public static IReadOnlyList<Edge> FindEdges(IReadOnlyList<RectD> zones);
    // e에 닿은 양쪽 구역의 변을 newPos로. 어느 구역도 MinSize 미만이 되지 않게 newPos를 clamp.
    public static List<RectD> MoveEdge(IReadOnlyList<RectD> zones, Edge e, double newPos);
    // 선 방향 o, 위치 pos, 선 위의 점 along에서 맞닿은 두 구역의 합이 정확히 사각형이면 병합. 아니면 null.
    public static List<RectD>? MergeAt(IReadOnlyList<RectD> zones, Orientation o, double pos, double along);
    public static double SnapValue(double v, IEnumerable<double> candidates, double tol);   // tol 안의 가장 가까운 후보, 없으면 v
}
```
부동소수 비교 허용 오차 `1e-6`.

- [ ] **Step 1: 실패하는 테스트**
```csharp
static readonly List<RectD> One = new(){ new(0,0,1,1) };
[Fact] public void Split_vertical() => AssertRects(new RectD[]{ new(0,0,0.3,1), new(0.3,0,0.7,1) }, LayoutOps.Split(One, 0, Orientation.Vertical, 0.3));
[Fact] public void Split_horizontal() => AssertRects(new RectD[]{ new(0,0,1,0.5), new(0,0.5,1,0.5) }, LayoutOps.Split(One, 0, Orientation.Horizontal, 0.5));
[Fact] public void Split_too_small_is_noop() => AssertRects(One, LayoutOps.Split(One, 0, Orientation.Vertical, 0.02));
[Fact] public void FindEdges_2x2_has_two_full_length_edges() {
    var e = LayoutOps.FindEdges(Grid2x2);
    Assert.Equal(2, e.Count);
    Assert.Contains(e, x => x.Orientation==Orientation.Vertical && Near(x.Pos,0.5) && Near(x.Start,0) && Near(x.End,1));
    Assert.Contains(e, x => x.Orientation==Orientation.Horizontal && Near(x.Pos,0.5) && Near(x.Start,0) && Near(x.End,1)); }
[Fact] public void FindEdges_wide_left_has_partial_horizontal_edge() =>
    Assert.Contains(LayoutOps.FindEdges(WideLeft), x => x.Orientation==Orientation.Horizontal && Near(x.Start,0.6) && Near(x.End,1));
[Fact] public void MoveEdge_resizes_all_touching_zones_and_preserves_area() {
    var e = LayoutOps.FindEdges(WideLeft).Single(x => x.Orientation==Orientation.Vertical);
    var r = LayoutOps.MoveEdge(WideLeft, e, 0.5);
    AssertRects(new RectD[]{ new(0,0,0.5,1), new(0.5,0,0.5,0.5), new(0.5,0.5,0.5,0.5) }, r); }
[Fact] public void MoveEdge_clamps_to_min_size() {
    var e = LayoutOps.FindEdges(WideLeft).Single(x => x.Orientation==Orientation.Vertical);
    Assert.Equal(0.95, LayoutOps.MoveEdge(WideLeft, e, 0.999)[0].W, 6); }
[Fact] public void MergeAt_2x2_top_half() {
    var r = LayoutOps.MergeAt(Grid2x2, Orientation.Vertical, 0.5, 0.25)!;
    Assert.Equal(3, r.Count); Assert.Contains(r, z => Near(z.W,1) && Near(z.H,0.5) && Near(z.Y,0)); }
[Fact] public void MergeAt_non_rectangular_returns_null() => Assert.Null(LayoutOps.MergeAt(WideLeft, Orientation.Vertical, 0.6, 0.25));
[Fact] public void MergeAt_last_edge_leaves_single_zone() => Assert.Single(LayoutOps.MergeAt(LayoutOps.Split(One,0,Orientation.Vertical,0.5), Orientation.Vertical, 0.5, 0.5)!);
[Fact] public void SnapValue_snaps_within_tol_only() { Assert.Equal(0.5, LayoutOps.SnapValue(0.507, new[]{0.5,0.25}, 0.01)); Assert.Equal(0.52, LayoutOps.SnapValue(0.52, new[]{0.5}, 0.01)); }
```
- [ ] **Step 2:** 실패 확인 → **Step 3:** 구현 → **Step 4:** PASS → **Step 5:** Commit `add LayoutOps`.

### Task 4: 설정 모델 + 저장소

**Files:** Create `src/ZoneSnap.Core/Settings.cs`, `src/ZoneSnap.Core/SettingsStore.cs`, `tests/ZoneSnap.Core.Tests/SettingsStoreTests.cs`

**Interfaces — Produces:**
```csharp
public sealed record MonitorInfo(string Id, PixelRect Bounds, PixelRect WorkArea);   // Id = 장치 이름 (\\.\DISPLAY1)
public static class MonitorConfig { public static string Key(IEnumerable<MonitorInfo> monitors); }   // Id순 정렬, "Id:WxH@X,Y"를 '|'로 연결
public sealed class HotkeySettings {
    public string Editor {get;set;} = "Ctrl+Alt+E"; public string Picker {get;set;} = "Ctrl+Alt+L";
    public string ZoneNumberModifiers {get;set;} = "Ctrl+Alt"; public bool OverrideWinArrows {get;set;} = true;
    public string BypassKey {get;set;} = "Alt"; }
public sealed class Settings {
    public int Version {get;set;} = 1;
    public List<Layout> Layouts {get;set;}                       // 기본값: BuiltInLayouts.All의 깊은 복사
    public Dictionary<string, Dictionary<string,string>> Assignments {get;set;}   // configKey → monitorId → layoutId
    public HotkeySettings Hotkeys {get;set;}
    public bool Paused {get;set;}
    public static Settings CreateDefault();
    public Layout LayoutFor(string configKey, string monitorId);   // 지정이 없거나 Id가 사라졌으면 Layouts[0]
    public void Assign(string configKey, string monitorId, string layoutId);
}
public sealed record LoadResult(Settings Settings, string? Warning);
public static class SettingsStore {
    public static LoadResult Load(string path);    // 없음→기본값. 파싱 실패/Layouts 비어 있음→원본을 path+".bad-yyyyMMddHHmmss"로 이동, 기본값, Warning 설정
    public static void Save(string path, Settings s);   // 임시 파일에 쓰고 File.Move(overwrite)로 교체, 들여쓰기 JSON
}
```
`System.Text.Json` 사용. Load 후 각 Layout에서 `MinSize` 미만이거나 0~1 밖인 구역은 버리고, 구역이 0개가 된 레이아웃은 제거한다.

- [ ] **Step 1: 실패하는 테스트** (임시 디렉터리 사용)
```csharp
[Fact] public void Load_missing_returns_defaults_without_warning() { var r = SettingsStore.Load(P("none.json")); Assert.Null(r.Warning); Assert.Equal(4, r.Settings.Layouts.Count); }
[Fact] public void Save_then_Load_roundtrips() { var s = Settings.CreateDefault(); s.Assign("cfg","\\\\.\\DISPLAY1","builtin-2x2"); s.Hotkeys.Editor="Ctrl+Shift+Z";
    SettingsStore.Save(p, s); var r = SettingsStore.Load(p).Settings;
    Assert.Equal("builtin-2x2", r.LayoutFor("cfg","\\\\.\\DISPLAY1").Id); Assert.Equal("Ctrl+Shift+Z", r.Hotkeys.Editor); }
[Fact] public void Load_corrupt_backs_up_and_warns() { File.WriteAllText(p, "{ not json"); var r = SettingsStore.Load(p);
    Assert.NotNull(r.Warning); Assert.Equal(4, r.Settings.Layouts.Count); Assert.Single(Directory.GetFiles(dir, "*.bad-*")); }
[Fact] public void Load_drops_invalid_zones_and_empty_layouts() { /* Layouts: [{zones:[{X:0,Y:0,W:0.01,H:1}]}, 정상 2분할] → Layouts.Count==1 */ }
[Fact] public void LayoutFor_unknown_falls_back_to_first() => Assert.Equal("builtin-2col", Settings.CreateDefault().LayoutFor("x","y").Id);
[Fact] public void MonitorConfig_Key_is_order_independent() => Assert.Equal(MonitorConfig.Key(new[]{A,B}), MonitorConfig.Key(new[]{B,A}));
[Fact] public void MonitorConfig_Key_changes_with_resolution() => Assert.NotEqual(MonitorConfig.Key(new[]{A}), MonitorConfig.Key(new[]{A with { Bounds = new(0,0,2560,1440) }}));
```
- [ ] **Step 2:** 실패 확인 → **Step 3:** 구현 → **Step 4:** PASS → **Step 5:** Commit `add settings model and store`.

### Task 5: 앱 껍데기 (트레이, 단일 인스턴스, 모니터, 자동 시작)

**Files:** Create `src/ZoneSnap.App/ZoneSnap.App.csproj`, `app.manifest`, `App.xaml(.cs)`, `Native/Win32.cs`, `Log.cs`, `MonitorService.cs`, `TrayIcon.cs`, `Autostart.cs`, `ZoneController.cs`

csproj: `WinExe`, `net11.0-windows`, `UseWPF`, `UseWindowsForms`, `AssemblyName=ZoneSnap`, `ApplicationManifest`, Core 참조. `App.xaml`은 `ShutdownMode="OnExplicitShutdown"`, StartupUri 없음.

**Interfaces — Produces:**
```csharp
static class Log { public static void Write(string message); public static void Error(string context, Exception ex); }
sealed class MonitorService {
    public IReadOnlyList<MonitorInfo> Monitors { get; }      // EnumDisplayMonitors + GetMonitorInfo(MONITORINFOEX)
    public string ConfigKey { get; }
    public MonitorInfo? FromPoint(int x, int y);
    public MonitorInfo? Adjacent(MonitorInfo from, Direction dir);   // dir 방향에 있고 수직축으로 겹치는 가장 가까운 모니터
    public void Refresh();
    public event Action? Changed;     // 숨은 메시지 창에서 WM_DISPLAYCHANGE / WM_SETTINGCHANGE(작업 영역) 수신 시 Refresh 후 발생
}
static class Autostart { public static bool IsEnabled(); public static void Set(bool enabled); }   // HKCU\...\Run 값 "ZoneSnap" = "\"<exe 경로>\""
sealed class ZoneController {
    public ZoneController(Settings settings, string settingsPath, MonitorService monitors);
    public Settings Settings { get; }
    public Layout LayoutFor(MonitorInfo m);
    public void SetLayout(MonitorInfo m, string layoutId);    // Assign + Save + LayoutsChanged
    public void Save();
    public event Action? LayoutsChanged;
}
sealed class TrayIcon : IDisposable { public TrayIcon(ZoneController c, MonitorService m); public void ShowBalloon(string text);
    public event Action? EditRequested, PickerRequested, SettingsRequested, ExitRequested; }
```
트레이 메뉴(위→아래): `구역 편집`, `레이아웃` ▸ (모니터가 2대 이상이면 모니터별 하위 메뉴, 현재 선택에 체크), `일시 정지`(체크), `설정…`, `Windows 시작 시 실행`(체크), `종료`.
아이콘은 코드로 그린 16/32px 비트맵(둥근 사각형 안에 세로 분할선)을 `Icon.FromHandle`로 사용 — 별도 .ico 파일 없음.

- [ ] **Step 1:** 프로젝트 생성, sln 추가, 매니페스트에 `<dpiAwareness>PerMonitorV2</dpiAwareness>`.
- [ ] **Step 2:** `App.OnStartup`: 이름 있는 `Mutex`("ZoneSnap.SingleInstance")로 중복 실행 시 즉시 종료 → `SettingsStore.Load` → Warning 있으면 풍선 → 서비스 생성 → 트레이 표시. `DispatcherUnhandledException`은 `Log.Error` 후 풍선.
- [ ] **Step 3:** 나머지 파일 구현.
- [ ] **Step 4: 확인** — `dotnet build` 경고 0·오류 0. `dotnet run --project src/ZoneSnap.App` 실행 → 트레이 아이콘 보임, 메뉴에서 레이아웃 체크 변경 후 `settings.json`의 `Assignments` 반영, 두 번째 실행은 바로 종료, `종료` 후 프로세스 없음.
- [ ] **Step 5:** Commit `add tray app shell, monitor service, autostart`.

### Task 6: WindowMover (창 필터·배치·원래 크기 복원)

**Files:** Create `src/ZoneSnap.App/WindowMover.cs`; Modify `Native/Win32.cs`

**Interfaces — Produces:**
```csharp
sealed class WindowMover {
    public static bool IsSnappable(IntPtr hwnd);
    // 보이는 최상위 창, WS_THICKFRAME 있음, WS_EX_TOOLWINDOW 아님, cloaked 아님, 자기 프로세스 아님,
    // 창 사각형이 모니터 Bounds와 같으면서 WS_CAPTION이 없는(전체 화면) 창 아님.
    public bool Snap(IntPtr hwnd, PixelRect target);
    // 최대화면 SW_RESTORE 먼저. 스냅 전 크기를 기억(이미 기억된 창이면 덮어쓰지 않음).
    // GetWindowRect와 DWMWA_EXTENDED_FRAME_BOUNDS의 차이만큼 target을 바깥으로 넓혀 SetWindowPos(SWP_NOZORDER|SWP_NOACTIVATE).
    // DPI가 다른 모니터로 옮길 때는 SetWindowPos를 두 번 호출(첫 호출 후 프레임 차이를 다시 계산).
    // 실패 시 false + Log.Write.
    public bool TryGetOriginalSize(IntPtr hwnd, out int w, out int h);
    public void Forget(IntPtr hwnd);
    public PixelRect VisibleRect(IntPtr hwnd);      // EXTENDED_FRAME_BOUNDS
}
```
- [ ] **Step 1:** 구현. 기억 사전은 스냅할 때마다 `IsWindow`가 false인 항목을 정리.
- [ ] **Step 2: 확인(임시 코드)** — `App.OnStartup`에 임시로 "3초 뒤 포그라운드 창을 주 모니터 `builtin-2col` 구역 0에 Snap" 타이머를 넣고 실행. 메모장: 화면 왼쪽 절반에 **눈에 보이는 틈 없이** 맞음. 최대화된 메모장: 복원 후 맞음. 관리자 권한 PowerShell 창: 움직이지 않고 로그 1줄, 예외 없음. 확인 후 임시 코드 제거.
- [ ] **Step 3:** Commit `add WindowMover`.

### Task 7: 드래그 스냅 (DragWatcher + OverlayWindow)

**Files:** Create `src/ZoneSnap.App/DragWatcher.cs`, `OverlayWindow.xaml(.cs)`; Modify `ZoneController.cs`, `App.xaml.cs`

**Interfaces — Produces:**
```csharp
sealed class DragWatcher : IDisposable {
    public event Action<IntPtr>? Started;            // 스냅 가능한 창의 이동 시작
    public event Action<IntPtr, int, int>? Moved;    // 커서 화면 좌표, 약 16ms 주기(DispatcherTimer)
    public event Action<IntPtr, bool>? Ended;        // bool cancelled
}
sealed partial class OverlayWindow : Window {
    public OverlayWindow(MonitorInfo monitor);
    public void ShowZones(IReadOnlyList<RectD> zones);
    public void Highlight(IReadOnlyList<int> indices);   // 빈 목록 = 강조 없음
    public void HideZones();
}
```
동작 규칙:
- `SetWinEventHook(EVENT_SYSTEM_MOVESIZESTART..END, WINEVENT_OUTOFCONTEXT)`. 시작 시 `IsSnappable` 아니면 무시.
- 시작 시 창 크기를 기록. 폴링 중 크기가 시작과 달라지면(±2px 초과) 크기 조절로 판정 → 오버레이 숨기고 이 드래그는 끝까지 무시. 단, 아래 "원래 크기 복원"으로 우리가 바꾼 경우는 기준 크기를 갱신.
- 원래 크기 복원: 시작한 창이 `TryGetOriginalSize`에 있으면, 커서가 처음 8px 이상 움직였을 때 원래 크기로 `SetWindowPos`(커서의 창 내 가로 비율 유지, 세로 오프셋 유지) 후 `Forget`.
- 오버레이: 모니터마다 1개를 앱 시작 시 미리 만들어 숨겨 둔다(`MonitorService.Changed` 때 다시 만듦). `WindowStyle=None, AllowsTransparency, Topmost, ShowInTaskbar=false, ShowActivated=false`, 확장 스타일 `WS_EX_TRANSPARENT|WS_EX_NOACTIVATE|WS_EX_TOOLWINDOW`. 위치/크기는 WorkArea 픽셀을 `SetWindowPos`로 직접 지정(WPF DIP 변환에 의존하지 않음).
- 드래그 중에는 커서가 있는 모니터의 오버레이만 표시. 구역마다 번호(1부터) 표시.
- HitTest 허용 오차: 가로·세로 각각 20px(해당 모니터 96DPI 기준, DPI 배율 적용)를 비율로 환산.
- `BypassKey`가 눌려 있거나(`GetAsyncKeyState`) `Settings.Paused`면 오버레이 숨김, 놓아도 스냅 안 함.
- 종료(취소 아님) 시 마지막 HitTest가 비어 있지 않으면 `Union`→`ToPixels(WorkArea)`→`Snap`. Esc 취소는 `GetAsyncKeyState(VK_ESCAPE)`로 판정해 스냅하지 않음.
- 종료 시점에 대상 모니터가 `MonitorService.Monitors`에 없으면 스냅하지 않음.

- [ ] **Step 1:** 구현.
- [ ] **Step 2: 확인** — 실행 후: 메모장을 끌면 구역이 즉시 보이고 놓으면 맞음 / 경계 근처에서 두 구역이 함께 강조되고 합쳐진 크기로 맞음 / `Alt` 누르면 구역이 사라지고 자유 이동 / 창 모서리로 크기 조절 시 오버레이가 뜨지 않음 / 스냅된 창을 다시 끌면 원래 크기로 복원 / `일시 정지` 체크 시 아무 일도 없음 / "실행"(Win+R) 대화상자를 끌면 오버레이 없음 / 드래그 중 작업 관리자에서 ZoneSnap CPU가 한 자릿수 %.
- [ ] **Step 3:** Commit `add drag-to-snap with overlay`.

### Task 8: 키보드 (구역 직행, Win+방향키)

**Files:** Create `src/ZoneSnap.App/HotkeyService.cs`, `WinArrowHook.cs`; Modify `ZoneController.cs`, `App.xaml.cs`

**Interfaces — Produces:**
```csharp
sealed class HotkeyService : IDisposable {
    public static bool TryParse(string text, out uint modifiers, out uint vk);   // "Ctrl+Alt+E", "Ctrl+Shift+F1" 등. 수정자: Ctrl, Alt, Shift, Win
    public bool Register(string name, string hotkey, Action handler);   // 실패(다른 앱이 점유, 파싱 불가) 시 false
    public void UnregisterAll();
}
sealed class WinArrowHook : IDisposable { public WinArrowHook(Action<Direction> onArrow); public bool Enabled { get; set; } }
// ZoneController 추가:
public void SendActiveWindowToZone(int zoneIndex);     // 포그라운드 창이 있는 모니터의 레이아웃 기준. 범위 밖이면 무시
public void MoveActiveWindow(Direction dir);
```
`MoveActiveWindow` 규칙: 현재 구역 = `Nearest(zones, 창의 VisibleRect를 비율로)`. `Neighbor`가 있으면 그 구역으로. 없으면 `MonitorService.Adjacent`의 모니터에서 `EntryZone(dir, 현재 구역 중심의 수직축 좌표)`로. 그것도 없으면 아무것도 하지 않음. 창이 아직 어떤 구역에도 정확히 맞지 않은 상태(구역 사각형과 4px 넘게 다름)면 이동하지 않고 현재 `Nearest` 구역에 먼저 맞춘다.
`WinArrowHook`: `WH_KEYBOARD_LL`. Win(L/R)이 눌린 상태에서 방향키 keydown이고 Ctrl/Alt/Shift가 없을 때만 가로채고(1 반환) `Dispatcher.BeginInvoke`로 처리. keyup은 통과. 포그라운드 창이 `IsSnappable`이 아니면 가로채지 않는다(Windows 기본 동작 유지).
등록 실패한 단축키는 시작 시 풍선으로 한 번에 알린다.

- [ ] **Step 1: 실패하는 테스트 없음(Win32 의존)** — 대신 `TryParse`는 `tests`에서 참조할 수 없으므로(App은 WPF) 구현 후 Step 2에서 직접 확인.
- [ ] **Step 2: 확인** — `Ctrl+Alt+1`/`2`로 메모장이 해당 구역으로 / `Win+→` 반복으로 구역→구역→(모니터 2대면) 다음 모니터 / 끝에서 더 누르면 변화 없음 / 바탕화면에 포커스가 있을 때 `Win+↑`는 Windows 기본 동작 / `OverrideWinArrows=false`로 바꾸고 재시작하면 Windows 기본 스냅이 동작.
- [ ] **Step 3:** Commit `add keyboard zone movement`.

### Task 9: 레이아웃 빠른 선택 + 구성별 자동 전환

**Files:** Create `src/ZoneSnap.App/PickerWindow.xaml(.cs)`; Modify `ZoneController.cs`, `TrayIcon.cs`, `App.xaml.cs`

- `Ctrl+Alt+L` → 커서가 있는 모니터 중앙에 팝업. 레이아웃마다 축소 미리보기(구역 사각형 그림)와 이름. `←/→` 또는 `1~9`로 선택, `Enter` 적용, `Esc`/포커스 잃음 = 닫기, 클릭 = 적용.
- 적용 = `ZoneController.SetLayout(커서 모니터, id)`.
- `MonitorService.Changed` 시: 새 `ConfigKey`로 `LayoutFor`가 자동으로 달라지므로 오버레이만 다시 만든다. 처음 보는 구성이면 각 모니터에 `Layouts[0]`이 쓰인다.

- [ ] **Step 1:** 구현.
- [ ] **Step 2: 확인** — 팝업에서 선택 후 드래그 오버레이가 새 레이아웃 / 트레이 메뉴 체크도 따라 바뀜 / 디스플레이 설정에서 해상도를 바꾸면 `settings.json`에 새 구성 키가 생기고, 원래 해상도로 돌아오면 이전 지정이 되살아남.
- [ ] **Step 3:** Commit `add layout picker and per-configuration assignment`.

### Task 10: 구역 편집기

**Files:** Create `src/ZoneSnap.App/EditorWindow.xaml(.cs)`; Modify `ZoneController.cs`, `App.xaml.cs`

**Interfaces — Consumes:** `LayoutOps.Split/FindEdges/MoveEdge/MergeAt/SnapValue`, `ZoneController.SetLayout/Save`.

동작:
- `Ctrl+Alt+E` → 커서가 있는 모니터의 WorkArea를 덮는 반투명 창. 그 모니터의 현재 레이아웃 **사본**을 편집한다.
- 상단 중앙 막대: 레이아웃 이름 입력, `새 레이아웃`(구역 1개로 시작), `복제`, `삭제`(레이아웃이 1개뿐이면 비활성), `저장(Enter)`, `취소(Esc)`.
- 구역 위에 마우스를 올리면 분할 미리보기 선이 커서를 따라다닌다(기본 세로선, `Shift` 누르는 동안 가로선). 클릭 = `Split`. 미리보기 선 위치는 기존 경계 좌표들과 0.5에 `SnapValue`(8px 환산)로 달라붙는다. `Ctrl` 누르는 동안 달라붙지 않음.
- `FindEdges`의 각 경계선 위(±5px)에서는 크기 조절 커서. 끌면 `MoveEdge`(같은 방식으로 달라붙음). 우클릭 = 그 지점에서 `MergeAt`; null이면 선이 0.3초 붉게 깜빡임.
- 구역을 클릭 없이 가리키면 중앙에 `번호 · 가로% × 세로% · 가로px × 세로px` 표시. 구역을 더블클릭하면 가로%/세로% 입력 상자가 뜨고, 값을 넣으면 그 구역의 오른쪽(없으면 왼쪽) / 아래쪽(없으면 위쪽) 경계를 `MoveEdge`로 옮겨 맞춘다. clamp된 경우 실제 적용된 값으로 상자를 갱신.
- `Ctrl+Z` 실행 취소(편집 세션 동안의 구역 목록 스택).
- 저장: 내장 레이아웃(`builtin-*`)을 수정했으면 새 Id(`Guid`)와 "이름 (수정)"으로 새 레이아웃을 추가하고 이 모니터에 지정. 사용자 레이아웃은 제자리 갱신. 이름이 비면 "레이아웃 N".
- 편집기가 떠 있는 동안 드래그 스냅과 `Win+방향키` 가로채기는 꺼 둔다.

- [ ] **Step 1:** 구현.
- [ ] **Step 2: 확인** — 빈 레이아웃에서 세로 2번·가로 1번 클릭으로 구역 4개 / 경계를 끌면 양쪽 구역이 함께 변함, 0.5 근처에서 달라붙음 / 우클릭 병합, 사각형이 안 되는 곳은 깜빡임만 / 더블클릭해 33 입력 → 표시가 33% / `Ctrl+Z` 3번으로 되돌아감 / 저장 후 드래그 오버레이가 편집한 모양과 일치 / `Esc`는 아무것도 바꾸지 않음 / 내장 레이아웃 편집 시 원본이 남아 있음 / 125%·150% 배율 모니터에서 선과 실제 스냅 위치가 일치.
- [ ] **Step 3:** Commit `add zone editor`.

### Task 11: 설정 창 + 배포 빌드

**Files:** Create `src/ZoneSnap.App/SettingsWindow.xaml(.cs)`, `README.md`; Modify `App.xaml.cs`, `ZoneSnap.App.csproj`

- 설정 창 항목: 단축키 4종(편집기, 선택, 구역 직행 수정자, 스냅 우회 키) — 입력 상자에 포커스를 두고 키 조합을 누르면 기록됨. `Win+방향키 가로채기` 체크, `Windows 시작 시 실행` 체크. `저장` 시 `HotkeyService.UnregisterAll` 후 재등록, 실패한 항목은 상자 옆에 "다른 프로그램이 사용 중" 표시하고 저장하지 않음.
- csproj에 `PublishSingleFile=true`, `SelfContained=false`, `RuntimeIdentifier=win-x64`, `Version=0.1.0`.
- README: 실행 방법, 단축키 표, 설정 파일 위치, 알려진 한계(관리자 권한 창, 전체 화면 창).

- [ ] **Step 1:** 구현.
- [ ] **Step 2:** `dotnet test` 전체 PASS. `dotnet publish src/ZoneSnap.App -c Release -o publish` → `publish/ZoneSnap.exe` 하나(+pdb)만 생성.
- [ ] **Step 3: 확인** — `publish/ZoneSnap.exe`를 다른 폴더에 복사해 실행: Task 7·8·9·10의 확인 항목 중 드래그 스냅, `Ctrl+Alt+1`, `Win+→`, 편집기 저장을 다시 통과. 설정에서 편집기 단축키를 바꾸면 즉시 새 키로 열림. 유휴 상태 메모리 100MB 미만, CPU 0%.
- [ ] **Step 4:** Commit `add settings window and single-file publish`.
