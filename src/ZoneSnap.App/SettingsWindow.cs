using System.Windows;
using System.Windows.Controls;
using System.Windows.Input;
using System.Windows.Interop;
using ZoneSnap.App.Native;
using ZoneSnap.Core;
using Orientation = System.Windows.Controls.Orientation;

namespace ZoneSnap.App;

/// <summary>Hotkeys and start-up options.</summary>
internal sealed class SettingsWindow : Window
{
    static readonly string[] SnapKeyChoices = { "Alt", "Ctrl", "Shift", "Win", "None" };

    readonly Func<HotkeySettings, IReadOnlyList<string>> apply;
    readonly HotkeyBox editorBox, pickerBox, numberBox;
    readonly Button snapKeyButton;
    readonly CheckBox arrows, autostart;
    readonly TextBlock error;
    string snapKey;

    /// <param name="apply">Tries the new hotkeys and returns the names of those that could not be registered (empty = saved).</param>
    public SettingsWindow(HotkeySettings current, Func<HotkeySettings, IReadOnlyList<string>> apply)
    {
        this.apply = apply;
        Title = "ZoneSnap 설정";
        Width = 520;
        SizeToContent = SizeToContent.Height;
        ResizeMode = ResizeMode.NoResize;
        WindowStartupLocation = WindowStartupLocation.CenterScreen;
        Background = Theme.Brush(Theme.WindowSurface);
        FontFamily = Theme.Font;
        UseLayoutRounding = true;

        editorBox = new HotkeyBox(current.Editor, modifiersOnly: false);
        pickerBox = new HotkeyBox(current.Picker, modifiersOnly: false);
        numberBox = new HotkeyBox(current.ZoneNumberModifiers, modifiersOnly: true);
        snapKey = SnapKeyChoices.FirstOrDefault(c => string.Equals(c, current.SnapKey, StringComparison.OrdinalIgnoreCase)) ?? "None";
        snapKeyButton = new Button { Width = 196, Style = Res("SecondaryButton"), FontWeight = FontWeights.SemiBold, FontSize = 13 };
        snapKeyButton.Click += (_, _) =>
        {
            snapKey = SnapKeyChoices[(Array.IndexOf(SnapKeyChoices, snapKey) + 1) % SnapKeyChoices.Length];
            UpdateSnapKey();
        };
        UpdateSnapKey();
        arrows = new CheckBox { Style = Res("Check"), Content = "Win+방향키로 이웃 구역 이동 (Windows 기본 스냅 대신)", IsChecked = current.OverrideWinArrows };
        autostart = new CheckBox { Style = Res("Check"), Content = "Windows 시작 시 실행", IsChecked = Autostart.IsEnabled() };
        error = new TextBlock { FontSize = 12, Foreground = Theme.Brush(Theme.Danger), TextWrapping = TextWrapping.Wrap, Margin = new Thickness(0, 12, 0, 0), Visibility = Visibility.Collapsed };

        var content = new StackPanel { Margin = new Thickness(24) };
        content.Children.Add(Header("단축키"));
        content.Children.Add(Card(
            Row("구역 편집", null, editorBox),
            Row("레이아웃 선택", null, pickerBox),
            Row("구역 번호로 이동", "여기서 정한 키 + 숫자 1~9", numberBox),
            Row("스냅 키", "드래그 중 이 키를 누르고 있을 때만 구역에 맞춥니다", snapKeyButton),
            Row(arrows, null, null)));
        content.Children.Add(Header("일반"));
        content.Children.Add(Card(Row(autostart, null, null)));
        content.Children.Add(error);

        var save = new Button { Content = "저장", Width = 96, Style = Res("PrimaryButton"), Margin = new Thickness(0, 0, 8, 0), IsDefault = false };
        save.Click += (_, _) => Save();
        var cancel = new Button { Content = "취소", Width = 96, Style = Res("SecondaryButton") };
        cancel.Click += (_, _) => Close();
        var buttons = new StackPanel { Orientation = Orientation.Horizontal, HorizontalAlignment = HorizontalAlignment.Right, VerticalAlignment = VerticalAlignment.Center, Margin = new Thickness(24, 0, 24, 0) };
        buttons.Children.Add(save);
        buttons.Children.Add(cancel);
        var footer = new Border { Height = 72, Background = Theme.Brush(Theme.Surface), BorderBrush = Theme.Brush(Theme.Border), BorderThickness = new Thickness(0, 1, 0, 0), Child = buttons };

        var root = new StackPanel();
        root.Children.Add(content);
        root.Children.Add(footer);
        Content = root;

        SourceInitialized += (_, _) =>
        {
            // Match the title bar to the dark theme.
            int dark = Theme.IsDark ? 1 : 0;
            Win32.DwmSetWindowAttribute(new WindowInteropHelper(this).Handle, Win32.DWMWA_USE_IMMERSIVE_DARK_MODE, ref dark, sizeof(int));
        };
        PreviewKeyDown += (_, e) =>
        {
            if (e.Key == Key.Escape && !AnyCapturing) { Close(); e.Handled = true; }
        };
    }

    bool AnyCapturing => editorBox.Capturing || pickerBox.Capturing || numberBox.Capturing;

    void UpdateSnapKey() => snapKeyButton.Content = snapKey == "None" ? "키 없이 항상" : snapKey;

    void Save()
    {
        var candidate = new HotkeySettings
        {
            Editor = editorBox.Value, Picker = pickerBox.Value, ZoneNumberModifiers = numberBox.Value,
            SnapKey = snapKey, OverrideWinArrows = arrows.IsChecked == true,
        };

        string? problem = null;
        if (!HotkeyService.TryParse(candidate.Editor, out _, out _) || !HotkeyService.TryParse(candidate.Picker, out _, out _)
            || !HotkeyService.TryParseModifiers(candidate.ZoneNumberModifiers, out _))
            problem = "단축키에는 Ctrl, Alt, Shift, Win 중 하나 이상이 포함되어야 합니다.";
        else if (string.Equals(candidate.Editor, candidate.Picker, StringComparison.OrdinalIgnoreCase))
            problem = "구역 편집과 레이아웃 선택에 같은 단축키를 쓸 수 없습니다.";
        else
        {
            var failed = apply(candidate);
            if (failed.Count > 0) problem = "다른 프로그램이 사용 중이라 등록할 수 없습니다: " + string.Join(", ", failed) + ". 변경 내용은 저장되지 않았습니다.";
        }

        if (problem != null)
        {
            error.Text = problem;
            error.Visibility = Visibility.Visible;
            return;
        }
        Autostart.Set(autostart.IsChecked == true);
        Close();
    }

    static Style Res(string key) => (Style)Application.Current.FindResource(key);

    static TextBlock Header(string text) => new()
    {
        Text = text, FontSize = 16, FontWeight = FontWeights.SemiBold, Foreground = Theme.Brush(Theme.TextPrimary), Margin = new Thickness(0, 0, 0, 8),
    };

    static Border Card(params FrameworkElement[] rows)
    {
        var stack = new StackPanel();
        for (int i = 0; i < rows.Length; i++)
        {
            if (i > 0) stack.Children.Add(new Border { Height = 1, Background = Theme.Brush(Theme.Border), Margin = new Thickness(16, 0, 16, 0) });
            stack.Children.Add(rows[i]);
        }
        return new Border
        {
            Child = stack, Background = Theme.Brush(Theme.Surface), BorderBrush = Theme.Brush(Theme.Border), BorderThickness = new Thickness(1),
            CornerRadius = new CornerRadius(8), Margin = new Thickness(0, 0, 0, 24),
        };
    }

    static FrameworkElement Row(object label, string? description, FrameworkElement? control)
    {
        var row = new DockPanel { MinHeight = 52, Margin = new Thickness(16, 10, 16, 10) };
        if (control != null)
        {
            control.VerticalAlignment = VerticalAlignment.Center;
            DockPanel.SetDock(control, Dock.Right);
            row.Children.Add(control);
        }
        var text = new StackPanel { VerticalAlignment = VerticalAlignment.Center };
        text.Children.Add(label as UIElement ?? new TextBlock { Text = (string)label, FontSize = 14, Foreground = Theme.Brush(Theme.TextPrimary) });
        if (description != null)
            text.Children.Add(new TextBlock { Text = description, FontSize = 12, Foreground = Theme.Brush(Theme.TextSecondary), Margin = new Thickness(0, 4, 0, 0), TextWrapping = TextWrapping.Wrap });
        row.Children.Add(text);
        return row;
    }

    /// <summary>A button that records the next key combination pressed while it is capturing.</summary>
    sealed class HotkeyBox : Button
    {
        readonly bool modifiersOnly;
        string pending = "";

        public HotkeyBox(string value, bool modifiersOnly)
        {
            this.modifiersOnly = modifiersOnly;
            Value = value;
            Width = 196;
            FontSize = 13;
            FontWeight = FontWeights.SemiBold;
            Style = SettingsWindow.Res("SecondaryButton");
            Show();
        }

        public string Value { get; private set; }
        public bool Capturing { get; private set; }

        void Show() => Content = Capturing ? (pending.Length > 0 ? pending : "단축키를 누르세요") : Value.Replace("+", " + ");

        void Stop(bool accept)
        {
            if (accept && pending.Length > 0) Value = pending;
            Capturing = false;
            pending = "";
            ClearValue(BorderBrushProperty);
            Show();
        }

        protected override void OnClick()
        {
            Capturing = true;
            pending = "";
            BorderBrush = Theme.Brush(Theme.Accent);
            Show();
        }

        protected override void OnLostKeyboardFocus(KeyboardFocusChangedEventArgs e)
        {
            base.OnLostKeyboardFocus(e);
            if (Capturing) Stop(accept: false);
        }

        protected override void OnPreviewKeyDown(KeyEventArgs e)
        {
            if (!Capturing) { base.OnPreviewKeyDown(e); return; }
            e.Handled = true;
            Key key = e.Key == Key.System ? e.SystemKey : e.Key;
            if (key == Key.Escape) { Stop(accept: false); return; }

            bool isModifier = key is Key.LeftCtrl or Key.RightCtrl or Key.LeftAlt or Key.RightAlt or Key.LeftShift or Key.RightShift or Key.LWin or Key.RWin;
            var modifiers = Keyboard.Modifiers;
            if (modifiersOnly)
            {
                // Shows the combination as it is held; it is accepted when the keys are released.
                if (isModifier && modifiers != ModifierKeys.None) pending = HotkeyService.FormatModifiers(modifiers);
                Show();
            }
            else if (!isModifier && modifiers != ModifierKeys.None)
            {
                pending = HotkeyService.Format(modifiers, key);
                Stop(accept: true);
            }
        }

        protected override void OnPreviewKeyUp(KeyEventArgs e)
        {
            if (Capturing && modifiersOnly && pending.Length > 0)
            {
                e.Handled = true;
                Stop(accept: true);
                return;
            }
            base.OnPreviewKeyUp(e);
        }
    }
}
