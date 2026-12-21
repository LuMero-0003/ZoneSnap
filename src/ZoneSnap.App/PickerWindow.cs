using System.Windows;
using System.Windows.Controls;
using System.Windows.Input;
using System.Windows.Interop;
using System.Windows.Media;
using System.Windows.Media.Effects;
using ZoneSnap.App.Native;
using ZoneSnap.Core;

namespace ZoneSnap.App;

/// <summary>Popup for choosing the layout of one monitor with the keyboard or a click.</summary>
internal sealed class PickerWindow : Window
{
    const int Columns = 4;

    readonly ZoneController controller;
    readonly MonitorInfo monitor;
    readonly List<Border> cards = new();
    readonly List<ZoneVisual> thumbs = new();
    int selected;
    bool closing;

    public PickerWindow(ZoneController controller, MonitorInfo monitor)
    {
        this.controller = controller;
        this.monitor = monitor;
        WindowStyle = WindowStyle.None;
        AllowsTransparency = true;
        Background = Brushes.Transparent;
        ShowInTaskbar = false;
        Topmost = true;
        ResizeMode = ResizeMode.NoResize;
        SizeToContent = SizeToContent.WidthAndHeight;
        WindowStartupLocation = WindowStartupLocation.Manual;
        UseLayoutRounding = true;
        FontFamily = Theme.Font;

        var layouts = controller.Settings.Layouts;
        selected = Math.Max(0, layouts.IndexOf(controller.LayoutFor(monitor)));

        var grid = new WrapPanel { Width = Columns * 123 };
        for (int i = 0; i < layouts.Count; i++) grid.Children.Add(BuildCard(layouts[i], i));

        var stack = new StackPanel { Margin = new Thickness(20, 20, 8, 20) };
        stack.Children.Add(new TextBlock
        {
            Text = "레이아웃 선택", FontSize = 18, FontWeight = FontWeights.SemiBold,
            Foreground = Theme.Brush(Theme.TextPrimary), Margin = new Thickness(0, 0, 0, 16),
        });
        stack.Children.Add(grid);
        stack.Children.Add(new TextBlock
        {
            Text = "숫자 키로 선택 · Enter 적용 · Esc 취소", FontSize = 12, Foreground = Theme.Brush(Theme.TextSecondary),
            HorizontalAlignment = HorizontalAlignment.Center, Margin = new Thickness(0, 0, 12, 0),
        });

        Content = new Border
        {
            Margin = new Thickness(32),
            Background = Theme.Brush(Theme.WindowSurface),
            BorderBrush = Theme.Brush(Theme.Border),
            BorderThickness = new Thickness(1),
            CornerRadius = new CornerRadius(8),
            Effect = new DropShadowEffect { Color = Colors.Black, Opacity = Theme.ShadowOpacity, BlurRadius = 32, ShadowDepth = 8, Direction = 270 },
            Child = stack,
        };

        UpdateSelection();
        SourceInitialized += (_, _) => Center();
        Loaded += (_, _) =>
        {
            Center();
            Activate();
            Focus();
        };
        Deactivated += (_, _) => CloseOnce();
        PreviewKeyDown += OnKey;
    }

    Border BuildCard(Layout layout, int index)
    {
        // The miniature keeps the monitor's aspect ratio inside an 85×58 box.
        double aspect = monitor.WorkArea.W / (double)Math.Max(1, monitor.WorkArea.H);
        double tw = 85, th = 85 / aspect;
        if (th > 58) { th = 58; tw = 58 * aspect; }
        var thumb = new ZoneVisual { Thumbnail = true, Width = tw, Height = th };
        thumb.SetZones(layout.Zones);
        thumbs.Add(thumb);

        var content = new StackPanel();
        content.Children.Add(new Border
        {
            Width = 95, Height = 68, CornerRadius = new CornerRadius(4), Background = Theme.Brush(Theme.ThumbFrame), Child = thumb,
        });
        content.Children.Add(new TextBlock
        {
            Text = layout.Name, FontSize = 13, FontWeight = FontWeights.SemiBold, Foreground = Theme.Brush(Theme.TextPrimary),
            HorizontalAlignment = HorizontalAlignment.Center, TextTrimming = TextTrimming.CharacterEllipsis, Margin = new Thickness(0, 8, 0, 0),
        });

        var inner = new Grid();
        inner.Children.Add(content);
        if (index < 9)
        {
            inner.Children.Add(new Border
            {
                Width = 18, Height = 18, CornerRadius = new CornerRadius(4), Background = Theme.Brush(Theme.PlateFill),
                HorizontalAlignment = HorizontalAlignment.Right, VerticalAlignment = VerticalAlignment.Top, Margin = new Thickness(0, -2, -2, 0),
                Child = new TextBlock
                {
                    Text = (index + 1).ToString(), FontSize = 11, FontWeight = FontWeights.SemiBold, Foreground = Brushes.White,
                    HorizontalAlignment = HorizontalAlignment.Center, VerticalAlignment = VerticalAlignment.Center,
                },
            });
        }

        var card = new Border
        {
            Width = 111, Height = 124, CornerRadius = new CornerRadius(6), Margin = new Thickness(0, 0, 12, 12),
            BorderThickness = new Thickness(2), Padding = new Thickness(6), Child = inner, Cursor = Cursors.Hand,
        };
        card.MouseEnter += (_, _) => { selected = index; UpdateSelection(); };
        card.MouseLeftButtonUp += (_, _) => Apply(index);
        cards.Add(card);
        return card;
    }

    void UpdateSelection()
    {
        for (int i = 0; i < cards.Count; i++)
        {
            bool on = i == selected;
            cards[i].Background = Theme.Brush(on ? Theme.AccentSubtle : Theme.Surface);
            cards[i].BorderBrush = Theme.Brush(on ? Theme.Accent : Theme.Border);
            thumbs[i].Selected = on;
        }
    }

    void OnKey(object sender, KeyEventArgs e)
    {
        int count = cards.Count;
        int digit = e.Key is >= Key.D1 and <= Key.D9 ? e.Key - Key.D1 : e.Key is >= Key.NumPad1 and <= Key.NumPad9 ? e.Key - Key.NumPad1 : -1;
        if (digit >= 0)
        {
            if (digit < count) Apply(digit);
        }
        else if (e.Key == Key.Escape) CloseOnce();
        else if (e.Key == Key.Enter) Apply(selected);
        else if (e.Key == Key.Right) selected = (selected + 1) % count;
        else if (e.Key == Key.Left) selected = (selected + count - 1) % count;
        else if (e.Key == Key.Down) selected = Math.Min(count - 1, selected + Columns);
        else if (e.Key == Key.Up) selected = Math.Max(0, selected - Columns);
        else return;
        e.Handled = true;
        if (!closing) UpdateSelection();
    }

    void Apply(int index)
    {
        controller.SetLayout(monitor, controller.Settings.Layouts[index].Id);
        CloseOnce();
    }

    void CloseOnce()
    {
        if (closing) return;
        closing = true;
        Close();
    }

    /// <summary>Centres on the monitor's work area in physical pixels.</summary>
    void Center()
    {
        IntPtr hwnd = new WindowInteropHelper(this).Handle;
        if (hwnd == IntPtr.Zero || !Win32.GetWindowRect(hwnd, out var r)) return;
        var a = monitor.WorkArea;
        Win32.SetWindowPos(hwnd, IntPtr.Zero, a.X + (a.W - (r.Right - r.Left)) / 2, a.Y + (a.H - (r.Bottom - r.Top)) / 2, 0, 0,
            Win32.SWP_NOSIZE | Win32.SWP_NOZORDER | Win32.SWP_NOACTIVATE);
    }
}
