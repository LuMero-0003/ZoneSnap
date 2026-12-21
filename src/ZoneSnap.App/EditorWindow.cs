using System.Globalization;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Input;
using System.Windows.Interop;
using System.Windows.Media;
using System.Windows.Media.Effects;
using System.Windows.Threading;
using ZoneSnap.App.Native;
using ZoneSnap.Core;
using Orientation = System.Windows.Controls.Orientation;

namespace ZoneSnap.App;

/// <summary>Translucent editor covering one monitor's work area. Edits a working copy of all layouts; nothing is stored until Save.</summary>
internal sealed class EditorWindow : Window
{
    const string DefaultHint = "클릭: 세로 분할　·　Shift+클릭: 가로 분할　·　경계 드래그: 크기 조절　·　경계 우클릭: 합치기　·　숫자 클릭: 직접 입력　·　Ctrl+Z: 되돌리기　·　Enter: 저장　·　Esc: 취소";

    readonly ZoneController controller;
    readonly MonitorService monitors;
    MonitorInfo monitor;
    readonly List<Layout> layouts;
    readonly EditorCanvas canvas;
    readonly TextBox nameBox;
    readonly TextBlock hint = new(), counter = new();
    readonly Button deleteButton;
    readonly Canvas popupLayer = new();
    readonly DispatcherTimer hintTimer = new() { Interval = TimeSpan.FromMilliseconds(1400) };
    Border? popup;
    Button? monitorButton;
    Action? popupApply;
    int index;

    public EditorWindow(ZoneController controller, MonitorService monitors, MonitorInfo monitor)
    {
        this.controller = controller;
        this.monitors = monitors;
        this.monitor = monitor;
        layouts = controller.Settings.Layouts.Select(l => l.Clone()).ToList();
        index = Math.Max(0, controller.Settings.Layouts.IndexOf(controller.LayoutFor(monitor)));

        WindowStyle = WindowStyle.None;
        AllowsTransparency = true;
        Background = Brushes.Transparent;
        ShowInTaskbar = false;
        Topmost = true;
        ResizeMode = ResizeMode.NoResize;
        WindowStartupLocation = WindowStartupLocation.Manual;
        UseLayoutRounding = true;
        FontFamily = Theme.Font;

        canvas = new EditorCanvas { WorkArea = monitor.WorkArea };
        canvas.PlateClicked += OpenSizePopup;
        canvas.MergeRejected += () => ShowHint("직사각형으로 합칠 수 없습니다.");

        nameBox = new TextBox { Style = Res("Input"), Width = 180, Margin = new Thickness(0, 0, 8, 0) };
        nameBox.TextChanged += (_, _) => layouts[index].Name = nameBox.Text;
        deleteButton = IconButton("\uE74D", "레이아웃 삭제", "DangerIconButton", DeleteLayout);

        counter.FontSize = 12;
        counter.Foreground = Theme.Brush(Theme.TextSecondary);
        counter.VerticalAlignment = VerticalAlignment.Center;
        counter.Margin = new Thickness(4, 0, 8, 0);
        counter.MinWidth = 34;
        counter.TextAlignment = TextAlignment.Center;

        var bar = new StackPanel { Orientation = Orientation.Horizontal };
        if (monitors.Monitors.Count > 1)
        {
            // Lets the user move the editor to another monitor without closing it.
            monitorButton = new Button { Style = Res("SecondaryButton"), Padding = new Thickness(10, 0, 10, 0), ToolTip = "다른 모니터 편집", Margin = new Thickness(0, 0, 12, 0) };
            monitorButton.Click += (_, _) => NextMonitor();
            bar.Children.Add(monitorButton);
        }
        bar.Children.Add(IconButton("\uE76B", "이전 레이아웃", "IconButton", () => Select(index - 1)));
        bar.Children.Add(counter);
        bar.Children.Add(IconButton("\uE76C", "다음 레이아웃", "IconButton", () => Select(index + 1), new Thickness(0, 0, 8, 0)));
        bar.Children.Add(nameBox);
        bar.Children.Add(IconButton("\uE710", "새 레이아웃", "IconButton", NewLayout));
        bar.Children.Add(IconButton("\uE8C8", "레이아웃 복제", "IconButton", DuplicateLayout));
        bar.Children.Add(deleteButton);
        bar.Children.Add(new Border { Width = 1, Height = 20, Background = Theme.Brush(Theme.Border), Margin = new Thickness(8, 0, 11, 0) });
        bar.Children.Add(TextButton("저장", "PrimaryButton", Save, new Thickness(0, 0, 8, 0)));
        bar.Children.Add(TextButton("취소", "SecondaryButton", Close, default));

        var toolbar = new Border
        {
            Child = bar, Padding = new Thickness(12), Height = 56, Margin = new Thickness(0, 20, 0, 0),
            HorizontalAlignment = HorizontalAlignment.Center, VerticalAlignment = VerticalAlignment.Top,
            Background = Theme.Brush(Theme.Surface), BorderBrush = Theme.Brush(Theme.Border), BorderThickness = new Thickness(1),
            CornerRadius = new CornerRadius(8),
            Effect = new DropShadowEffect { Color = Colors.Black, Opacity = Theme.ShadowOpacity, BlurRadius = 24, ShadowDepth = 6, Direction = 270 },
        };

        hint.FontSize = 13;
        hint.Foreground = Brushes.White;
        hint.VerticalAlignment = VerticalAlignment.Center;
        hint.Text = DefaultHint;
        var hintBar = new Border
        {
            Child = hint, Height = 36, Padding = new Thickness(16, 0, 16, 0), Margin = new Thickness(0, 0, 0, 20), IsHitTestVisible = false,
            HorizontalAlignment = HorizontalAlignment.Center, VerticalAlignment = VerticalAlignment.Bottom,
            Background = Theme.Brush(Theme.PlateFill), BorderBrush = Theme.Brush(Theme.PlateBorder), BorderThickness = new Thickness(1),
            CornerRadius = new CornerRadius(8),
        };
        hintTimer.Tick += (_, _) =>
        {
            hintTimer.Stop();
            hint.Text = DefaultHint;
        };

        var root = new Grid();
        root.Children.Add(canvas);
        root.Children.Add(hintBar);
        root.Children.Add(toolbar);
        root.Children.Add(popupLayer);
        Content = root;

        SourceInitialized += (_, _) => Place();
        Loaded += (_, _) =>
        {
            Place();
            Activate();
            canvas.Focus();
        };
        PreviewKeyDown += OnKey;
        PreviewKeyUp += (_, e) => { if (e.Key is Key.LeftShift or Key.RightShift) canvas.InvalidateVisual(); };
        ShowLayout();
    }

    static Style Res(string key) => (Style)Application.Current.FindResource(key);

    static Button IconButton(string glyph, string tip, string style, Action onClick, Thickness margin = default)
    {
        var b = new Button { Content = glyph, ToolTip = tip, Style = Res(style), Margin = margin };
        b.Click += (_, _) => onClick();
        return b;
    }

    static Button TextButton(string text, string style, Action onClick, Thickness margin)
    {
        var b = new Button { Content = text, Width = 76, Style = Res(style), Margin = margin };
        b.Click += (_, _) => onClick();
        return b;
    }

    /// <summary>Covers the monitor's work area, in physical pixels.</summary>
    void Place()
    {
        IntPtr hwnd = new WindowInteropHelper(this).Handle;
        var a = monitor.WorkArea;
        if (hwnd != IntPtr.Zero) Win32.SetWindowPos(hwnd, IntPtr.Zero, a.X, a.Y, a.W, a.H, Win32.SWP_NOZORDER | Win32.SWP_NOACTIVATE);
    }

    void NextMonitor()
    {
        var all = monitors.Monitors;
        int at = Math.Max(0, all.ToList().FindIndex(m => m.Id == monitor.Id));
        StoreZones();
        monitor = all[(at + 1) % all.Count];
        canvas.WorkArea = monitor.WorkArea;
        string assigned = controller.LayoutFor(monitor).Id;
        int found = layouts.FindIndex(l => l.Id == assigned);
        if (found >= 0) index = found;
        Place();
        // Moving to a monitor with another DPI makes WPF resize the window; put it back once that has settled.
        Dispatcher.BeginInvoke(Place, DispatcherPriority.Background);
        ShowLayout();
    }

    void ShowHint(string text)
    {
        hint.Text = text;
        hintTimer.Stop();
        hintTimer.Start();
    }

    // ---- layouts ----

    void StoreZones() => layouts[index].Zones = canvas.Zones.ToList();

    void ShowLayout()
    {
        ClosePopup();
        canvas.Load(layouts[index].Zones);
        nameBox.Text = layouts[index].Name;
        counter.Text = $"{index + 1} / {layouts.Count}";
        if (monitorButton != null)
        {
            int at = monitors.Monitors.ToList().FindIndex(m => m.Id == monitor.Id);
            monitorButton.Content = $"모니터 {at + 1} / {monitors.Monitors.Count}";
        }
        deleteButton.IsEnabled = layouts.Count > 1;
    }

    void Select(int next)
    {
        StoreZones();
        index = (next + layouts.Count) % layouts.Count;
        ShowLayout();
    }

    void NewLayout()
    {
        StoreZones();
        layouts.Add(new Layout { Id = Guid.NewGuid().ToString("N"), Name = $"레이아웃 {layouts.Count + 1}", Zones = new() { new RectD(0, 0, 1, 1) } });
        index = layouts.Count - 1;
        ShowLayout();
    }

    void DuplicateLayout()
    {
        StoreZones();
        var copy = layouts[index].Clone();
        copy.Id = Guid.NewGuid().ToString("N");
        copy.Name += " 복사";
        layouts.Insert(index + 1, copy);
        index++;
        ShowLayout();
    }

    void DeleteLayout()
    {
        if (layouts.Count <= 1) return;
        layouts.RemoveAt(index);
        index = Math.Min(index, layouts.Count - 1);
        ShowLayout();
    }

    void Save()
    {
        StoreZones();
        string selectedId = layouts[index].Id;
        var result = new List<Layout>();
        foreach (var l in layouts)
        {
            if (string.IsNullOrWhiteSpace(l.Name)) l.Name = $"레이아웃 {result.Count + 1}";
            var builtIn = BuiltInLayouts.All.FirstOrDefault(b => b.Id == l.Id);
            if (builtIn != null && !l.Zones.SequenceEqual(builtIn.Zones))
            {
                // An edited built-in layout is saved as the user's own copy; the original stays available.
                result.Add(builtIn.Clone());
                bool wasSelected = l.Id == selectedId;
                l.Id = Guid.NewGuid().ToString("N");
                if (l.Name == builtIn.Name) l.Name += " (수정)";
                if (wasSelected) selectedId = l.Id;
            }
            result.Add(l);
        }

        controller.Settings.Layouts = result;
        controller.SetLayout(monitor, selectedId);
        Close();
    }

    // ---- numeric size popup ----

    void OpenSizePopup(int zone, Rect plate)
    {
        ClosePopup();
        var z = canvas.Zones[zone];
        var widthBox = new TextBox { Style = Res("Input"), Width = 100, Text = (z.W * 100).ToString("0.#", CultureInfo.InvariantCulture), TextAlignment = TextAlignment.Right };
        var heightBox = new TextBox { Style = Res("Input"), Width = 100, Text = (z.H * 100).ToString("0.#", CultureInfo.InvariantCulture), TextAlignment = TextAlignment.Right };
        var error = new TextBlock { FontSize = 12, Foreground = Theme.Brush(Theme.Danger), Margin = new Thickness(0, 6, 0, 0), TextWrapping = TextWrapping.Wrap, Visibility = Visibility.Collapsed };

        var panel = new StackPanel { Width = 220 };
        panel.Children.Add(new TextBlock { Text = $"구역 {zone + 1} 크기", FontSize = 16, FontWeight = FontWeights.SemiBold, Foreground = Theme.Brush(Theme.TextPrimary), Margin = new Thickness(0, 0, 0, 12) });
        panel.Children.Add(Row("너비 (%)", widthBox));
        panel.Children.Add(Row("높이 (%)", heightBox));
        panel.Children.Add(error);

        popupApply = () =>
        {
            if (!TryPercent(widthBox.Text, out double w) || !TryPercent(heightBox.Text, out double h))
            {
                error.Text = "5에서 100 사이의 숫자를 입력하세요.";
                error.Visibility = Visibility.Visible;
                return;
            }
            var before = canvas.Zones[zone];
            bool widthChanged = Math.Abs(w - before.W) > 0.0005, heightChanged = Math.Abs(h - before.H) > 0.0005;
            if ((widthChanged || heightChanged) && !canvas.ResizeZone(zone, widthChanged ? w : null, heightChanged ? h : null))
            {
                error.Text = "화면 전체를 차지하는 방향은 크기를 바꿀 수 없습니다.";
                error.Visibility = Visibility.Visible;
                return;
            }
            ClosePopup();
        };

        var buttons = new StackPanel { Orientation = Orientation.Horizontal, HorizontalAlignment = HorizontalAlignment.Right, Margin = new Thickness(0, 12, 0, 0) };
        var apply = new Button { Content = "적용", Width = 68, Style = Res("PrimaryButton"), Margin = new Thickness(0, 0, 8, 0) };
        apply.Click += (_, _) => popupApply?.Invoke();
        var cancel = new Button { Content = "취소", Width = 68, Style = Res("SecondaryButton") };
        cancel.Click += (_, _) => ClosePopup();
        buttons.Children.Add(apply);
        buttons.Children.Add(cancel);
        panel.Children.Add(buttons);

        popup = new Border
        {
            Child = panel, Padding = new Thickness(16), Background = Theme.Brush(Theme.Surface), BorderBrush = Theme.Brush(Theme.Border),
            BorderThickness = new Thickness(1), CornerRadius = new CornerRadius(8),
            Effect = new DropShadowEffect { Color = Colors.Black, Opacity = Theme.ShadowOpacity, BlurRadius = 24, ShadowDepth = 6, Direction = 270 },
        };
        popup.Measure(new Size(double.PositiveInfinity, double.PositiveInfinity));
        var size = popup.DesiredSize;
        double x = Math.Clamp(plate.X + (plate.Width - size.Width) / 2, 12, Math.Max(12, canvas.ActualWidth - size.Width - 12));
        double y = plate.Bottom + 8;
        if (y + size.Height > canvas.ActualHeight - 12) y = Math.Max(12, plate.Top - 8 - size.Height);
        Canvas.SetLeft(popup, x);
        Canvas.SetTop(popup, y);
        popupLayer.Children.Add(popup);
        widthBox.Focus();
        widthBox.SelectAll();
    }

    static FrameworkElement Row(string label, TextBox box)
    {
        var row = new DockPanel { Margin = new Thickness(0, 0, 0, 8) };
        DockPanel.SetDock(box, Dock.Right);
        row.Children.Add(box);
        row.Children.Add(new TextBlock { Text = label, FontSize = 14, Foreground = Theme.Brush(Theme.TextPrimary), VerticalAlignment = VerticalAlignment.Center });
        return row;
    }

    static bool TryPercent(string text, out double fraction)
    {
        fraction = 0;
        if (!double.TryParse(text.Trim().TrimEnd('%'), NumberStyles.Float, CultureInfo.InvariantCulture, out double value)) return false;
        if (value < LayoutOps.MinSize * 100 || value > 100) return false;
        fraction = value / 100;
        return true;
    }

    void ClosePopup()
    {
        if (popup == null) return;
        popupLayer.Children.Remove(popup);
        popup = null;
        popupApply = null;
        canvas.Focus();
    }

    // ---- keyboard ----

    void OnKey(object sender, KeyEventArgs e)
    {
        if (e.Key is Key.LeftShift or Key.RightShift) { canvas.InvalidateVisual(); return; }

        if (popup != null)
        {
            if (e.Key == Key.Enter) { popupApply?.Invoke(); e.Handled = true; }
            else if (e.Key == Key.Escape) { ClosePopup(); e.Handled = true; }
            return;
        }
        if (nameBox.IsKeyboardFocusWithin)
        {
            // Enter and Esc only leave the name box, so finishing a name does not save or discard the whole edit.
            if (e.Key is Key.Enter or Key.Escape) { canvas.Focus(); e.Handled = true; }
            return;
        }

        if (e.Key == Key.Enter) { Save(); e.Handled = true; }
        else if (e.Key == Key.Escape) { Close(); e.Handled = true; }
        else if (e.Key == Key.Z && Keyboard.Modifiers == ModifierKeys.Control) { canvas.Undo(); e.Handled = true; }
    }
}
